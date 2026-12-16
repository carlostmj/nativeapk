#include "na_jni.hpp"

#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <unordered_map>

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_SYSV_ABI __attribute__((sysv_abi))
#else
#define NA_SYSV_ABI
#endif

namespace {

struct DirectBufferRecord {
    void* ptr;
    int64_t capacity;
};

struct JniRuntimeState {
    std::mutex mu;
    uintptr_t next_handle = 0x1000;
    std::unordered_map<uintptr_t, std::string> classes;
    std::unordered_map<uintptr_t, std::string> strings;
    std::unordered_map<uintptr_t, DirectBufferRecord> buffers;
    na::jni::JniCounters counters{};
};

JniRuntimeState& state() {
    static JniRuntimeState s;
    return s;
}

void* g_vm_vtable[8]{};
void* g_env_vtable[232]{};
const void* g_java_vm = g_vm_vtable;
const void* g_jni_env = g_env_vtable;
std::once_flag g_init_once;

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

void* impl_get_method_id() noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t h = st.next_handle++;
        ++st.counters.methods_resolved;
        return reinterpret_cast<void*>(h);
    } catch (...) {
        return nullptr;
    }
}

void* impl_get_field_id() noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
        const uintptr_t h = st.next_handle++;
        ++st.counters.fields_resolved;
        return reinterpret_cast<void*>(h);
    } catch (...) {
        return nullptr;
    }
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

