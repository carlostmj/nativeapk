#include "na_gles.hpp"

#include <cmath>
#include <cstdio>
#include <cstdlib>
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

struct ActiveWin32Surface {
    HWND hwnd = nullptr;
    HDC hdc = nullptr;
    HGLRC hrc = nullptr;
};
ActiveWin32Surface g_surface;
#endif

// --- Shims SysV AMD64 de OpenGL ES 2.0/3.0 & EGL ---

NA_SYSV_ABI void shim_gl_clear_color(float r, float g, float b, float a) {
#if defined(_WIN32)
    static int traced = 0;
    if (traced++ == 0 && std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-gles] glClearColor\n");
    glClearColor(r, g, b, a);
#else
    (void)r; (void)g; (void)b; (void)a;
#endif
}

NA_SYSV_ABI void shim_gl_clear(uint32_t mask) {
#if defined(_WIN32)
    static int traced = 0;
    if (traced++ == 0 && std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-gles] glClear mask=0x%x\n", mask);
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
    static int traced = 0;
    if (traced++ == 0 && std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-gles] glDrawArrays\n");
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

NA_SYSV_ABI void shim_gl_gen_textures(int32_t n, uint32_t* textures) {
#if defined(_WIN32)
    glGenTextures(n, textures);
#else
    (void)n; (void)textures;
#endif
}

NA_SYSV_ABI void shim_gl_bind_texture(uint32_t target, uint32_t texture) {
#if defined(_WIN32)
    glBindTexture(target, texture);
#else
    (void)target; (void)texture;
#endif
}

NA_SYSV_ABI void shim_gl_tex_image_2d(
    uint32_t target, int32_t level, int32_t internalformat, int32_t width, int32_t height,
    int32_t border, uint32_t format, uint32_t type, const void* data) {
#if defined(_WIN32)
    glTexImage2D(target, level, internalformat, width, height, border, format, type, data);
#else
    (void)target; (void)level; (void)internalformat; (void)width; (void)height;
    (void)border; (void)format; (void)type; (void)data;
#endif
}

NA_SYSV_ABI void shim_gl_tex_parameteri(uint32_t target, uint32_t pname, int32_t param) {
#if defined(_WIN32)
    glTexParameteri(target, pname, param);
#else
    (void)target; (void)pname; (void)param;
#endif
}

NA_SYSV_ABI void shim_gl_delete_textures(int32_t n, const uint32_t* textures) {
#if defined(_WIN32)
    glDeleteTextures(n, textures);
#else
    (void)n; (void)textures;
#endif
}

#if defined(_WIN32)
template <typename FnPtr>
FnPtr load_wgl_proc(const char* name) noexcept {
    const auto addr = reinterpret_cast<uintptr_t>(wglGetProcAddress(name));
    return reinterpret_cast<FnPtr>(addr);
}
#endif

NA_SYSV_ABI uint32_t shim_gl_create_shader(uint32_t type) {
#if defined(_WIN32)
    static int traced = 0;
    if (traced++ == 0 && std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-gles] glCreateShader type=0x%x\n", type);
    using Fn = uint32_t(WINAPI*)(uint32_t);
    if (auto fn = load_wgl_proc<Fn>("glCreateShader")) return fn(type);
#endif
    (void)type;
    return 1;
}

NA_SYSV_ABI void shim_gl_shader_source(
    uint32_t shader, int32_t count, const char* const* str, const int32_t* len) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t, int32_t, const char* const*, const int32_t*);
    if (auto fn = load_wgl_proc<Fn>("glShaderSource")) fn(shader, count, str, len);
#else
    (void)shader; (void)count; (void)str; (void)len;
#endif
}

NA_SYSV_ABI void shim_gl_compile_shader(uint32_t shader) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t);
    if (auto fn = load_wgl_proc<Fn>("glCompileShader")) fn(shader);
#else
    (void)shader;
#endif
}

NA_SYSV_ABI uint32_t shim_gl_create_program() {
#if defined(_WIN32)
    using Fn = uint32_t(WINAPI*)();
    if (auto fn = load_wgl_proc<Fn>("glCreateProgram")) return fn();
#endif
    return 1;
}

