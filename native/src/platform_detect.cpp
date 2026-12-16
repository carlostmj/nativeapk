#include "na_native.h"

namespace na::platform {

enum class BuildTarget {
    Windows,
    Linux,
    Unknown,
};

constexpr BuildTarget current_target() noexcept {
#if defined(_WIN32)
    return BuildTarget::Windows;
#elif defined(__linux__)
    return BuildTarget::Linux;
#else
    return BuildTarget::Unknown;
#endif
}

NaHostOs detect_host_os() noexcept {
    switch (current_target()) {
    case BuildTarget::Windows:
        return NA_HOST_OS_WINDOWS;
    case BuildTarget::Linux:
        return NA_HOST_OS_LINUX;
    case BuildTarget::Unknown:
    default:
        return NA_HOST_OS_UNKNOWN;
    }
}

NaHostArch detect_host_arch() noexcept {
#if defined(__x86_64__) || defined(_M_X64)
    return NA_HOST_ARCH_X86_64;
#elif defined(__aarch64__) || defined(_M_ARM64)
    return NA_HOST_ARCH_AARCH64;
#else
    return NA_HOST_ARCH_UNKNOWN;
#endif
}

} // namespace na::platform
