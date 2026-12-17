#include "na_jni.hpp"
#include "na_no_exceptions.hpp"
#include "na_assets.hpp"

#include <cstdlib>
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

extern "C" void* na_native_dlopen(const char* library_name);
extern "C" void na_native_trace_guest_address(uint64_t address);
extern "C" void na_native_trace_last_sync_lock() noexcept;

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_SYSV_ABI __attribute__((sysv_abi))
#if defined(__i386__)
#define NA_FORCE_ALIGN __attribute__((force_align_arg_pointer))
#else
#define NA_FORCE_ALIGN
#endif
#else
#define NA_SYSV_ABI
#define NA_FORCE_ALIGN
#endif

namespace {

struct DirectBufferRecord {
    void* ptr;
    int64_t capacity;
};

struct PrimitiveArrayRecord {
    void* data;
    size_t count;
    size_t element_size;
};

struct ProxyRecord {
    uintptr_t callback;
    std::vector<void*> interfaces;
};

struct JniRuntimeState {
    std::mutex mu;
    uintptr_t next_handle = 0x1000;
    int32_t app_version_code = 0;
    int32_t app_target_sdk = 0;
    std::unordered_map<uintptr_t, std::string> classes;
    std::unordered_map<std::string, uint64_t> registered_natives;
    std::unordered_map<uintptr_t, std::string> strings;
    std::unordered_map<uintptr_t, std::string> file_paths;
    std::unordered_map<uintptr_t, std::string> method_names;
    std::unordered_map<uintptr_t, std::string> method_signatures;
    std::unordered_map<uintptr_t, std::string> field_names;
    std::unordered_map<uintptr_t, size_t> iterator_positions;
    std::unordered_map<uintptr_t, DirectBufferRecord> buffers;
    std::unordered_map<uintptr_t, PrimitiveArrayRecord> arrays;
    std::unordered_map<uintptr_t, std::vector<void*>> object_arrays;
    std::unordered_map<uintptr_t, ProxyRecord> proxies;
    na::jni::JniCounters counters{};
};

JniRuntimeState& state() {
    static JniRuntimeState s;
    return s;
}

constexpr uintptr_t kJniOpaqueObject = 0x2000;
thread_local std::string g_jni_last_asset_text;
void* impl_new_string_utf(const char* utf) noexcept;

void* impl_find_library(const char* requested) noexcept {
    if (!requested || !*requested) return nullptr;
    // Some Unity builds request Mono by its upstream SONAME even though the
    // APK packages the runtime as libmono.so. Only provide the alias when the
    // APK's actual module has already been registered with the native loader.
    if (std::strcmp(requested, "monobdwgc-2.0") == 0
        && na_native_dlopen("libmono.so") != nullptr) {
        if (std::getenv("NA_TRACE_NATIVE"))
            std::fprintf(stderr, "[na-jni] findLibrary %s -> libmono.so (APK module present)\n", requested);
        return impl_new_string_utf("libmono.so");
    }
    return nullptr;
}

void* g_vm_vtable[8]{};
void* g_env_vtable[232]{};
const void* g_java_vm = g_vm_vtable;
const void* g_jni_env = g_env_vtable;
std::once_flag g_init_once;

#if defined(_WIN32)
LONG CALLBACK trace_native_exception(PEXCEPTION_POINTERS info) noexcept {
    if (info && info->ExceptionRecord && info->ExceptionRecord->ExceptionCode == EXCEPTION_ACCESS_VIOLATION) {
        const uintptr_t fault = info->ExceptionRecord->NumberParameters > 1
                                    ? static_cast<uintptr_t>(info->ExceptionRecord->ExceptionInformation[1])
                                    : 0;
#if defined(_M_IX86) || defined(__i386__)
        const uintptr_t pc = info->ContextRecord ? info->ContextRecord->Eip : 0;
#else
        const uintptr_t pc = info->ContextRecord ? info->ContextRecord->Rip : 0;
#endif
        std::fprintf(stderr, "[na-native] access violation at pc=0x%zx address=0x%zx\n", pc, fault);
        na_native_trace_last_sync_lock();
        HMODULE fault_module = nullptr;
        if (::GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                                 reinterpret_cast<LPCWSTR>(pc), &fault_module)) {
            wchar_t module_path[MAX_PATH]{};
            ::GetModuleFileNameW(fault_module, module_path, MAX_PATH);
            std::fwprintf(stderr, L"[na-native] fault module=%ls base=%p\n", module_path, fault_module);
        }
        MEMORY_BASIC_INFORMATION fault_region{};
        if (fault && ::VirtualQuery(reinterpret_cast<const void*>(fault), &fault_region,
                                    sizeof(fault_region)) == sizeof(fault_region)) {
            std::fprintf(stderr,
                         "[na-native] fault memory base=%p size=0x%zx state=0x%lx protect=0x%lx type=0x%lx\n",
                         fault_region.BaseAddress, static_cast<size_t>(fault_region.RegionSize),
                         static_cast<unsigned long>(fault_region.State),
                         static_cast<unsigned long>(fault_region.Protect),
                         static_cast<unsigned long>(fault_region.Type));
        }
        if (info->ContextRecord) {
#if defined(_M_IX86) || defined(__i386__)
            auto read_guest_u32 = [](uintptr_t address, uint32_t* value) noexcept {
                MEMORY_BASIC_INFORMATION region{};
                if (!value || !address || ::VirtualQuery(reinterpret_cast<const void*>(address),
                                                          &region, sizeof(region)) != sizeof(region) ||
                    region.State != MEM_COMMIT || (region.Protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0)
                    return false;
                *value = *reinterpret_cast<const uint32_t*>(address);
                return true;
            };
            const uintptr_t table_slot = static_cast<uintptr_t>(info->ContextRecord->Ebx) - 0x214u;
            uint32_t table_array = 0;
            uint32_t entries[4]{};
            const bool have_array = read_guest_u32(table_slot, &table_array);
            if (have_array && table_array >= 0x10000u)
                for (uint32_t i = 0; i < 4; ++i) read_guest_u32(table_array + i * 4, &entries[i]);
            std::fprintf(stderr,
                         "[na-mono] lookup_slot=%08lx array=%08x entries=%08x,%08x,%08x,%08x\n",
                         static_cast<unsigned long>(table_slot), table_array,
                         entries[0], entries[1], entries[2], entries[3]);
#endif
#if defined(_M_IX86) || defined(__i386__)
            const auto* stack = reinterpret_cast<const uintptr_t*>(info->ContextRecord->Esp);
            std::fprintf(stderr, "[na-native] fault registers eax=%08lx ebx=%08lx ecx=%08lx edx=%08lx esi=%08lx edi=%08lx ebp=%08lx esp=%08lx stack=",
                         static_cast<unsigned long>(info->ContextRecord->Eax),
                         static_cast<unsigned long>(info->ContextRecord->Ebx),
                         static_cast<unsigned long>(info->ContextRecord->Ecx),
                         static_cast<unsigned long>(info->ContextRecord->Edx),
                         static_cast<unsigned long>(info->ContextRecord->Esi),
                         static_cast<unsigned long>(info->ContextRecord->Edi),
                         static_cast<unsigned long>(info->ContextRecord->Ebp),
                         static_cast<unsigned long>(info->ContextRecord->Esp));
            for (int i = 0; i < 128; ++i) std::fprintf(stderr, "%s%08lx", i ? "," : "", static_cast<unsigned long>(stack[i]));
            std::fprintf(stderr, "\n");
            na_native_trace_guest_address(pc);
            for (int i = 0; i < 128; ++i) na_native_trace_guest_address(stack[i]);
#elif defined(_M_X64) || defined(__x86_64__)
            const auto* stack = reinterpret_cast<const uintptr_t*>(info->ContextRecord->Rsp);
            std::fprintf(stderr, "[na-native] fault registers rax=%llx rbx=%llx rcx=%llx rdx=%llx rsi=%llx rdi=%llx rbp=%llx rsp=%llx\n",
                         static_cast<unsigned long long>(info->ContextRecord->Rax),
                         static_cast<unsigned long long>(info->ContextRecord->Rbx),
                         static_cast<unsigned long long>(info->ContextRecord->Rcx),
                         static_cast<unsigned long long>(info->ContextRecord->Rdx),
                         static_cast<unsigned long long>(info->ContextRecord->Rsi),
                         static_cast<unsigned long long>(info->ContextRecord->Rdi),
                         static_cast<unsigned long long>(info->ContextRecord->Rbp),
                         static_cast<unsigned long long>(info->ContextRecord->Rsp));
            na_native_trace_guest_address(pc);
            for (int i = 0; i < 128; ++i) na_native_trace_guest_address(stack[i]);
#endif
        }
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

void install_native_exception_trace() noexcept {
    static std::once_flag once;
    if (std::getenv("NA_TRACE_NATIVE")) {
        std::call_once(once, [] { ::AddVectoredExceptionHandler(1, trace_native_exception); });
    }
}
#else
void install_native_exception_trace() noexcept {}
#endif

// --- Helpers C++ (ABI nativa do host, sem conflito .seh_proc com sysv_abi) ---

void* impl_find_class(const char* name) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t h = st.next_handle++;
        st.classes[h] = name ? name : "";
        ++st.counters.classes_found;
        return reinterpret_cast<void*>(h);
    } catch (...) {
        return nullptr;
    }
}

void* impl_get_method_id(const char* name, const char* signature) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t h = st.next_handle++;
        st.method_names[h] = name ? name : "";
        st.method_signatures[h] = signature ? signature : "";
        ++st.counters.methods_resolved;
        return reinterpret_cast<void*>(h);
    } catch (...) {
        return nullptr;
    }
}

