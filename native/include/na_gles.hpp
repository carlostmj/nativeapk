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

} // namespace na::gles