NA_SYSV_ABI void shim_gl_attach_shader(uint32_t program, uint32_t shader) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t, uint32_t);
    if (auto fn = load_wgl_proc<Fn>("glAttachShader")) fn(program, shader);
#else
    (void)program; (void)shader;
#endif
}

NA_SYSV_ABI void shim_gl_link_program(uint32_t program) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t);
    if (auto fn = load_wgl_proc<Fn>("glLinkProgram")) fn(program);
#else
    (void)program;
#endif
}

NA_SYSV_ABI void shim_gl_use_program(uint32_t program) {
#if defined(_WIN32)
    static int traced = 0;
    if (traced++ == 0 && std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-gles] glUseProgram\n");
    using Fn = void(WINAPI*)(uint32_t);
    if (auto fn = load_wgl_proc<Fn>("glUseProgram")) fn(program);
#else
    (void)program;
#endif
}

NA_SYSV_ABI void shim_gl_get_shaderiv(uint32_t shader, uint32_t pname, int32_t* params) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t, uint32_t, int32_t*);
    if (auto fn = load_wgl_proc<Fn>("glGetShaderiv")) { fn(shader, pname, params); return; }
#endif
    if (params) *params = 1;
    (void)shader; (void)pname;
}

NA_SYSV_ABI void shim_gl_get_programiv(uint32_t program, uint32_t pname, int32_t* params) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t, uint32_t, int32_t*);
    if (auto fn = load_wgl_proc<Fn>("glGetProgramiv")) { fn(program, pname, params); return; }
#endif
    if (params) *params = 1;
    (void)program; (void)pname;
}

NA_SYSV_ABI int32_t shim_gl_get_uniform_location(uint32_t program, const char* name) {
#if defined(_WIN32)
    using Fn = int32_t(WINAPI*)(uint32_t, const char*);
    if (auto fn = load_wgl_proc<Fn>("glGetUniformLocation")) return fn(program, name);
#endif
    (void)program; (void)name;
    return 0;
}

NA_SYSV_ABI int32_t shim_gl_get_attrib_location(uint32_t program, const char* name) {
#if defined(_WIN32)
    using Fn = int32_t(WINAPI*)(uint32_t, const char*);
    if (auto fn = load_wgl_proc<Fn>("glGetAttribLocation")) return fn(program, name);
#endif
    (void)program; (void)name;
    return 0;
}

NA_SYSV_ABI void shim_gl_enable_vertex_attrib_array(uint32_t index) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t);
    if (auto fn = load_wgl_proc<Fn>("glEnableVertexAttribArray")) fn(index);
#else
    (void)index;
#endif
}

NA_SYSV_ABI void shim_gl_vertex_attrib_pointer(
    uint32_t index, int32_t size, uint32_t type, uint8_t norm, int32_t stride, const void* ptr) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t, int32_t, uint32_t, uint8_t, int32_t, const void*);
    if (auto fn = load_wgl_proc<Fn>("glVertexAttribPointer")) {
        fn(index, size, type, norm, stride, ptr);
    }
#else
    (void)index; (void)size; (void)type; (void)norm; (void)stride; (void)ptr;
#endif
}

NA_SYSV_ABI void shim_gl_gen_buffers(int32_t n, uint32_t* buffers) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(int32_t, uint32_t*);
    if (auto fn = load_wgl_proc<Fn>("glGenBuffers")) fn(n, buffers);
#else
    (void)n; (void)buffers;
#endif
}

NA_SYSV_ABI void shim_gl_bind_buffer(uint32_t target, uint32_t buffer) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t, uint32_t);
    if (auto fn = load_wgl_proc<Fn>("glBindBuffer")) fn(target, buffer);
#else
    (void)target; (void)buffer;
#endif
}

NA_SYSV_ABI void shim_gl_buffer_data(uint32_t target, intptr_t size, const void* data, uint32_t usage) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t, intptr_t, const void*, uint32_t);
    if (auto fn = load_wgl_proc<Fn>("glBufferData")) fn(target, size, data, usage);
#else
    (void)target; (void)size; (void)data; (void)usage;
#endif
}

NA_SYSV_ABI void shim_gl_active_texture(uint32_t texture) {
#if defined(_WIN32)
    using Fn = void(WINAPI*)(uint32_t);
    if (auto fn = load_wgl_proc<Fn>("glActiveTexture")) fn(texture);
#else
    (void)texture;
#endif
}