std::string impl_method_name(void* method_id) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto it = st.method_names.find(reinterpret_cast<uintptr_t>(method_id));
        return it == st.method_names.end() ? std::string{} : it->second;
    } catch (...) { return {}; }
}

std::string impl_method_signature(void* method_id) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto it = st.method_signatures.find(reinterpret_cast<uintptr_t>(method_id));
        return it == st.method_signatures.end() ? std::string{} : it->second;
    } catch (...) { return {}; }
}

uintptr_t impl_new_opaque_handle(bool iterator = false) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t h = st.next_handle++;
        if (iterator) st.iterator_positions.emplace(h, 0);
        return h;
    } catch (...) { return kJniOpaqueObject; }
}

void* impl_new_file_path(const char* path) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t handle = st.next_handle++;
        st.file_paths[handle] = path ? path : "/data/user/0/com.kiloo.subwaysurf/files";
        return reinterpret_cast<void*>(handle);
    } catch (...) { return nullptr; }
}

std::string impl_file_path(void* file) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const auto it = st.file_paths.find(reinterpret_cast<uintptr_t>(file));
        return it == st.file_paths.end() ? std::string{} : it->second;
    } catch (...) { return {}; }
}

void* impl_new_object_array(int32_t length) noexcept {
    if (length < 0 || length > 1'000'000) return nullptr;
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t handle = st.next_handle++;
        st.object_arrays.emplace(handle, std::vector<void*>(static_cast<size_t>(length), nullptr));
        return reinterpret_cast<void*>(handle);
    } catch (...) { return nullptr; }
}

void* impl_get_object_array_element(void* array, int32_t index) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto it = st.object_arrays.find(reinterpret_cast<uintptr_t>(array));
        if (it == st.object_arrays.end() || index < 0 || static_cast<size_t>(index) >= it->second.size()) return nullptr;
        return it->second[static_cast<size_t>(index)];
    } catch (...) { return nullptr; }
}

void impl_set_object_array_element(void* array, int32_t index, void* value) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto it = st.object_arrays.find(reinterpret_cast<uintptr_t>(array));
        if (it != st.object_arrays.end() && index >= 0 && static_cast<size_t>(index) < it->second.size())
            it->second[static_cast<size_t>(index)] = value;
    } catch (...) {}
}

int32_t impl_object_array_length(void* array) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto it = st.object_arrays.find(reinterpret_cast<uintptr_t>(array));
        return it == st.object_arrays.end() ? -1 : static_cast<int32_t>(it->second.size());
    } catch (...) { return -1; }
}

void* impl_new_interface_proxy(uint64_t callback, void* interfaces) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t handle = st.next_handle++;
        ProxyRecord proxy{static_cast<uintptr_t>(callback), {}};
        auto it = st.object_arrays.find(reinterpret_cast<uintptr_t>(interfaces));
        if (it != st.object_arrays.end()) proxy.interfaces = it->second;
        st.proxies.emplace(handle, std::move(proxy));
        if (std::getenv("NA_TRACE_JNI_METHODS"))
            std::fprintf(stderr, "[na-jni-proxy] created handle=%p callback=%p interface_count=%zu\n",
                reinterpret_cast<void*>(handle), reinterpret_cast<void*>(static_cast<uintptr_t>(callback)),
                st.proxies.at(handle).interfaces.size());
        return reinterpret_cast<void*>(handle);
    } catch (...) { return nullptr; }
}

uint64_t impl_registered_native(const char* class_name, const char* method_name) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const auto it = st.registered_natives.find(std::string(class_name ? class_name : "") + "#" + (method_name ? method_name : ""));
        return it == st.registered_natives.end() ? 0 : it->second;
    } catch (...) { return 0; }
}

uintptr_t impl_class_handle(const char* class_name) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        for (const auto& [handle, name] : st.classes)
            if (name == class_name) return handle;
        return 0;
    } catch (...) { return 0; }
}

bool impl_dispatch_proxy(void* runnable, const char* method_name, const char* signature) noexcept {
    ProxyRecord proxy{};
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const auto it = st.proxies.find(reinterpret_cast<uintptr_t>(runnable));
        if (it == st.proxies.end()) return false;
        proxy = it->second;
    } catch (...) { return false; }

    const uint64_t invoke_addr = impl_registered_native("bitter/jnibridge/JNIBridge", "invoke");
    if (!invoke_addr || !proxy.callback) return false;
    uintptr_t class_handle = 0;
    for (void* interface_class : proxy.interfaces) {
        if (interface_class) { class_handle = reinterpret_cast<uintptr_t>(interface_class); break; }
    }
    if (!class_handle) class_handle = impl_class_handle("java/lang/Runnable");
    const uintptr_t method_handle = reinterpret_cast<uintptr_t>(impl_get_method_id(method_name, signature));
    void* empty_args = impl_new_object_array(0);
    if (!class_handle || !method_handle || !empty_args) return false;

    using InvokeFn = void*(NA_SYSV_ABI *)(void*, void*, int64_t, void*, void*, void*);
    const auto invoke = reinterpret_cast<InvokeFn>(static_cast<uintptr_t>(invoke_addr));
    const auto result = invoke(const_cast<void*>(static_cast<const void*>(&g_jni_env)),
        reinterpret_cast<void*>(impl_class_handle("bitter/jnibridge/JNIBridge")),
        static_cast<int64_t>(proxy.callback), reinterpret_cast<void*>(class_handle),
        reinterpret_cast<void*>(method_handle), empty_args);
    if (std::getenv("NA_TRACE_JNI_METHODS"))
        std::fprintf(stderr, "[na-jni-proxy] dispatched handle=%p callback=%p method=%s result=%p\n",
            runnable, reinterpret_cast<void*>(proxy.callback), method_name, result);
    return true;
}

