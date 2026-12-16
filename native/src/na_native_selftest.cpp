#include "na_native.h"

#include <cassert>
#include <iostream>

namespace {

const char* os_name(NaHostOs os) noexcept {
    switch (os) {
    case NA_HOST_OS_WINDOWS:
        return "windows";
    case NA_HOST_OS_LINUX:
        return "linux";
    case NA_HOST_OS_UNKNOWN:
    default:
        return "unknown";
    }
}

const char* arch_name(NaHostArch arch) noexcept {
    switch (arch) {
    case NA_HOST_ARCH_X86_64:
        return "x86_64";
    case NA_HOST_ARCH_AARCH64:
        return "aarch64";
    case NA_HOST_ARCH_UNKNOWN:
    default:
        return "unknown";
    }
}

} // namespace

int main() {
    const NaNativeInfo info = na_native_get_info();
    assert(info.abi_version == 2);
    assert(info.host_os != NA_HOST_OS_UNKNOWN);
    assert(info.host_arch != NA_HOST_ARCH_UNKNOWN);

    std::cout << "[na_native_selftest] ABI v" << info.abi_version
              << " | OS=" << os_name(info.host_os)
              << " | ARCH=" << arch_name(info.host_arch) << '\n';
    return 0;
}
