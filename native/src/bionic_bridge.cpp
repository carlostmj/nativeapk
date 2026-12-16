#include "na_assets.hpp"
#include "na_bionic.hpp"
#include "na_gles.hpp"
#include "na_input_audio.hpp"
#include "na_native.h"

#include <cerrno>
#include <cmath>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string_view>

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_SYSV_ABI __attribute__((sysv_abi))
#else
#define NA_SYSV_ABI
#endif

namespace {

int g_dummy_errno = 0;

NA_SYSV_ABI void* shim_malloc(size_t sz) { return std::malloc(sz); }
NA_SYSV_ABI void* shim_calloc(size_t n, size_t sz) { return std::calloc(n, sz); }
NA_SYSV_ABI void* shim_realloc(void* p, size_t sz) { return std::realloc(p, sz); }
NA_SYSV_ABI void shim_free(void* p) { std::free(p); }
NA_SYSV_ABI void shim_abort() { std::abort(); }
NA_SYSV_ABI int* shim_errno() { return &g_dummy_errno; }
NA_SYSV_ABI void shim_stack_chk_fail() { std::abort(); }
NA_SYSV_ABI const char* shim_getenv(const char* name) {
    return name ? std::getenv(name) : nullptr;
}
NA_SYSV_ABI void shim_qsort(
    void* base, size_t nmemb, size_t size, int (*compar)(const void*, const void*)) {
    if (base && compar) {
        std::qsort(base, nmemb, size, compar);
    }
}

NA_SYSV_ABI void* shim_memcpy(void* dst, const void* src, size_t n) {
    return std::memcpy(dst, src, n);
}
NA_SYSV_ABI void* shim_memcpy_chk(void* dst, const void* src, size_t n, size_t) {
    return std::memcpy(dst, src, n);
}
NA_SYSV_ABI void* shim_memmove(void* dst, const void* src, size_t n) {
    return std::memmove(dst, src, n);
}
NA_SYSV_ABI void* shim_memset(void* dst, int ch, size_t n) {
    return std::memset(dst, ch, n);
}
NA_SYSV_ABI int shim_memcmp(const void* a, const void* b, size_t n) {
    return std::memcmp(a, b, n);
}
NA_SYSV_ABI const void* shim_memchr(const void* s, int c, size_t n) {
    return std::memchr(s, c, n);
}
NA_SYSV_ABI size_t shim_strlen(const char* s) { return std::strlen(s); }
NA_SYSV_ABI int shim_strcmp(const char* a, const char* b) { return std::strcmp(a, b); }
NA_SYSV_ABI int shim_strncmp(const char* a, const char* b, size_t n) {
    return std::strncmp(a, b, n);
}
NA_SYSV_ABI char* shim_strcpy(char* d, const char* s) { return std::strcpy(d, s); }
NA_SYSV_ABI char* shim_strncpy(char* d, const char* s, size_t n) {
    return std::strncpy(d, s, n);
}
NA_SYSV_ABI char* shim_strcat(char* d, const char* s) { return std::strcat(d, s); }
NA_SYSV_ABI const char* shim_strchr(const char* s, int c) { return std::strchr(s, c); }
NA_SYSV_ABI const char* shim_strrchr(const char* s, int c) { return std::strrchr(s, c); }
NA_SYSV_ABI const char* shim_strstr(const char* a, const char* b) {
    return std::strstr(a, b);
}
NA_SYSV_ABI long shim_strtol(const char* nptr, char** endptr, int base) {
    return std::strtol(nptr, endptr, base);
}

NA_SYSV_ABI int shim_puts(const char* s) { return std::puts(s ? s : ""); }
NA_SYSV_ABI int shim_atoi(const char* s) { return s ? std::atoi(s) : 0; }
NA_SYSV_ABI int shim_vsnprintf(char* buf, size_t sz, const char* fmt, va_list ap) {
    return std::vsnprintf(buf, sz, fmt ? fmt : "", ap);
}
NA_SYSV_ABI void* shim_fopen(const char* path, const char* mode) {
    return (path && mode) ? std::fopen(path, mode) : nullptr;
}
NA_SYSV_ABI size_t shim_fread(void* ptr, size_t size, size_t nmemb, void* stream) {
    return stream ? std::fread(ptr, size, nmemb, static_cast<std::FILE*>(stream)) : 0;
}
NA_SYSV_ABI int shim_fclose(void* stream) {
    return stream ? std::fclose(static_cast<std::FILE*>(stream)) : -1;
}
NA_SYSV_ABI int shim_fseek(void* stream, long offset, int whence) {
    return stream ? std::fseek(static_cast<std::FILE*>(stream), offset, whence) : -1;
}
NA_SYSV_ABI long shim_ftell(void* stream) {
    return stream ? std::ftell(static_cast<std::FILE*>(stream)) : -1;
}

NA_SYSV_ABI int shim_system_property_get(const char* name, char* value) {
    if (name && std::strcmp(name, "ro.build.version.sdk") == 0 && value) {
        std::strcpy(value, "34");
        return 2;
    }
    if (value) value[0] = '\0';
    return 0;
}

NA_SYSV_ABI int shim_android_log_write(int prio, const char* tag, const char* text) {
    std::fprintf(stderr, "[AndroidLog/%d][%s] %s\n", prio, tag ? tag : "?", text ? text : "");
    return 0;
}

NA_SYSV_ABI int shim_android_log_print(int prio, const char* tag, const char* fmt) {
    // Android's variadic format arguments use the guest SysV ABI's va_list
    // layout, which Clang for Windows cannot consume from a host C++ function.
    // Preserve the message text without interpreting guest varargs.
    return shim_android_log_write(prio, tag, fmt);
}

NA_SYSV_ABI void* shim_dlopen(const char* name, int) { return na_native_dlopen(name); }
NA_SYSV_ABI void* shim_dlsym(void* handle, const char* name) {
    if (!name) return nullptr;
    if (handle) return reinterpret_cast<void*>(na_native_dlsym(handle, name));
    return na::bionic::resolve_symbol(name).address;
}
NA_SYSV_ABI int shim_dlclose(void*) { return 0; }
NA_SYSV_ABI const char* shim_dlerror() { return nullptr; }

NA_SYSV_ABI int shim_pthread_mutex_init(void*, const void*) { return 0; }
NA_SYSV_ABI int shim_pthread_mutex_lock(void*) { return 0; }
NA_SYSV_ABI int shim_pthread_mutex_unlock(void*) { return 0; }
NA_SYSV_ABI int shim_pthread_mutex_destroy(void*) { return 0; }
NA_SYSV_ABI int shim_pthread_once(int* ctrl, void (*init_fn)()) {
    if (ctrl && *ctrl == 0) {
        *ctrl = 1;
        if (init_fn) {
            init_fn();
        }
    }
    return 0;
}

NA_SYSV_ABI double shim_sin(double x) { return std::sin(x); }
NA_SYSV_ABI float shim_sinf(float x) { return std::sin(x); }
NA_SYSV_ABI double shim_cos(double x) { return std::cos(x); }
NA_SYSV_ABI float shim_cosf(float x) { return std::cos(x); }
NA_SYSV_ABI double shim_sqrt(double x) { return std::sqrt(x); }
NA_SYSV_ABI float shim_sqrtf(float x) { return std::sqrt(x); }
NA_SYSV_ABI double shim_pow(double a, double b) { return std::pow(a, b); }
NA_SYSV_ABI float shim_powf(float a, float b) { return std::pow(a, b); }
NA_SYSV_ABI double shim_ldexp(double x, int exp) { return std::ldexp(x, exp); }
NA_SYSV_ABI double shim_floor(double x) { return std::floor(x); }
NA_SYSV_ABI double shim_ceil(double x) { return std::ceil(x); }

NA_SYSV_ABI int shim_cxa_atexit(void (*)(void*), void*, void*) { return 0; }
NA_SYSV_ABI void shim_cxa_finalize(void*) {}
NA_SYSV_ABI int shim_cxa_guard_acquire(uint64_t* g) {
    if (g && *g == 0) {
        *g = 1;
        return 1;
    }
    return 0;
}
NA_SYSV_ABI void shim_cxa_guard_release(uint64_t*) {}

NA_SYSV_ABI int32_t shim_native_window_width(void*) { return 820; }
NA_SYSV_ABI int32_t shim_native_window_height(void*) { return 540; }
NA_SYSV_ABI int32_t shim_native_window_set_geom(void*, int32_t, int32_t, int32_t) { return 0; }
NA_SYSV_ABI void shim_native_window_release(void*) {}

NA_SYSV_ABI void* shim_looper_prepare(int) { return reinterpret_cast<void*>(0x4001); }
NA_SYSV_ABI int32_t shim_looper_poll_all(int, int*, int*, void**) { return -1; }
NA_SYSV_ABI void* shim_config_new() { return reinterpret_cast<void*>(0x4002); }
NA_SYSV_ABI void shim_config_from_asset_manager(void*, void*) {}
NA_SYSV_ABI void shim_config_delete(void*) {}

NA_SYSV_ABI intptr_t shim_fallback_stub() { return 0; }

struct SymbolEntry {
    const char* name;
    void* addr;
    na::bionic::SymbolCategory cat;
};

#define SYM_ENTRY(fn, ptr, category) \
    SymbolEntry { fn, reinterpret_cast<void*>(ptr), na::bionic::SymbolCategory::category }

const SymbolEntry kBuiltinSymbols[] = {
    SYM_ENTRY("malloc", &shim_malloc, Memory),
    SYM_ENTRY("calloc", &shim_calloc, Memory),
    SYM_ENTRY("realloc", &shim_realloc, Memory),
    SYM_ENTRY("free", &shim_free, Memory),
    SYM_ENTRY("abort", &shim_abort, Memory),
    SYM_ENTRY("__errno", &shim_errno, Memory),
    SYM_ENTRY("__stack_chk_fail", &shim_stack_chk_fail, Memory),
    SYM_ENTRY("getenv", &shim_getenv, Memory),
    SYM_ENTRY("qsort", &shim_qsort, Memory),

    SYM_ENTRY("memcpy", &shim_memcpy, String),
    SYM_ENTRY("__memcpy_chk", &shim_memcpy_chk, String),
    SYM_ENTRY("memmove", &shim_memmove, String),
    SYM_ENTRY("memset", &shim_memset, String),
    SYM_ENTRY("memcmp", &shim_memcmp, String),
    SYM_ENTRY("memchr", &shim_memchr, String),
    SYM_ENTRY("strlen", &shim_strlen, String),
    SYM_ENTRY("strcmp", &shim_strcmp, String),
    SYM_ENTRY("strncmp", &shim_strncmp, String),
    SYM_ENTRY("strcpy", &shim_strcpy, String),
    SYM_ENTRY("strncpy", &shim_strncpy, String),
    SYM_ENTRY("strcat", &shim_strcat, String),
    SYM_ENTRY("strchr", &shim_strchr, String),
    SYM_ENTRY("strrchr", &shim_strrchr, String),
    SYM_ENTRY("strstr", &shim_strstr, String),
    SYM_ENTRY("strtol", &shim_strtol, String),

    SYM_ENTRY("puts", &shim_puts, Io),
    SYM_ENTRY("atoi", &shim_atoi, Io),
    SYM_ENTRY("vsnprintf", &shim_vsnprintf, Io),
    SYM_ENTRY("fopen", &shim_fopen, Io),
    SYM_ENTRY("fread", &shim_fread, Io),
    SYM_ENTRY("fclose", &shim_fclose, Io),
    SYM_ENTRY("fseek", &shim_fseek, Io),
    SYM_ENTRY("ftell", &shim_ftell, Io),
    SYM_ENTRY("__system_property_get", &shim_system_property_get, AndroidLog),
    SYM_ENTRY("__android_log_write", &shim_android_log_write, AndroidLog),
    SYM_ENTRY("__android_log_print", &shim_android_log_print, AndroidLog),

    SYM_ENTRY("dlopen", &shim_dlopen, DynamicLinker),
    SYM_ENTRY("dlsym", &shim_dlsym, DynamicLinker),
    SYM_ENTRY("dlclose", &shim_dlclose, DynamicLinker),
    SYM_ENTRY("dlerror", &shim_dlerror, DynamicLinker),

    SYM_ENTRY("pthread_mutex_init", &shim_pthread_mutex_init, Threading),
    SYM_ENTRY("pthread_mutex_lock", &shim_pthread_mutex_lock, Threading),
    SYM_ENTRY("pthread_mutex_unlock", &shim_pthread_mutex_unlock, Threading),
    SYM_ENTRY("pthread_mutex_destroy", &shim_pthread_mutex_destroy, Threading),
    SYM_ENTRY("pthread_once", &shim_pthread_once, Threading),

    SYM_ENTRY("sin", &shim_sin, Math),
    SYM_ENTRY("sinf", &shim_sinf, Math),
    SYM_ENTRY("cos", &shim_cos, Math),
    SYM_ENTRY("cosf", &shim_cosf, Math),
    SYM_ENTRY("sqrt", &shim_sqrt, Math),
    SYM_ENTRY("sqrtf", &shim_sqrtf, Math),
    SYM_ENTRY("pow", &shim_pow, Math),
    SYM_ENTRY("powf", &shim_powf, Math),
    SYM_ENTRY("ldexp", &shim_ldexp, Math),
    SYM_ENTRY("floor", &shim_floor, Math),
    SYM_ENTRY("ceil", &shim_ceil, Math),

    SYM_ENTRY("__cxa_atexit", &shim_cxa_atexit, CxxAbi),
    SYM_ENTRY("__cxa_finalize", &shim_cxa_finalize, CxxAbi),
    SYM_ENTRY("__cxa_guard_acquire", &shim_cxa_guard_acquire, CxxAbi),
    SYM_ENTRY("__cxa_guard_release", &shim_cxa_guard_release, CxxAbi),

    SYM_ENTRY("ANativeWindow_getWidth", &shim_native_window_width, GraphicsStub),
    SYM_ENTRY("ANativeWindow_getHeight", &shim_native_window_height, GraphicsStub),
    SYM_ENTRY("ANativeWindow_setBuffersGeometry", &shim_native_window_set_geom, GraphicsStub),
    SYM_ENTRY("ANativeWindow_release", &shim_native_window_release, GraphicsStub),
    SYM_ENTRY("ALooper_prepare", &shim_looper_prepare, Threading),
    SYM_ENTRY("ALooper_pollAll", &shim_looper_poll_all, Threading),
    SYM_ENTRY("AConfiguration_new", &shim_config_new, GraphicsStub),
    SYM_ENTRY("AConfiguration_fromAssetManager", &shim_config_from_asset_manager, GraphicsStub),
    SYM_ENTRY("AConfiguration_delete", &shim_config_delete, GraphicsStub),
};

#undef SYM_ENTRY

} // namespace