uint8_t impl_iterator_has_next(void* object) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto it = st.iterator_positions.find(reinterpret_cast<uintptr_t>(object));
        if (it == st.iterator_positions.end()) return 0;
        return static_cast<uint8_t>(it->second++ == 0);
    } catch (...) { return 0; }
}

void* impl_get_field_id(const char* name, const char* signature) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t h = st.next_handle++;
        st.field_names[h] = std::string(name ? name : "") + ":" + (signature ? signature : "");
        ++st.counters.fields_resolved;
        return reinterpret_cast<void*>(h);
    } catch (...) {
        return nullptr;
    }
}

std::string impl_field_name(void* field_id) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const auto it = st.field_names.find(reinterpret_cast<uintptr_t>(field_id));
        return it == st.field_names.end() ? std::string{} : it->second;
    } catch (...) { return {}; }
}

int32_t impl_android_int_field(void* field_id) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const auto it = st.field_names.find(reinterpret_cast<uintptr_t>(field_id));
        if (it == st.field_names.end()) return 0;
        const auto& field = it->second;
        if (field == "versionCode:I") return st.app_version_code;
        if (field == "targetSdkVersion:I") return st.app_target_sdk;
        if (field == "flags:I") return 0;
        return 0;
    } catch (...) { return 0; }
}

void impl_set_android_app_info(int32_t version_code, int32_t target_sdk) noexcept {
    auto& st = state();
    std::lock_guard lock(st.mu);
    st.app_version_code = version_code;
    st.app_target_sdk = target_sdk;
}

void* impl_new_string_utf(const char* utf) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t h = st.next_handle++;
        st.strings[h] = utf ? utf : "";
        return reinterpret_cast<void*>(h);
    } catch (...) {
        return nullptr;
    }
}

void* impl_java_object_method_result(const std::string& name, void* receiver) noexcept {
    if (name == "getPackageCodePath" || name == "getPackageResourcePath")
        return impl_new_string_utf("/data/app/com.kiloo.subwaysurf/base.apk");
    if (name == "getPackageName")
        return impl_new_string_utf("com.kiloo.subwaysurf");
    if (name == "getAbsolutePath" || name == "getCanonicalPath" || name == "getPath") {
        auto path = impl_file_path(receiver);
        if (path.empty()) path = "/data/user/0/com.kiloo.subwaysurf/files";
        return impl_new_string_utf(path.c_str());
    }
    if (name == "getFilesDir")
        return impl_new_file_path("/data/user/0/com.kiloo.subwaysurf/files");
    if (name == "getCacheDir")
        return impl_new_file_path("/data/user/0/com.kiloo.subwaysurf/cache");
    if (name == "getCodeCacheDir")
        return impl_new_file_path("/data/user/0/com.kiloo.subwaysurf/code_cache");
    if (name == "getDataDir")
        return impl_new_file_path("/data/user/0/com.kiloo.subwaysurf");
    if (name == "getExternalFilesDir")
        return impl_new_file_path("/storage/emulated/0/Android/data/com.kiloo.subwaysurf/files");
    if (name == "getObbDir")
        return impl_new_file_path("/obb");
    if (name == "getObbDirs") {
        void* array = impl_new_object_array(1);
        if (array) impl_set_object_array_element(array, 0,
            impl_new_file_path("/obb"));
        return array;
    }
    return nullptr;
}

int32_t impl_get_string_utf_length(void* jstr) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto it = st.strings.find(reinterpret_cast<uintptr_t>(jstr));
        return it == st.strings.end() ? 0 : static_cast<int32_t>(it->second.size());
    } catch (...) {
        return 0;
    }
}

const char* impl_get_string_utf_chars(void* jstr) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto it = st.strings.find(reinterpret_cast<uintptr_t>(jstr));
        return it == st.strings.end() ? "" : it->second.c_str();
    } catch (...) {
        return "";
    }
}

int32_t impl_register_natives(void* clazz, const void* methods, int32_t n_methods) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto class_it = st.classes.find(reinterpret_cast<uintptr_t>(clazz));
        if (class_it != st.classes.end() && methods && n_methods > 0 && n_methods <= 4096) {
            struct NativeMethod { const char* name; const char* signature; void* fn; };
            const auto* entries = static_cast<const NativeMethod*>(methods);
            for (int32_t i = 0; i < n_methods; ++i) {
                if (!entries[i].name || !entries[i].fn) continue;
                size_t name_len = 0;
                while (name_len < 1024 && entries[i].name[name_len] != '\0') ++name_len;
                if (name_len == 1024) continue;
                const std::string name(entries[i].name, name_len);
                const uintptr_t fn = reinterpret_cast<uintptr_t>(entries[i].fn);
                st.registered_natives[class_it->second + "#" + name] = fn;
                if (std::getenv("NA_TRACE_NATIVE")
                    && (class_it->second.find("UnityPlayer") != std::string::npos
                        || class_it->second.find("JNIBridge") != std::string::npos
                        || class_it->second.find("ReflectionHelper") != std::string::npos)) {
                    std::fprintf(stderr, "[na-native] registered %s.%s %s at 0x%p\n",
                                 class_it->second.c_str(), name.c_str(),
                                 entries[i].signature ? entries[i].signature : "",
                                 entries[i].fn);
                }
            }
        }
        if (n_methods > 0) {
            st.counters.natives_registered += static_cast<uint32_t>(n_methods);
        }
        return static_cast<int32_t>(na::jni::JniResult::Ok);
    } catch (...) {
        return static_cast<int32_t>(na::jni::JniResult::Err);
    }
}

void* impl_new_direct_byte_buffer(void* address, int64_t capacity) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t h = st.next_handle++;
        st.buffers[h] = DirectBufferRecord{address, capacity};
        ++st.counters.direct_buffers_created;
        return reinterpret_cast<void*>(h);
    } catch (...) {
        return nullptr;
    }
}

void* impl_get_direct_buffer_address(void* buf) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto it = st.buffers.find(reinterpret_cast<uintptr_t>(buf));
        return it == st.buffers.end() ? nullptr : it->second.ptr;
    } catch (...) {
        return nullptr;
    }
}

int64_t impl_get_direct_buffer_capacity(void* buf) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        auto it = st.buffers.find(reinterpret_cast<uintptr_t>(buf));
        return it == st.buffers.end() ? -1 : it->second.capacity;
    } catch (...) {
        return -1;
    }
}

void impl_register_array(uint64_t handle, void* data, size_t count, size_t element_size) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        st.arrays[static_cast<uintptr_t>(handle)] = {data, count, element_size};
    } catch (...) {}
}