// --- EGL Shims ---
constexpr uint32_t kEglSuccess = 0x3000;
constexpr uint32_t kEglBadDisplay = 0x3008;
constexpr uint32_t kEglBadSurface = 0x300D;
constexpr uint32_t kEglBadContext = 0x3006;
thread_local uint32_t g_egl_error = kEglSuccess;
thread_local void* g_egl_context = nullptr;
thread_local void* g_egl_draw_surface = nullptr;
void trace_egl(const char* name) noexcept {
    if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-egl] %s\n", name);
}

NA_SYSV_ABI void* shim_egl_get_display(void*) {
    trace_egl("eglGetDisplay");
    return reinterpret_cast<void*>(1);
}
NA_SYSV_ABI uint32_t shim_egl_initialize(void*, int32_t* maj, int32_t* min) {
    trace_egl("eglInitialize");
    if (maj) *maj = 1;
    if (min) *min = 5;
    return 1;
}
NA_SYSV_ABI uint32_t shim_egl_choose_config(void*, const int32_t*, void** configs, int32_t sz, int32_t* n) {
    trace_egl("eglChooseConfig");
    if (configs && sz > 0) configs[0] = reinterpret_cast<void*>(2);
    if (n) *n = 1;
    return 1;
}
NA_SYSV_ABI void* shim_egl_create_window_surface(void*, void*, void*, const int32_t*) {
    trace_egl("eglCreateWindowSurface");
#if defined(_WIN32)
    if (!g_surface.hdc || !g_surface.hrc) { g_egl_error = kEglBadSurface; return nullptr; }
#endif
    return reinterpret_cast<void*>(3);
}
NA_SYSV_ABI void* shim_egl_create_context(void*, void*, void*, const int32_t*) {
    trace_egl("eglCreateContext");
#if defined(_WIN32)
    if (!g_surface.hrc) { g_egl_error = kEglBadContext; return nullptr; }
#endif
    return reinterpret_cast<void*>(4);
}
NA_SYSV_ABI uint32_t shim_egl_make_current(void*, void* draw, void* read, void* context) {
    trace_egl("eglMakeCurrent");
#if defined(_WIN32)
    if (!context) {
        g_egl_context = g_egl_draw_surface = nullptr;
        return wglMakeCurrent(nullptr, nullptr) ? 1u : 0u;
    }
    if (!g_surface.hdc || !g_surface.hrc || context != reinterpret_cast<void*>(4) ||
        (draw && draw != reinterpret_cast<void*>(3)) || (read && read != reinterpret_cast<void*>(3))) {
        g_egl_error = kEglBadContext;
        return 0;
    }
    if (!wglMakeCurrent(g_surface.hdc, g_surface.hrc)) { g_egl_error = kEglBadContext; return 0; }
#endif
    g_egl_context = context;
    g_egl_draw_surface = draw;
    return 1;
}
NA_SYSV_ABI uint32_t shim_egl_swap_buffers(void*, void*) {
    static int traced = 0;
    if (traced++ == 0) trace_egl("eglSwapBuffers (first frame)");
#if defined(_WIN32)
    if (g_surface.hdc) {
        SwapBuffers(g_surface.hdc);
    }
#endif
    return 1;
}
NA_SYSV_ABI void* shim_egl_get_proc_address(const char* name) {
    trace_egl("eglGetProcAddress");
#if defined(_WIN32)
    if (name) {
        if (void* shim = na::gles::resolve_gles_symbol(name)) return shim;
    }
    return name ? reinterpret_cast<void*>(wglGetProcAddress(name)) : nullptr;
#else
    (void)name;
    return nullptr;
#endif
}
NA_SYSV_ABI uint32_t shim_egl_get_error() {
    const auto e = g_egl_error; g_egl_error = kEglSuccess; return e;
}
NA_SYSV_ABI uint32_t shim_egl_query_surface(void*, void* surface, int32_t attr, int32_t* value) {
    if (!value || surface != reinterpret_cast<void*>(3)) { g_egl_error = kEglBadSurface; return 0; }
    if (attr == 0x3057) *value = 820;       // EGL_WIDTH
    else if (attr == 0x3056) *value = 540;  // EGL_HEIGHT
    else if (attr == 0x3090) *value = 0;    // EGL_CONFIG_ID
    else *value = 0;
    return 1;
}
NA_SYSV_ABI uint32_t shim_egl_get_config_attrib(void*, void*, int32_t attr, int32_t* value) {
    if (!value) return 0;
    switch (attr) {
        case 0x3024: *value = 8; break; // EGL_RED_SIZE
        case 0x3023: *value = 8; break; // EGL_GREEN_SIZE
        case 0x3022: *value = 8; break; // EGL_BLUE_SIZE
        case 0x3021: *value = 8; break; // EGL_ALPHA_SIZE
        case 0x3025: *value = 24; break; // EGL_DEPTH_SIZE
        case 0x3026: *value = 8; break; // EGL_STENCIL_SIZE
        case 0x3033: *value = 4; break; // EGL_SURFACE_TYPE: WINDOW_BIT | PBUFFER_BIT
        case 0x3040: *value = 4; break; // EGL_RENDERABLE_TYPE: ES2_BIT
        case 0x3028: *value = 0x3038; break; // EGL_CONFIG_CAVEAT: NONE
        default: *value = 0; break;
    }
    return 1;
}
NA_SYSV_ABI void* shim_egl_create_pbuffer_surface(void*, void*, const int32_t*) {
    return reinterpret_cast<void*>(3);
}
NA_SYSV_ABI uint32_t shim_egl_destroy_context(void*, void* ctx) {
    if (ctx == g_egl_context) {
#if defined(_WIN32)
        (void)wglMakeCurrent(nullptr, nullptr);
#endif
        g_egl_context = nullptr;
        g_egl_draw_surface = nullptr;
    }
    return 1;
}
NA_SYSV_ABI uint32_t shim_egl_destroy_surface(void*, void* surface) {
    if (surface == g_egl_draw_surface) g_egl_draw_surface = nullptr;
    return 1;
}
NA_SYSV_ABI uint32_t shim_egl_terminate(void*) { return 1; }
NA_SYSV_ABI uint32_t shim_egl_swap_interval(void*, int32_t) { return 1; }
NA_SYSV_ABI const char* shim_egl_query_string(void*, int32_t name) {
    switch (name) {
        case 0x3053: return "1.5 NativeAPK EGL"; // EGL_VERSION
        case 0x3054: return "NativeAPK"; // EGL_VENDOR
        case 0x3055: return "EGL_KHR_surfaceless_context EGL_EXT_buffer_age";
        case 0x308D: return "OpenGL_ES"; // EGL_CLIENT_APIS
        default: return "";
    }
}
NA_SYSV_ABI void* shim_egl_get_current_context() { return g_egl_context; }
NA_SYSV_ABI void* shim_egl_get_current_surface(int32_t) { return g_egl_draw_surface; }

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
    {"glGenTextures", reinterpret_cast<void*>(&shim_gl_gen_textures)},
    {"glBindTexture", reinterpret_cast<void*>(&shim_gl_bind_texture)},
    {"glTexImage2D", reinterpret_cast<void*>(&shim_gl_tex_image_2d)},
    {"glTexParameteri", reinterpret_cast<void*>(&shim_gl_tex_parameteri)},
    {"glDeleteTextures", reinterpret_cast<void*>(&shim_gl_delete_textures)},
    {"glCreateShader", reinterpret_cast<void*>(&shim_gl_create_shader)},
    {"glShaderSource", reinterpret_cast<void*>(&shim_gl_shader_source)},
    {"glCompileShader", reinterpret_cast<void*>(&shim_gl_compile_shader)},
    {"glCreateProgram", reinterpret_cast<void*>(&shim_gl_create_program)},
    {"glAttachShader", reinterpret_cast<void*>(&shim_gl_attach_shader)},
    {"glLinkProgram", reinterpret_cast<void*>(&shim_gl_link_program)},
    {"glUseProgram", reinterpret_cast<void*>(&shim_gl_use_program)},
    {"glGetShaderiv", reinterpret_cast<void*>(&shim_gl_get_shaderiv)},
    {"glGetProgramiv", reinterpret_cast<void*>(&shim_gl_get_programiv)},
    {"glGetUniformLocation", reinterpret_cast<void*>(&shim_gl_get_uniform_location)},
    {"glGetAttribLocation", reinterpret_cast<void*>(&shim_gl_get_attrib_location)},
    {"glEnableVertexAttribArray", reinterpret_cast<void*>(&shim_gl_enable_vertex_attrib_array)},
    {"glVertexAttribPointer", reinterpret_cast<void*>(&shim_gl_vertex_attrib_pointer)},
    {"glGenBuffers", reinterpret_cast<void*>(&shim_gl_gen_buffers)},
    {"glBindBuffer", reinterpret_cast<void*>(&shim_gl_bind_buffer)},
    {"glBufferData", reinterpret_cast<void*>(&shim_gl_buffer_data)},
    {"glActiveTexture", reinterpret_cast<void*>(&shim_gl_active_texture)},
    {"eglGetDisplay", reinterpret_cast<void*>(&shim_egl_get_display)},
    {"eglInitialize", reinterpret_cast<void*>(&shim_egl_initialize)},
    {"eglChooseConfig", reinterpret_cast<void*>(&shim_egl_choose_config)},
    {"eglCreateWindowSurface", reinterpret_cast<void*>(&shim_egl_create_window_surface)},
    {"eglCreateContext", reinterpret_cast<void*>(&shim_egl_create_context)},
    {"eglMakeCurrent", reinterpret_cast<void*>(&shim_egl_make_current)},
    {"eglSwapBuffers", reinterpret_cast<void*>(&shim_egl_swap_buffers)},
    {"eglGetProcAddress", reinterpret_cast<void*>(&shim_egl_get_proc_address)},
    {"eglGetError", reinterpret_cast<void*>(&shim_egl_get_error)},
    {"eglQuerySurface", reinterpret_cast<void*>(&shim_egl_query_surface)},
    {"eglGetConfigAttrib", reinterpret_cast<void*>(&shim_egl_get_config_attrib)},
    {"eglCreatePbufferSurface", reinterpret_cast<void*>(&shim_egl_create_pbuffer_surface)},
    {"eglDestroyContext", reinterpret_cast<void*>(&shim_egl_destroy_context)},
    {"eglDestroySurface", reinterpret_cast<void*>(&shim_egl_destroy_surface)},
    {"eglTerminate", reinterpret_cast<void*>(&shim_egl_terminate)},
    {"eglSwapInterval", reinterpret_cast<void*>(&shim_egl_swap_interval)},
    {"eglQueryString", reinterpret_cast<void*>(&shim_egl_query_string)},
    {"eglGetCurrentContext", reinterpret_cast<void*>(&shim_egl_get_current_context)},
    {"eglGetCurrentSurface", reinterpret_cast<void*>(&shim_egl_get_current_surface)},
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
#if defined(_WIN32)
    if (sv.rfind("gl", 0) == 0) {
        if (void* ext = reinterpret_cast<void*>(wglGetProcAddress(name))) {
            return ext;
        }
    }