namespace na::bionic {

ResolvedSymbol resolve_symbol(const char* name) noexcept {
    if (name != nullptr) {
        const std::string_view sv(name);
        for (const auto& entry : kBuiltinSymbols) {
            if (sv == entry.name) {
                return ResolvedSymbol{entry.addr, entry.cat};
            }
        }
        if (void* asset_addr = na::assets::resolve_asset_symbol(name)) {
            return ResolvedSymbol{asset_addr, SymbolCategory::Io};
        }
        if (void* gles_addr = na::gles::resolve_gles_symbol(name)) {
            return ResolvedSymbol{gles_addr, SymbolCategory::GraphicsStub};
        }
        if (void* input_addr = na::input::resolve_input_symbol(name)) {
            return ResolvedSymbol{input_addr, SymbolCategory::GraphicsStub};
        }
        if (void* audio_addr = na::audio::resolve_audio_symbol(name)) {
            return ResolvedSymbol{audio_addr, SymbolCategory::Io};
        }
#if defined(_WIN32) && defined(__i386__)
        // Android's C runtime exports many ISO C entry points under the same
        // names as the Windows CRT. Reuse those where the ABI matches (i686
        // cdecl) instead of routing an otherwise valid import to a no-op.
        if (HMODULE crt = ::GetModuleHandleW(L"msvcrt.dll")) {
            if (FARPROC proc = ::GetProcAddress(crt, name)) {
                return ResolvedSymbol{reinterpret_cast<void*>(proc), SymbolCategory::Io};
            }
        }
#endif
    }
    return ResolvedSymbol{
        reinterpret_cast<void*>(&shim_fallback_stub),
        SymbolCategory::FallbackStub,
    };
}

} // namespace na::bionic