void impl_unregister_array(uint64_t handle) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        st.arrays.erase(static_cast<uintptr_t>(handle));
    } catch (...) {}
}

int32_t impl_array_length(void* array) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const auto it = st.arrays.find(reinterpret_cast<uintptr_t>(array));
        return it == st.arrays.end() ? 0 : static_cast<int32_t>(it->second.count);
    } catch (...) { return 0; }
}

void* impl_array_elements(void* array, size_t element_size, uint8_t* is_copy) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const auto it = st.arrays.find(reinterpret_cast<uintptr_t>(array));
        if (it == st.arrays.end() || it->second.element_size != element_size) return nullptr;
        if (is_copy) *is_copy = 0;
        return it->second.data;
    } catch (...) { return nullptr; }
}

void impl_array_region(void* array, int32_t start, int32_t length, void* data,
                       size_t element_size, bool write_to_array) noexcept {
    if (!data || start < 0 || length < 0) return;
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const auto it = st.arrays.find(reinterpret_cast<uintptr_t>(array));
        if (it == st.arrays.end() || it->second.element_size != element_size) return;
        const size_t begin = static_cast<size_t>(start);
        const size_t size = static_cast<size_t>(length);
        if (begin > it->second.count || size > it->second.count - begin) return;
        auto* array_bytes = static_cast<uint8_t*>(it->second.data) + begin * element_size;
        const size_t byte_count = size * element_size;
        if (write_to_array) std::memcpy(array_bytes, data, byte_count);
        else std::memcpy(data, array_bytes, byte_count);
    } catch (...) {}
}

// --- Trampolins SysV AMD64 (somente noexcept + delegação simples) ---

NA_SYSV_ABI int32_t vm_destroy(void*) noexcept {
    return static_cast<int32_t>(na::jni::JniResult::Ok);
}

NA_SYSV_ABI int32_t vm_attach(void*, void** p_env, void*) noexcept {
    if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-native] AttachCurrentThread out=%p\n", static_cast<void*>(p_env));
    if (p_env) *p_env = const_cast<void*>(static_cast<const void*>(&g_jni_env));
    return static_cast<int32_t>(na::jni::JniResult::Ok);
}

NA_SYSV_ABI int32_t vm_detach(void*) noexcept {
    return static_cast<int32_t>(na::jni::JniResult::Ok);
}

NA_SYSV_ABI int32_t vm_get_env(void*, void** p_env, int32_t version) noexcept {
    if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-native] GetEnv out=%p version=0x%x\n", static_cast<void*>(p_env), version);
    if (!p_env) return static_cast<int32_t>(na::jni::JniResult::Err);
    if (version > static_cast<int32_t>(na::jni::JniVersion::V1_6)) {
        *p_env = nullptr;
        return static_cast<int32_t>(na::jni::JniResult::Eversion);
    }
    *p_env = const_cast<void*>(static_cast<const void*>(&g_jni_env));
    return static_cast<int32_t>(na::jni::JniResult::Ok);
}

template <size_t Slot>
NA_SYSV_ABI intptr_t jni_unimplemented_slot(void*, ...) noexcept {
    if (std::getenv("NA_TRACE_NATIVE")) {
        std::fprintf(stderr, "[na-native] unimplemented JNIEnv slot=%zu callsite=%p\n", Slot,
                     __builtin_return_address(0));
    }
    return 0;
}
NA_SYSV_ABI int32_t jni_get_version(void*) noexcept {
    return static_cast<int32_t>(na::jni::JniVersion::V1_6);
}
NA_SYSV_ABI void* jni_find_class(void*, const char* name) noexcept { return impl_find_class(name); }
NA_SYSV_ABI void* jni_new_global_ref(void*, void* obj) noexcept {
    if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-native] NewGlobalRef object=%p\n", obj);
    return obj;
}
NA_SYSV_ABI void jni_delete_global_ref(void*, void*) noexcept {}
NA_SYSV_ABI void jni_delete_local_ref(void*, void*) noexcept {}
NA_SYSV_ABI int32_t jni_push_local_frame(void*, int32_t) noexcept { return 0; }
NA_SYSV_ABI void* jni_pop_local_frame(void*, void* res) noexcept { return res; }
NA_SYSV_ABI void* jni_new_local_ref(void*, void* obj) noexcept { return obj; }
NA_SYSV_ABI uint8_t jni_exception_check(void*) noexcept { return 0; }
NA_SYSV_ABI int32_t jni_get_java_vm(void*, void** vm) noexcept {
    if (std::getenv("NA_TRACE_NATIVE")) {
        std::fprintf(stderr, "[na-native] GetJavaVM out=%p vm=%p\n", static_cast<void*>(vm),
                     static_cast<void*>(&g_java_vm));
    }
    if (!vm) return static_cast<int32_t>(na::jni::JniResult::Err);
    *vm = const_cast<void*>(static_cast<const void*>(&g_java_vm));
    return static_cast<int32_t>(na::jni::JniResult::Ok);
}
NA_SYSV_ABI void* jni_exception_occurred(void*) noexcept { return nullptr; }
NA_SYSV_ABI void jni_exception_describe(void*) noexcept {}
NA_SYSV_ABI void jni_exception_clear(void*) noexcept {}

NA_SYSV_ABI void* jni_get_method_id(void*, void*, const char* name, const char* signature) noexcept {
    return impl_get_method_id(name, signature);
}
NA_SYSV_ABI void* jni_from_reflected_method(void*, void* method) noexcept { return method; }
NA_SYSV_ABI void* jni_get_field_id(void*, void*, const char* name, const char* signature) noexcept {
    if (std::getenv("NA_TRACE_JNI_METHODS"))
        std::fprintf(stderr, "[na-jni-field] GetFieldID %s %s\n",
                     name ? name : "<null>", signature ? signature : "<null>");
    return impl_get_field_id(name, signature);
}
NA_SYSV_ABI void* jni_new_string_utf(void*, const char* utf) noexcept {
    if (std::getenv("NA_TRACE_JNI_METHODS"))
        std::fprintf(stderr, "[na-jni-method] NewStringUTF %s\n", utf ? utf : "<null>");
    return impl_new_string_utf(utf);
}
NA_SYSV_ABI int32_t jni_get_string_utf_length(void*, void* jstr) noexcept {
    return impl_get_string_utf_length(jstr);
}
NA_SYSV_ABI const char* jni_get_string_utf_chars(void*, void* jstr, uint8_t* is_copy) noexcept {
    if (is_copy) *is_copy = 0;
    const char* value = impl_get_string_utf_chars(jstr);
    if (std::getenv("NA_TRACE_JNI_METHODS"))
        std::fprintf(stderr, "[na-jni-method] GetStringUTFChars %p -> %s\n", jstr, value);
    return value;
}
NA_SYSV_ABI void jni_release_string_utf_chars(void*, void*, const char*) noexcept {}