#endif
    return nullptr;
}

uint8_t attach_window_surface(void* native_hwnd) noexcept {
#if !defined(_WIN32)
    (void)native_hwnd;
    return 0;
#else
    detach_window_surface();
    HWND hwnd = static_cast<HWND>(native_hwnd);
    if (!hwnd) return 0;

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
    if (pf == 0 || !SetPixelFormat(hdc, pf, &pfd)) {
        ReleaseDC(hwnd, hdc);
        return 0;
    }
    HGLRC hrc = wglCreateContext(hdc);
    if (!hrc || !wglMakeCurrent(hdc, hrc)) {
        if (hrc) wglDeleteContext(hrc);
        ReleaseDC(hwnd, hdc);
        return 0;
    }
    g_surface = ActiveWin32Surface{hwnd, hdc, hrc};
    return 1;
#endif
}

void render_surface_frame(int32_t width, int32_t height, float phase_rad) noexcept {
#if !defined(_WIN32)
    (void)width;
    (void)height;
    (void)phase_rad;
#else
    if (!g_surface.hrc || !g_surface.hdc) return;
    wglMakeCurrent(g_surface.hdc, g_surface.hrc);
    const int32_t w = width > 1 ? width : 1;
    const int32_t h = height > 1 ? height : 1;
    glViewport(0, 0, w, h);

    const float r = 0.08f + 0.03f * std::sin(phase_rad);
    const float g = 0.11f + 0.04f * std::cos(phase_rad * 0.7f);
    glClearColor(r, g, 0.18f, 1.0f);
    glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);

    const float c = std::cos(phase_rad);
    const float s = std::sin(phase_rad);
    const float aspect = static_cast<float>(h) / static_cast<float>(w);

    auto rot_x = [&](float x, float y) { return (x * c - y * s) * aspect; };
    auto rot_y = [&](float x, float y) { return x * s + y * c; };

    glBegin(GL_TRIANGLES);
    glColor3f(0.24f, 0.75f, 0.98f);
    glVertex2f(rot_x(0.0f, 0.55f), rot_y(0.0f, 0.55f));
    glColor3f(0.55f, 0.36f, 0.96f);
    glVertex2f(rot_x(-0.48f, -0.35f), rot_y(-0.48f, -0.35f));
    glColor3f(0.18f, 0.88f, 0.62f);
    glVertex2f(rot_x(0.48f, -0.35f), rot_y(0.48f, -0.35f));
    glEnd();

    SwapBuffers(g_surface.hdc);