int32_t impl_register_natives(int32_t n_methods) noexcept {
    try {
        auto& st = state();
        std::lock_guard lock(st.mu);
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

// --- Trampolins SysV AMD64 (somente noexcept + delegação simples) ---

NA_SYSV_ABI int32_t vm_destroy(void*) noexcept {
    return static_cast<int32_t>(na::jni::JniResult::Ok);
}

NA_SYSV_ABI int32_t vm_attach(void*, void** p_env, void*) noexcept {
    if (p_env) *p_env = const_cast<void*>(static_cast<const void*>(&g_jni_env));
    return static_cast<int32_t>(na::jni::JniResult::Ok);
}

NA_SYSV_ABI int32_t vm_detach(void*) noexcept {
    return static_cast<int32_t>(na::jni::JniResult::Ok);
}

NA_SYSV_ABI int32_t vm_get_env(void*, void** p_env, int32_t version) noexcept {
    if (!p_env) return static_cast<int32_t>(na::jni::JniResult::Err);
    if (version > static_cast<int32_t>(na::jni::JniVersion::V1_6)) {
        *p_env = nullptr;
        return static_cast<int32_t>(na::jni::JniResult::Eversion);
    }
    *p_env = const_cast<void*>(static_cast<const void*>(&g_jni_env));
    return static_cast<int32_t>(na::jni::JniResult::Ok);
}

NA_SYSV_ABI intptr_t jni_unimplemented() noexcept { return 0; }
NA_SYSV_ABI int32_t jni_get_version(void*) noexcept {
    return static_cast<int32_t>(na::jni::JniVersion::V1_6);
}
NA_SYSV_ABI void* jni_find_class(void*, const char* name) noexcept { return impl_find_class(name); }
NA_SYSV_ABI void* jni_new_global_ref(void*, void* obj) noexcept { return obj; }
NA_SYSV_ABI void jni_delete_global_ref(void*, void*) noexcept {}
NA_SYSV_ABI void jni_delete_local_ref(void*, void*) noexcept {}
NA_SYSV_ABI int32_t jni_push_local_frame(void*, int32_t) noexcept { return 0; }
NA_SYSV_ABI void* jni_pop_local_frame(void*, void* res) noexcept { return res; }
NA_SYSV_ABI void* jni_new_local_ref(void*, void* obj) noexcept { return obj; }
NA_SYSV_ABI uint8_t jni_exception_check(void*) noexcept { return 0; }
NA_SYSV_ABI void* jni_exception_occurred(void*) noexcept { return nullptr; }
NA_SYSV_ABI void jni_exception_describe(void*) noexcept {}
NA_SYSV_ABI void jni_exception_clear(void*) noexcept {}

NA_SYSV_ABI void* jni_get_method_id(void*, void*, const char*, const char*) noexcept {
    return impl_get_method_id();
}
NA_SYSV_ABI void* jni_get_field_id(void*, void*, const char*, const char*) noexcept {
    return impl_get_field_id();
}
NA_SYSV_ABI void* jni_new_string_utf(void*, const char* utf) noexcept {
    return impl_new_string_utf(utf);
}
NA_SYSV_ABI int32_t jni_get_string_utf_length(void*, void* jstr) noexcept {
    return impl_get_string_utf_length(jstr);
}
NA_SYSV_ABI const char* jni_get_string_utf_chars(void*, void* jstr, uint8_t* is_copy) noexcept {
    if (is_copy) *is_copy = 0;
    return impl_get_string_utf_chars(jstr);
}
NA_SYSV_ABI void jni_release_string_utf_chars(void*, void*, const char*) noexcept {}

NA_SYSV_ABI int32_t jni_register_natives(void*, void*, const void*, int32_t n_methods) noexcept {
    return impl_register_natives(n_methods);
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

void init_tables() {
    g_vm_vtable[3] = reinterpret_cast<void*>(&vm_destroy);
    g_vm_vtable[4] = reinterpret_cast<void*>(&vm_attach);
    g_vm_vtable[5] = reinterpret_cast<void*>(&vm_detach);
    g_vm_vtable[6] = reinterpret_cast<void*>(&vm_get_env);
    g_vm_vtable[7] = reinterpret_cast<void*>(&vm_attach);

    for (auto& slot : g_env_vtable) {
        slot = reinterpret_cast<void*>(&jni_unimplemented);
    }
    g_env_vtable[4] = reinterpret_cast<void*>(&jni_get_version);
    g_env_vtable[6] = reinterpret_cast<void*>(&jni_find_class);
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
    g_env_vtable[94] = reinterpret_cast<void*>(&jni_get_field_id);
    g_env_vtable[113] = reinterpret_cast<void*>(&jni_get_method_id);
    g_env_vtable[144] = reinterpret_cast<void*>(&jni_get_field_id);
    g_env_vtable[167] = reinterpret_cast<void*>(&jni_new_string_utf);
    g_env_vtable[168] = reinterpret_cast<void*>(&jni_get_string_utf_length);
    g_env_vtable[169] = reinterpret_cast<void*>(&jni_get_string_utf_chars);
    g_env_vtable[170] = reinterpret_cast<void*>(&jni_release_string_utf_chars);
    g_env_vtable[215] = reinterpret_cast<void*>(&jni_register_natives);
    g_env_vtable[216] = reinterpret_cast<void*>(&jni_unregister_natives);
    g_env_vtable[228] = reinterpret_cast<void*>(&jni_exception_check);
    g_env_vtable[229] = reinterpret_cast<void*>(&jni_new_direct_byte_buffer);
    g_env_vtable[230] = reinterpret_cast<void*>(&jni_get_direct_buffer_address);
    g_env_vtable[231] = reinterpret_cast<void*>(&jni_get_direct_buffer_capacity);
}

} // namespace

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

int32_t invoke_jni_onload(uint64_t fn_addr) noexcept {
    if (fn_addr == 0) return -1;
    using JniOnLoadFn = int32_t(NA_SYSV_ABI*)(void* vm, void* reserved);
    auto fn = reinterpret_cast<JniOnLoadFn>(fn_addr);
    return fn(get_java_vm(), nullptr);
}

int64_t invoke_java_i64(uint64_t fn_addr, int64_t arg0, int64_t arg1) noexcept {
    if (fn_addr == 0) return 0;
    using JavaI64Fn = int64_t(NA_SYSV_ABI*)(void* env, void* cls, int64_t a0, int64_t a1);
    void* dummy_cls = reinterpret_cast<void*>(0x1234);
    return reinterpret_cast<JavaI64Fn>(fn_addr)(get_jni_env(), dummy_cls, arg0, arg1);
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