// Unity queries Android objects through JNI while rendering. The host runtime
// keeps opaque non-null Java handles so native code can complete those queries;
// actual app state remains in the Dalvik bridge.
NA_SYSV_ABI void* jni_object_method(void*, void* receiver, void* method, ...) noexcept {
    const auto name = impl_method_name(method);
    if (void* result = impl_java_object_method_result(name, receiver)) return result;
    if (name == "findLibrary") {
        va_list args;
        va_start(args, method);
        void* requested_handle = va_arg(args, void*);
        va_end(args);
        return impl_find_library(impl_get_string_utf_chars(requested_handle));
    }
    if (std::getenv("NA_TRACE_JNI_METHODS")) {
        const auto signature = impl_method_signature(method);
        if (name == "open" || name == "getString") {
            va_list args;
            va_start(args, method);
            auto* arg = va_arg(args, void*);
            va_end(args);
            std::fprintf(stderr, "[na-jni-method] object %s %s arg=%p:%s callsite=%p\n",
                name.c_str(), signature.c_str(), arg, impl_get_string_utf_chars(arg), __builtin_return_address(0));
        } else {
            std::fprintf(stderr, "[na-jni-method] object %s %s callsite=%p\n",
                name.c_str(), signature.c_str(), __builtin_return_address(0));
        }
    }
    return reinterpret_cast<void*>(impl_new_opaque_handle(name == "iterator"));
}
NA_SYSV_ABI void* jni_object_method_v(void*, void* receiver, void* method, va_list args) noexcept {
    const auto name = impl_method_name(method);
    if (void* result = impl_java_object_method_result(name, receiver)) return result;
    if (name == "findLibrary") {
        va_list copy;
        va_copy(copy, args);
        void* requested_handle = va_arg(copy, void*);
        va_end(copy);
        return impl_find_library(impl_get_string_utf_chars(requested_handle));
    }
    if (name == "open") {
        va_list open_args;
        va_copy(open_args, args);
        auto* path_handle = va_arg(open_args, void*);
        va_end(open_args);
        const char* path = impl_get_string_utf_chars(path_handle);
        std::vector<uint8_t> contents;
        if (path && na::assets::copy_asset(path, contents)) {
            g_jni_last_asset_text.assign(contents.begin(), contents.end());
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-jni] AssetManager.open %s -> %zu bytes\n", path, contents.size());
        } else {
            g_jni_last_asset_text.clear();
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-jni] AssetManager.open %s -> missing\n", path ? path : "<null>");
        }
    }
    if (name == "next") {
        void* result = impl_new_string_utf(g_jni_last_asset_text.c_str());
        if (std::getenv("NA_TRACE_NATIVE"))
            std::fprintf(stderr, "[na-jni] Scanner.next -> jstring=%p bytes=%zu\n", result, g_jni_last_asset_text.size());
        return result;
    }
    if (std::getenv("NA_TRACE_JNI_METHODS")) {
        const auto signature = impl_method_signature(method);
        if (name == "open" || name == "getString") {
            auto* arg = va_arg(args, void*);
            std::fprintf(stderr, "[na-jni-method] object V %s %s arg=%p:%s callsite=%p\n",
                name.c_str(), signature.c_str(), arg, impl_get_string_utf_chars(arg), __builtin_return_address(0));
        } else {
            std::fprintf(stderr, "[na-jni-method] object V %s %s callsite=%p\n",
                name.c_str(), signature.c_str(), __builtin_return_address(0));
        }
    }
    return reinterpret_cast<void*>(impl_new_opaque_handle(name == "iterator"));
}
NA_SYSV_ABI void* jni_object_method_a(void*, void* receiver, void* method, const void* values) noexcept {
    const auto name = impl_method_name(method);
    if (void* result = impl_java_object_method_result(name, receiver)) return result;
    if (name == "findLibrary" && values) {
        union JniValue { uint8_t z; int8_t b; uint16_t c; int16_t s; int32_t i; int64_t j; float f; double d; void* l; };
        const auto* args = static_cast<const JniValue*>(values);
        return impl_find_library(impl_get_string_utf_chars(args[0].l));
    }
    if (std::getenv("NA_TRACE_JNI_METHODS"))
        std::fprintf(stderr, "[na-jni-method] object A %s %s values=%p callsite=%p\n",
            name.c_str(), impl_method_signature(method).c_str(), values, __builtin_return_address(0));
    return reinterpret_cast<void*>(impl_new_opaque_handle(name == "iterator"));
}
NA_SYSV_ABI void* jni_static_object_method(void*, void*, void* method, ...) noexcept {
    const auto name = impl_method_name(method);
    if (name == "newInterfaceProxy") {
        va_list args;
        va_start(args, method);
        const auto callback = va_arg(args, uint64_t);
        void* interfaces = va_arg(args, void*);
        va_end(args);
        return impl_new_interface_proxy(callback, interfaces);
    }
    if (std::getenv("NA_TRACE_JNI_METHODS"))
        std::fprintf(stderr, "[na-jni-method] static object %s %s callsite=%p\n",
            name.c_str(), impl_method_signature(method).c_str(), __builtin_return_address(0));
    return reinterpret_cast<void*>(impl_new_opaque_handle(name == "iterator"));
}
NA_SYSV_ABI void* jni_static_object_method_v(void*, void*, void* method, va_list args) noexcept {
    const auto name = impl_method_name(method);
    if (name == "newInterfaceProxy") {
        va_list copy;
        va_copy(copy, args);
        const auto callback = va_arg(copy, int64_t);
        void* interfaces = va_arg(copy, void*);
        va_end(copy);
        if (std::getenv("NA_TRACE_JNI_METHODS"))
            std::fprintf(stderr, "[na-jni-method] static object V newInterfaceProxy callback=0x%llx interfaces=%p callsite=%p\n",
                static_cast<unsigned long long>(callback), interfaces, __builtin_return_address(0));
        return impl_new_interface_proxy(static_cast<uint64_t>(callback), interfaces);
    } else if (std::getenv("NA_TRACE_JNI_METHODS")) {
        std::fprintf(stderr, "[na-jni-method] static object V %s %s callsite=%p\n",
            name.c_str(), impl_method_signature(method).c_str(), __builtin_return_address(0));
    }
    return reinterpret_cast<void*>(impl_new_opaque_handle(name == "iterator"));
}
NA_SYSV_ABI void* jni_static_object_method_a(void*, void*, void* method, const void* values) noexcept {
    const auto name = impl_method_name(method);
    if (name == "newInterfaceProxy" && values) {
        union JniValue { uint8_t z; int8_t b; uint16_t c; int16_t s; int32_t i; int64_t j; float f; double d; void* l; };
        const auto* args = static_cast<const JniValue*>(values);
        if (std::getenv("NA_TRACE_JNI_METHODS"))
            std::fprintf(stderr, "[na-jni-method] static object A newInterfaceProxy callback=0x%llx interfaces=%p callsite=%p\n",
                static_cast<unsigned long long>(args[0].j), args[1].l, __builtin_return_address(0));
        return impl_new_interface_proxy(static_cast<uint64_t>(args[0].j), args[1].l);
    } else if (std::getenv("NA_TRACE_JNI_METHODS")) {
        std::fprintf(stderr, "[na-jni-method] static object A %s %s values=%p callsite=%p\n",
            name.c_str(), impl_method_signature(method).c_str(), values, __builtin_return_address(0));
    }
    return reinterpret_cast<void*>(impl_new_opaque_handle(name == "iterator"));
}
NA_SYSV_ABI void* jni_get_object_class(void*, void*) noexcept {
    return reinterpret_cast<void*>(kJniOpaqueObject + 1);
}
NA_SYSV_ABI void* jni_get_object_field(void*, void*, void*) noexcept {
    return reinterpret_cast<void*>(kJniOpaqueObject);
}
NA_SYSV_ABI int32_t jni_get_int_field(void*, void*, void* field) noexcept {
    const auto name = impl_field_name(field);
    const auto value = impl_android_int_field(field);
    if (std::getenv("NA_TRACE_JNI_METHODS"))
        std::fprintf(stderr, "[na-jni-field] GetIntField %s -> %d\n", name.c_str(), value);
    return value;
}
NA_SYSV_ABI int32_t jni_get_static_int_field(void*, void*, void* field) noexcept {
    const auto name = impl_field_name(field);
    const int32_t value = name == "SDK_INT:I" ? 28
        : name == "GET_META_DATA:I" ? 0x80 : 0;
    if (std::getenv("NA_TRACE_JNI_METHODS"))
        std::fprintf(stderr, "[na-jni-field] GetStaticIntField %s -> %d\n", name.c_str(), value);
    return value;
}
NA_SYSV_ABI void* jni_new_object(void*, void*, void*, ...) noexcept {
    return reinterpret_cast<void*>(kJniOpaqueObject + 3);
}
NA_SYSV_ABI uint8_t jni_is_instance_of(void*, void* obj, void*) noexcept {
    return static_cast<uint8_t>(obj != nullptr);
}
NA_SYSV_ABI void jni_void_method(void*, void*, void*, ...) noexcept {}
NA_SYSV_ABI uint8_t jni_boolean_method(void*, void* object, void* method, ...) noexcept {
    const auto name = impl_method_name(method);
    if (std::getenv("NA_TRACE_JNI_METHODS")) {
        if (name == "post" || name == "postDelayed") {
            va_list args;
            va_start(args, method);
            void* runnable = va_arg(args, void*);
            const auto delay = name == "postDelayed" ? va_arg(args, int64_t) : 0;
            va_end(args);
            std::fprintf(stderr, "[na-jni-method] boolean %s runnable=%p delay=%lld receiver=%p callsite=%p\n",
                name.c_str(), runnable, static_cast<long long>(delay), object,
                __builtin_return_address(0));
        } else {
            std::fprintf(stderr, "[na-jni-method] boolean %s %s receiver=%p method=%p callsite=%p\n",
                name.c_str(), impl_method_signature(method).c_str(), object, method,
                __builtin_return_address(0));
        }
    }
    if (name == "post" || name == "postDelayed") {
        va_list args;
        va_start(args, method);
        void* runnable = va_arg(args, void*);
        va_end(args);
        (void)impl_dispatch_proxy(runnable, "run", "()V");
        return 1;
    }
    if (name == "isFinishing" || name == "isDestroyed" || name == "isChangingConfigurations"
        || name == "isInMultiWindowMode" || name == "isInPictureInPictureMode"
        || name == "initializeGoogleAr" || name == "containsKey" || name == "getBoolean") return 0;
    if (name == "hasWindowFocus" || name == "isShown" || name == "isAttachedToWindow") return 1;
    if (name == "hasNext") return impl_iterator_has_next(object);
    return 0;
}
NA_SYSV_ABI uint8_t jni_boolean_method_v(void* env, void* object, void* method, va_list args) noexcept {
    const auto name = impl_method_name(method);
    if (name == "post" || name == "postDelayed") {
        va_list copy;
        va_copy(copy, args);
        void* runnable = va_arg(copy, void*);
        const auto delay = name == "postDelayed" ? va_arg(copy, int64_t) : 0;
        va_end(copy);
        if (std::getenv("NA_TRACE_JNI_METHODS"))
            std::fprintf(stderr, "[na-jni-method] boolean V %s runnable=%p delay=%lld receiver=%p callsite=%p\n",
                name.c_str(), runnable, static_cast<long long>(delay), object, __builtin_return_address(0));
        (void)impl_dispatch_proxy(runnable, "run", "()V");
        return 1;
    }
    return jni_boolean_method(env, object, method);
}
NA_SYSV_ABI uint8_t jni_boolean_method_a(void* env, void* object, void* method, const void* values) noexcept {
    const auto name = impl_method_name(method);
    if ((name == "post" || name == "postDelayed") && values) {
        union JniValue { uint8_t z; int8_t b; uint16_t c; int16_t s; int32_t i; int64_t j; float f; double d; void* l; };
        const auto* args = static_cast<const JniValue*>(values);
        const auto delay = name == "postDelayed" ? args[1].j : 0;
        if (std::getenv("NA_TRACE_JNI_METHODS"))
            std::fprintf(stderr, "[na-jni-method] boolean A %s runnable=%p delay=%lld receiver=%p callsite=%p\n",
                name.c_str(), args[0].l, static_cast<long long>(delay), object, __builtin_return_address(0));
        (void)impl_dispatch_proxy(args[0].l, "run", "()V");
        return 1;
    }
    return jni_boolean_method(env, object, method);
}
NA_SYSV_ABI int32_t jni_int_method(void*, void*, void* method, ...) noexcept {
    const auto name = impl_method_name(method);
    if (std::getenv("NA_TRACE_JNI_METHODS"))
        std::fprintf(stderr, "[na-jni-method] int %s %s callsite=%p\n",
            name.c_str(), impl_method_signature(method).c_str(), __builtin_return_address(0));
    if (name == "getWidth" || name == "getHeight") return 820;
    return 0;
}
NA_SYSV_ABI void* jni_new_object_array(void*, int32_t length, void*, void* initial) noexcept {
    void* array = impl_new_object_array(length);
    if (initial) for (int32_t i = 0; i < length; ++i) impl_set_object_array_element(array, i, initial);
    return array;
}
NA_SYSV_ABI void* jni_get_object_array_element(void*, void* array, int32_t index) noexcept {
    return impl_get_object_array_element(array, index);
}
NA_SYSV_ABI void jni_set_object_array_element(void*, void* array, int32_t index, void* value) noexcept {
    impl_set_object_array_element(array, index, value);
}