#endif
}

void detach_window_surface() noexcept {
#if defined(_WIN32)
    if (g_surface.hrc) {
        wglMakeCurrent(nullptr, nullptr);
        wglDeleteContext(g_surface.hrc);
    }
    if (g_surface.hwnd && g_surface.hdc) {
        ReleaseDC(g_surface.hwnd, g_surface.hdc);
    }
    g_surface = ActiveWin32Surface{};
#endif
}

void begin_surface_frame(int32_t width, int32_t height) noexcept {
#if defined(_WIN32)
    if (!g_surface.hrc || !g_surface.hdc) return;
    wglMakeCurrent(g_surface.hdc, g_surface.hrc);
    const int32_t w = width > 1 ? width : 1;
    const int32_t h = height > 1 ? height : 1;
    glViewport(0, 0, w, h);
#else
    (void)width;
    (void)height;
#endif
}

void end_surface_frame() noexcept {
#if defined(_WIN32)
    if (g_surface.hdc) {
        SwapBuffers(g_surface.hdc);
    }
#endif
}

void release_surface_context() noexcept {
#if defined(_WIN32)
    wglMakeCurrent(nullptr, nullptr);
#endif
}

uint8_t make_surface_context_current() noexcept {
#if defined(_WIN32)
    return static_cast<uint8_t>(g_surface.hdc && g_surface.hrc
        && wglMakeCurrent(g_surface.hdc, g_surface.hrc));
#else
    return 0;
#endif
}

