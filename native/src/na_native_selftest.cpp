#include "na_native.h"

#include <cassert>
#include <iostream>

int main() {
    const NaNativeInfo info = na_native_get_info();
    assert(info.abi_version == 1);
    assert(info.host_os != nullptr);
    assert(info.host_arch != nullptr);

    std::cout << "[na_native_selftest] ABI v" << info.abi_version
              << " | OS=" << info.host_os
              << " | ARCH=" << info.host_arch << '\n';
    return 0;
}
