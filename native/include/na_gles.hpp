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

} // namespace na::gles