void host_gl_clear_color(float r, float g, float b, float a) noexcept {
#if defined(_WIN32)
    if (g_surface.hrc) {
        glClearColor(r, g, b, a);
    }
#else
    (void)r; (void)g; (void)b; (void)a;
#endif
}

void host_gl_clear(uint32_t mask) noexcept {
#if defined(_WIN32)
    if (g_surface.hrc) {
        glClear(mask);
    }
#else
    (void)mask;
#endif
}

void host_gl_viewport(int32_t x, int32_t y, int32_t w, int32_t h) noexcept {
#if defined(_WIN32)
    if (g_surface.hrc) {
        glViewport(x, y, w, h);
    }
#else
    (void)x; (void)y; (void)w; (void)h;
#endif
}

void host_gl_enable(uint32_t cap) noexcept {
#if defined(_WIN32)
    if (g_surface.hrc) {
        glEnable(cap);
    }
#else
    (void)cap;
#endif
}

void host_gl_disable(uint32_t cap) noexcept {
#if defined(_WIN32)
    if (g_surface.hrc) {
        glDisable(cap);
    }
#else
    (void)cap;
#endif
}

void host_gl_blend_func(uint32_t sfactor, uint32_t dfactor) noexcept {
#if defined(_WIN32)
    if (g_surface.hrc) {
        glBlendFunc(sfactor, dfactor);
    }
#else
    (void)sfactor; (void)dfactor;
#endif
}

} // namespace na::gles
