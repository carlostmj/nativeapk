#include "na_native.h"

namespace {

constexpr uint32_t kAbiVersion = 1;

const char* detect_os() noexcept {
#if defined(_WIN32)
    return "windows";
#elif defined(__linux__)
    return "linux";
#else
    return "unknown";
#endif
}

const char* detect_arch() noexcept {
#if defined(__x86_64__) || defined(_M_X64)
    return "x86_64";
#elif defined(__aarch64__) || defined(_M_ARM64)
    return "aarch64";
#else
    return "unknown";
#endif
}

} // namespace

extern "C" NaNativeInfo na_native_get_info(void) {
    return NaNativeInfo{
        .abi_version = kAbiVersion,
        .host_os = detect_os(),
        .host_arch = detect_arch(),
        .elf_loader_ready = 0,
        .graphics_bridge_ready = 0,
        .arm64_translator_ready = 0,
    };
}