NA_SYSV_ABI int32_t jni_register_natives(void*, void* clazz, const void* methods, int32_t n_methods) noexcept {
    return impl_register_natives(clazz, methods, n_methods);
}
NA_SYSV_ABI int32_t jni_unregister_natives(void*, void*) noexcept {
    return static_cast<int32_t>(na::jni::JniResult::Ok);
}
NA_SYSV_ABI void* jni_new_direct_byte_buffer(void*, void* address, int64_t capacity) noexcept {
    return impl_new_direct_byte_buffer(address, capacity);
}
NA_SYSV_ABI void* jni_get_direct_buffer_address(void*, void* buf) noexcept {
    return impl_get_direct_buffer_address(buf);
}
NA_SYSV_ABI int64_t jni_get_direct_buffer_capacity(void*, void* buf) noexcept {
    return impl_get_direct_buffer_capacity(buf);
}
NA_SYSV_ABI int32_t jni_get_array_length(void*, void* array) noexcept {
    const int32_t object_length = impl_object_array_length(array);
    return object_length >= 0 ? object_length : impl_array_length(array);
}
NA_SYSV_ABI int64_t* jni_get_long_array_elements(void*, void* array, uint8_t* is_copy) noexcept {
    return static_cast<int64_t*>(impl_array_elements(array, sizeof(int64_t), is_copy));
}
NA_SYSV_ABI void jni_release_long_array_elements(void*, void*, int64_t*, int32_t) noexcept {}
NA_SYSV_ABI int8_t* jni_get_byte_array_elements(void*, void* array, uint8_t* is_copy) noexcept {
    return static_cast<int8_t*>(impl_array_elements(array, sizeof(int8_t), is_copy));
}
NA_SYSV_ABI void jni_release_byte_array_elements(void*, void*, int8_t*, int32_t) noexcept {}
NA_SYSV_ABI void jni_get_long_array_region(void*, void* array, int32_t start, int32_t length,
                                           int64_t* out) noexcept {
    impl_array_region(array, start, length, out, sizeof(int64_t), false);
}
NA_SYSV_ABI void jni_set_long_array_region(void*, void* array, int32_t start, int32_t length,
                                           const int64_t* values) noexcept {
    impl_array_region(array, start, length, const_cast<int64_t*>(values), sizeof(int64_t), true);
}
NA_SYSV_ABI void jni_get_byte_array_region(void*, void* array, int32_t start, int32_t length,
                                           int8_t* out) noexcept {
    impl_array_region(array, start, length, out, sizeof(int8_t), false);
}
NA_SYSV_ABI void jni_set_byte_array_region(void*, void* array, int32_t start, int32_t length,
                                           const int8_t* values) noexcept {
    impl_array_region(array, start, length, const_cast<int8_t*>(values), sizeof(int8_t), true);
}

