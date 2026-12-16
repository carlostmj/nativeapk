#include "na_gles.hpp"
#include "na_native.h"

namespace na::platform {
NaHostOs detect_host_os() noexcept;
NaHostArch detect_host_arch() noexcept;
} // namespace na::platform

namespace {
constexpr uint32_t kAbiVersion = 2;
}

extern "C" NaNativeInfo na_native_get_info(void) {
    return NaNativeInfo{
        .abi_version = kAbiVersion,
        .host_os = na::platform::detect_host_os(),
        .host_arch = na::platform::detect_host_arch(),
        .elf_loader_state = NA_SUBSYSTEM_EXPERIMENTAL,
        .graphics_bridge_state = NA_SUBSYSTEM_EXPERIMENTAL,
        .arm64_translator_state = NA_SUBSYSTEM_UNIMPLEMENTED,
    };
}

extern "C" NaGpuProbeReport na_native_probe_gpu(void) {
    const auto r = na::gles::probe_gpu_context();
    return NaGpuProbeReport{
        .backend = static_cast<NaGraphicsBackend>(r.backend),
        .context_created = r.context_created,
        .vendor = r.vendor,
        .renderer = r.renderer,
        .version = r.version,
    };
}
