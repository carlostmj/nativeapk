#include "na_gles.hpp"

#include <cstring>
#include <mutex>
#include <string>
#include <string_view>

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <GL/gl.h>
#endif

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_SYSV_ABI __attribute__((sysv_abi))
#else
#define NA_SYSV_ABI
#endif

namespace {

struct ProbeStrings {
    std::mutex mu;
    std::string vendor = "unavailable";
    std::string renderer = "unavailable";
    std::string version = "unavailable";
    bool probed = false;
    bool ok = false;
};

ProbeStrings& probe_cache() {
    static ProbeStrings p;
    return p;
}

#if defined(_WIN32)
void run_win32_gl_probe(ProbeStrings& cache) noexcept {
    WNDCLASSA wc{};
    wc.style = CS_OWNDC;
    wc.lpfnWndProc = DefWindowProcA;
    wc.hInstance = GetModuleHandleA(nullptr);
    wc.lpszClassName = "NativeAPKGlesProbe";
    RegisterClassA(&wc);

    HWND hwnd = CreateWindowExA(
        0, wc.lpszClassName, "Probe", WS_OVERLAPPEDWINDOW, 0, 0, 64, 64,
        nullptr, nullptr, wc.hInstance, nullptr);
    if (!hwnd) {
        return;
    }

    HDC hdc = GetDC(hwnd);
    PIXELFORMATDESCRIPTOR pfd{};
    pfd.nSize = sizeof(pfd);
    pfd.nVersion = 1;
    pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
    pfd.iPixelType = PFD_TYPE_RGBA;
    pfd.cColorBits = 32;
    pfd.cDepthBits = 24;
    pfd.cStencilBits = 8;

    const int pf = ChoosePixelFormat(hdc, &pfd);
    if (pf != 0 && SetPixelFormat(hdc, pf, &pfd)) {
        HGLRC hrc = wglCreateContext(hdc);
        if (hrc) {
            if (wglMakeCurrent(hdc, hrc)) {
                const auto* v = reinterpret_cast<const char*>(glGetString(GL_VENDOR));
                const auto* r = reinterpret_cast<const char*>(glGetString(GL_RENDERER));
                const auto* ver = reinterpret_cast<const char*>(glGetString(GL_VERSION));
                if (v) cache.vendor = v;
                if (r) cache.renderer = r;
                if (ver) cache.version = ver;
                cache.ok = true;
                wglMakeCurrent(nullptr, nullptr);
            }
            wglDeleteContext(hrc);
        }
    }
    ReleaseDC(hwnd, hdc);
    DestroyWindow(hwnd);
}
#endif

// --- Shims SysV AMD64 de OpenGL ES 2.0/3.0 & EGL ---

NA_SYSV_ABI void shim_gl_clear_color(float r, float g, float b, float a) {
#if defined(_WIN32)
    glClearColor(r, g, b, a);
#else
    (void)r; (void)g; (void)b; (void)a;
#endif
}

NA_SYSV_ABI void shim_gl_clear(uint32_t mask) {
#if defined(_WIN32)
    glClear(mask);
#else
    (void)mask;
#endif
}

NA_SYSV_ABI void shim_gl_viewport(int32_t x, int32_t y, int32_t w, int32_t h) {
#if defined(_WIN32)
    glViewport(x, y, w, h);
#else
    (void)x; (void)y; (void)w; (void)h;
#endif
}

NA_SYSV_ABI void shim_gl_enable(uint32_t cap) {
#if defined(_WIN32)
    glEnable(cap);
#else
    (void)cap;
#endif
}

NA_SYSV_ABI void shim_gl_disable(uint32_t cap) {
#if defined(_WIN32)
    glDisable(cap);
#else
    (void)cap;
#endif
}

NA_SYSV_ABI void shim_gl_blend_func(uint32_t sfactor, uint32_t dfactor) {
#if defined(_WIN32)
    glBlendFunc(sfactor, dfactor);
#else
    (void)sfactor; (void)dfactor;
#endif
}

NA_SYSV_ABI uint32_t shim_gl_get_error() {
#if defined(_WIN32)
    return static_cast<uint32_t>(glGetError());
#else
    return 0;
#endif
}

NA_SYSV_ABI const uint8_t* shim_gl_get_string(uint32_t name) {
#if defined(_WIN32)
    return glGetString(name);
#else
    (void)name;
    return reinterpret_cast<const uint8_t*>("NativeAPK OpenGL ES Stub");
#endif
}

NA_SYSV_ABI void shim_gl_get_integerv(uint32_t pname, int32_t* params) {
#if defined(_WIN32)
    glGetIntegerv(pname, reinterpret_cast<GLint*>(params));
#else
    if (params) *params = 0;
    (void)pname;
#endif
}

NA_SYSV_ABI void shim_gl_draw_arrays(uint32_t mode, int32_t first, int32_t count) {
#if defined(_WIN32)
    glDrawArrays(mode, first, count);
#else
    (void)mode; (void)first; (void)count;
#endif
}

NA_SYSV_ABI void shim_gl_draw_elements(
    uint32_t mode, int32_t count, uint32_t type, const void* indices) {
#if defined(_WIN32)
    glDrawElements(mode, count, type, indices);
#else
    (void)mode; (void)count; (void)type; (void)indices;
#endif
}

// --- EGL Shims ---
NA_SYSV_ABI void* shim_egl_get_display(void*) { return reinterpret_cast<void*>(1); }
NA_SYSV_ABI uint32_t shim_egl_initialize(void*, int32_t* maj, int32_t* min) {
    if (maj) *maj = 1;
    if (min) *min = 5;
    return 1;
}
NA_SYSV_ABI uint32_t shim_egl_choose_config(void*, const int32_t*, void** configs, int32_t sz, int32_t* n) {
    if (configs && sz > 0) configs[0] = reinterpret_cast<void*>(2);
    if (n) *n = 1;
    return 1;
}
NA_SYSV_ABI void* shim_egl_create_window_surface(void*, void*, void*, const int32_t*) {
    return reinterpret_cast<void*>(3);
}
NA_SYSV_ABI void* shim_egl_create_context(void*, void*, void*, const int32_t*) {
    return reinterpret_cast<void*>(4);
}
NA_SYSV_ABI uint32_t shim_egl_make_current(void*, void*, void*, void*) { return 1; }
NA_SYSV_ABI uint32_t shim_egl_swap_buffers(void*, void*) { return 1; }
NA_SYSV_ABI void* shim_egl_get_proc_address(const char* name) {
#if defined(_WIN32)
    return name ? reinterpret_cast<void*>(wglGetProcAddress(name)) : nullptr;
#else
    (void)name;
    return nullptr;
#endif
}

struct GlesEntry {
    const char* name;
    void* addr;
};

const GlesEntry kGlesTable[] = {
    {"glClearColor", reinterpret_cast<void*>(&shim_gl_clear_color)},
    {"glClear", reinterpret_cast<void*>(&shim_gl_clear)},
    {"glViewport", reinterpret_cast<void*>(&shim_gl_viewport)},
    {"glEnable", reinterpret_cast<void*>(&shim_gl_enable)},
    {"glDisable", reinterpret_cast<void*>(&shim_gl_disable)},
    {"glBlendFunc", reinterpret_cast<void*>(&shim_gl_blend_func)},
    {"glGetError", reinterpret_cast<void*>(&shim_gl_get_error)},
    {"glGetString", reinterpret_cast<void*>(&shim_gl_get_string)},
    {"glGetIntegerv", reinterpret_cast<void*>(&shim_gl_get_integerv)},
    {"glDrawArrays", reinterpret_cast<void*>(&shim_gl_draw_arrays)},
    {"glDrawElements", reinterpret_cast<void*>(&shim_gl_draw_elements)},
    {"eglGetDisplay", reinterpret_cast<void*>(&shim_egl_get_display)},
    {"eglInitialize", reinterpret_cast<void*>(&shim_egl_initialize)},
    {"eglChooseConfig", reinterpret_cast<void*>(&shim_egl_choose_config)},
    {"eglCreateWindowSurface", reinterpret_cast<void*>(&shim_egl_create_window_surface)},
    {"eglCreateContext", reinterpret_cast<void*>(&shim_egl_create_context)},
    {"eglMakeCurrent", reinterpret_cast<void*>(&shim_egl_make_current)},
    {"eglSwapBuffers", reinterpret_cast<void*>(&shim_egl_swap_buffers)},
    {"eglGetProcAddress", reinterpret_cast<void*>(&shim_egl_get_proc_address)},
};

} // namespace

namespace na::gles {

GpuProbeResult probe_gpu_context() noexcept {
    auto& cache = probe_cache();
    std::lock_guard lock(cache.mu);
    if (!cache.probed) {
        cache.probed = true;
#if defined(_WIN32)
        run_win32_gl_probe(cache);
#endif
    }
    return GpuProbeResult{
#if defined(_WIN32)
        .backend = GraphicsBackend::Win32Wgl,
#elif defined(__linux__)
        .backend = GraphicsBackend::LinuxGlxEgl,
#else
        .backend = GraphicsBackend::None,
#endif
        .context_created = static_cast<uint8_t>(cache.ok ? 1 : 0),
        .vendor = cache.vendor.c_str(),
        .renderer = cache.renderer.c_str(),
        .version = cache.version.c_str(),
    };
}

void* resolve_gles_symbol(const char* name) noexcept {
    if (!name) return nullptr;
    const std::string_view sv(name);
    for (const auto& e : kGlesTable) {
        if (sv == e.name) {
            return e.addr;
        }
    }
    return nullptr;
}

} // namespace na::gles