void init_tables() {
    g_vm_vtable[3] = reinterpret_cast<void*>(&vm_destroy);
    g_vm_vtable[4] = reinterpret_cast<void*>(&vm_attach);
    g_vm_vtable[5] = reinterpret_cast<void*>(&vm_detach);
    g_vm_vtable[6] = reinterpret_cast<void*>(&vm_get_env);
    g_vm_vtable[7] = reinterpret_cast<void*>(&vm_attach);

    [&]<size_t... I>(std::index_sequence<I...>) {
        ((g_env_vtable[I] = reinterpret_cast<void*>(&jni_unimplemented_slot<I>)), ...);
    }(std::make_index_sequence<std::size(g_env_vtable)>{});
    g_env_vtable[4] = reinterpret_cast<void*>(&jni_get_version);
    g_env_vtable[6] = reinterpret_cast<void*>(&jni_find_class);
    g_env_vtable[7] = reinterpret_cast<void*>(&jni_from_reflected_method);
    g_env_vtable[15] = reinterpret_cast<void*>(&jni_exception_occurred);
    g_env_vtable[16] = reinterpret_cast<void*>(&jni_exception_describe);
    g_env_vtable[17] = reinterpret_cast<void*>(&jni_exception_clear);
    g_env_vtable[19] = reinterpret_cast<void*>(&jni_push_local_frame);
    g_env_vtable[20] = reinterpret_cast<void*>(&jni_pop_local_frame);
    g_env_vtable[21] = reinterpret_cast<void*>(&jni_new_global_ref);
    g_env_vtable[22] = reinterpret_cast<void*>(&jni_delete_global_ref);
    g_env_vtable[23] = reinterpret_cast<void*>(&jni_delete_local_ref);
    g_env_vtable[25] = reinterpret_cast<void*>(&jni_new_local_ref);
    g_env_vtable[33] = reinterpret_cast<void*>(&jni_get_method_id);
    g_env_vtable[31] = reinterpret_cast<void*>(&jni_get_object_class);
    g_env_vtable[28] = reinterpret_cast<void*>(&jni_new_object);
    g_env_vtable[29] = reinterpret_cast<void*>(&jni_new_object);
    g_env_vtable[30] = reinterpret_cast<void*>(&jni_new_object);
    g_env_vtable[32] = reinterpret_cast<void*>(&jni_is_instance_of);
    g_env_vtable[34] = reinterpret_cast<void*>(&jni_object_method);
    g_env_vtable[35] = reinterpret_cast<void*>(&jni_object_method_v);
    g_env_vtable[36] = reinterpret_cast<void*>(&jni_object_method_a);
    g_env_vtable[37] = reinterpret_cast<void*>(&jni_boolean_method);
    g_env_vtable[38] = reinterpret_cast<void*>(&jni_boolean_method_v);
    g_env_vtable[39] = reinterpret_cast<void*>(&jni_boolean_method_a);
    g_env_vtable[49] = reinterpret_cast<void*>(&jni_int_method);
    g_env_vtable[50] = reinterpret_cast<void*>(&jni_int_method);
    g_env_vtable[51] = reinterpret_cast<void*>(&jni_int_method);
    g_env_vtable[61] = reinterpret_cast<void*>(&jni_void_method);
    g_env_vtable[62] = reinterpret_cast<void*>(&jni_void_method);
    g_env_vtable[63] = reinterpret_cast<void*>(&jni_void_method);
    g_env_vtable[114] = reinterpret_cast<void*>(&jni_static_object_method);
    g_env_vtable[115] = reinterpret_cast<void*>(&jni_static_object_method_v);
    g_env_vtable[116] = reinterpret_cast<void*>(&jni_static_object_method_a);
    g_env_vtable[117] = reinterpret_cast<void*>(&jni_boolean_method);
    g_env_vtable[118] = reinterpret_cast<void*>(&jni_boolean_method);
    g_env_vtable[119] = reinterpret_cast<void*>(&jni_boolean_method);
    g_env_vtable[129] = reinterpret_cast<void*>(&jni_int_method);
    g_env_vtable[130] = reinterpret_cast<void*>(&jni_int_method);
    g_env_vtable[131] = reinterpret_cast<void*>(&jni_int_method);
    g_env_vtable[150] = reinterpret_cast<void*>(&jni_get_static_int_field);
    g_env_vtable[95] = reinterpret_cast<void*>(&jni_get_object_field);
    g_env_vtable[100] = reinterpret_cast<void*>(&jni_get_int_field);
    g_env_vtable[145] = reinterpret_cast<void*>(&jni_get_object_field);
    g_env_vtable[172] = reinterpret_cast<void*>(&jni_new_object_array);
    g_env_vtable[173] = reinterpret_cast<void*>(&jni_get_object_array_element);
    g_env_vtable[174] = reinterpret_cast<void*>(&jni_set_object_array_element);
    g_env_vtable[94] = reinterpret_cast<void*>(&jni_get_field_id);
    g_env_vtable[113] = reinterpret_cast<void*>(&jni_get_method_id);
    g_env_vtable[144] = reinterpret_cast<void*>(&jni_get_field_id);
    g_env_vtable[167] = reinterpret_cast<void*>(&jni_new_string_utf);
    g_env_vtable[168] = reinterpret_cast<void*>(&jni_get_string_utf_length);
    g_env_vtable[169] = reinterpret_cast<void*>(&jni_get_string_utf_chars);
    g_env_vtable[170] = reinterpret_cast<void*>(&jni_release_string_utf_chars);
    g_env_vtable[171] = reinterpret_cast<void*>(&jni_get_array_length);
    g_env_vtable[184] = reinterpret_cast<void*>(&jni_get_byte_array_elements);
    g_env_vtable[188] = reinterpret_cast<void*>(&jni_get_long_array_elements);
    g_env_vtable[192] = reinterpret_cast<void*>(&jni_release_byte_array_elements);
    g_env_vtable[196] = reinterpret_cast<void*>(&jni_release_long_array_elements);
    g_env_vtable[200] = reinterpret_cast<void*>(&jni_get_byte_array_region);
    g_env_vtable[204] = reinterpret_cast<void*>(&jni_get_long_array_region);
    g_env_vtable[208] = reinterpret_cast<void*>(&jni_set_byte_array_region);
    g_env_vtable[212] = reinterpret_cast<void*>(&jni_set_long_array_region);
    g_env_vtable[215] = reinterpret_cast<void*>(&jni_register_natives);
    g_env_vtable[216] = reinterpret_cast<void*>(&jni_unregister_natives);
    g_env_vtable[228] = reinterpret_cast<void*>(&jni_exception_check);
    g_env_vtable[219] = reinterpret_cast<void*>(&jni_get_java_vm);
    g_env_vtable[229] = reinterpret_cast<void*>(&jni_new_direct_byte_buffer);
    g_env_vtable[230] = reinterpret_cast<void*>(&jni_get_direct_buffer_address);
    g_env_vtable[231] = reinterpret_cast<void*>(&jni_get_direct_buffer_capacity);
}

} // namespace

