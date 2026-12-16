#pragma once

#include <cstdint>

namespace na::gles {

enum class GraphicsBackend : uint32_t {
    None = 0,
    Win32Wgl = 1,
    LinuxGlxEgl = 2,
};

struct GpuProbeResult {
    GraphicsBackend backend;
    uint8_t context_created;
    const char* vendor;
    const char* renderer;
    const char* version;
};

/** Testa criação de contexto OpenGL hardware no host e lê vendor/renderer/version. */
GpuProbeResult probe_gpu_context() noexcept;

/** Resolve símbolos `gl*` e `egl*` compatíveis com ABI System V AMD64 para binários NDK. */
void* resolve_gles_symbol(const char* name) noexcept;

/** Cria e anexa um contexto WGL/OpenGL a um handle de janela nativo (`HWND`). */
uint8_t attach_window_surface(void* native_hwnd) noexcept;

/** Renderiza um frame de hardware OpenGL na superfície anexada e faz SwapBuffers. */
void render_surface_frame(int32_t width, int32_t height, float phase_rad) noexcept;

/** Libera o contexto OpenGL anexado. */
void detach_window_surface() noexcept;

/** Prepara o contexto OpenGL anexado para comandos de um frame de app/jogo. */
void begin_surface_frame(int32_t width, int32_t height) noexcept;

/** Apresenta o frame renderizado no contexto OpenGL anexado (`SwapBuffers`). */
void end_surface_frame() noexcept;

/** Solta o contexto WGL da thread atual antes da entrega ao render worker. */
void release_surface_context() noexcept;

/** Torna o contexto WGL anexado atual na thread que executa o render worker. */
uint8_t make_surface_context_current() noexcept;

void host_gl_clear_color(float r, float g, float b, float a) noexcept;
void host_gl_clear(uint32_t mask) noexcept;
void host_gl_viewport(int32_t x, int32_t y, int32_t w, int32_t h) noexcept;
void host_gl_enable(uint32_t cap) noexcept;
void host_gl_disable(uint32_t cap) noexcept;
void host_gl_blend_func(uint32_t sfactor, uint32_t dfactor) noexcept;

} // namespace na::gles