extern "C" void na_native_set_android_app_info(int32_t version_code, int32_t target_sdk) {
    impl_set_android_app_info(version_code, target_sdk);
}

namespace na::jni {

void* get_java_vm() noexcept {
    std::call_once(g_init_once, init_tables);
    return const_cast<void*>(static_cast<const void*>(&g_java_vm));
}

void* get_jni_env() noexcept {
    std::call_once(g_init_once, init_tables);
    return const_cast<void*>(static_cast<const void*>(&g_jni_env));
}

JniCounters get_counters() noexcept {
    auto& st = state();
    std::lock_guard lock(st.mu);
    return st.counters;
}

void reset_counters() noexcept {
    auto& st = state();
    std::lock_guard lock(st.mu);
    st.counters = JniCounters{};
}

NA_FORCE_ALIGN int32_t invoke_jni_onload(uint64_t fn_addr) noexcept {
    if (fn_addr == 0) return -1;
    install_native_exception_trace();
    using JniOnLoadFn = int32_t(NA_SYSV_ABI*)(void* vm, void* reserved);
    auto fn = reinterpret_cast<JniOnLoadFn>(fn_addr);
    return fn(get_java_vm(), nullptr);
}

NA_FORCE_ALIGN int64_t invoke_java_i64(uint64_t fn_addr, int64_t arg0, int64_t arg1) noexcept {
    if (fn_addr == 0) return 0;
    using JavaI64Fn = int64_t(NA_SYSV_ABI*)(void* env, void* cls, int64_t a0, int64_t a1);
    void* dummy_cls = reinterpret_cast<void*>(0x1234);
    return reinterpret_cast<JavaI64Fn>(fn_addr)(get_jni_env(), dummy_cls, arg0, arg1);
}

NA_FORCE_ALIGN int64_t invoke_java_i64_args(uint64_t fn_addr, uint64_t receiver, const uint64_t* args,
                                             size_t count) noexcept {
    if (fn_addr == 0 || (count != 0 && !args) || count > 8) return 0;
    install_native_exception_trace();
    using JniVariadicFn = int64_t(NA_SYSV_ABI*)(void* env, void* cls, ...);
    const auto fn = reinterpret_cast<JniVariadicFn>(fn_addr);
    void* jni_receiver = reinterpret_cast<void*>(receiver);
    void* env = get_jni_env();
#if defined(__i386__)
    // JNI primitive/object arguments on 32-bit Android occupy 32-bit ABI slots
    // (jlong is the sole 64-bit exception). Passing uint64_t varargs here shifts
    // every argument after the first and, for Unity, loses the Surface jobject.
    const auto* a = reinterpret_cast<const uint32_t*>(args);
    switch (count) {
    case 0: return fn(env, jni_receiver);
    case 1: return fn(env, jni_receiver, a[0]);
    case 2: return fn(env, jni_receiver, a[0], a[2]);
    case 3: return fn(env, jni_receiver, a[0], a[2], a[4]);
    case 4: return fn(env, jni_receiver, a[0], a[2], a[4], a[6]);
    case 5: return fn(env, jni_receiver, a[0], a[2], a[4], a[6], a[8]);
    case 6: return fn(env, jni_receiver, a[0], a[2], a[4], a[6], a[8], a[10]);
    case 7: return fn(env, jni_receiver, a[0], a[2], a[4], a[6], a[8], a[10], a[12]);
    case 8: return fn(env, jni_receiver, a[0], a[2], a[4], a[6], a[8], a[10], a[12], a[14]);
    default: return 0;
    }
#else
    switch (count) {
    case 0: return fn(env, jni_receiver);
    case 1: return fn(env, jni_receiver, args[0]);
    case 2: return fn(env, jni_receiver, args[0], args[1]);
    case 3: return fn(env, jni_receiver, args[0], args[1], args[2]);
    case 4: return fn(env, jni_receiver, args[0], args[1], args[2], args[3]);
    case 5: return fn(env, jni_receiver, args[0], args[1], args[2], args[3], args[4]);
    case 6: return fn(env, jni_receiver, args[0], args[1], args[2], args[3], args[4], args[5]);
    case 7: return fn(env, jni_receiver, args[0], args[1], args[2], args[3], args[4], args[5], args[6]);
    case 8: return fn(env, jni_receiver, args[0], args[1], args[2], args[3], args[4], args[5], args[6], args[7]);
    default: return 0;
    }
#endif
}

void register_primitive_array(uint64_t handle, void* data, size_t count, size_t element_size) noexcept {
    impl_register_array(handle, data, count, element_size);
}

void unregister_primitive_array(uint64_t handle) noexcept {
    impl_unregister_array(handle);
}

uint64_t test_libgdx_direct_buffer(uint64_t new_buf_fn, uint64_t get_addr_fn, uint64_t free_fn,
                                   int32_t size_bytes) noexcept {
    if (!new_buf_fn || !get_addr_fn || !free_fn || size_bytes <= 0) return 0;
    using NewBufFn = void*(NA_SYSV_ABI*)(void* env, void* cls, int32_t size);
    using GetAddrFn = int64_t(NA_SYSV_ABI*)(void* env, void* cls, void* buf);
    using FreeBufFn = void(NA_SYSV_ABI*)(void* env, void* cls, void* buf);

    void* env = get_jni_env();
    void* dummy_cls = reinterpret_cast<void*>(0x1234);

    void* buf_obj = reinterpret_cast<NewBufFn>(new_buf_fn)(env, dummy_cls, size_bytes);
    if (!buf_obj) return 0;
    const int64_t raw_addr = reinterpret_cast<GetAddrFn>(get_addr_fn)(env, dummy_cls, buf_obj);
    reinterpret_cast<FreeBufFn>(free_fn)(env, dummy_cls, buf_obj);
    return raw_addr > 0 ? static_cast<uint64_t>(raw_addr) : 0;
}

} // namespace na::jni

extern "C" uint64_t na_native_find_registered_native(const char* class_name,
                                                        const char* method_name) noexcept {
    if (!class_name || !method_name) return 0;
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const auto it = st.registered_natives.find(std::string(class_name) + "#" + method_name);
        return it == st.registered_natives.end() ? 0 : it->second;
    } catch (...) {
        return 0;
    }
}
