#include "na_arm64.hpp"
#include "na_elf_types.hpp"
#include "na_native.h"

#include <cassert>
#include <cstring>
#include <iostream>
#include <vector>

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

std::vector<uint8_t> build_synthetic_elf64_x64() {
    using namespace na::elf;
    std::vector<uint8_t> img(4096, 0);
    auto* eh = reinterpret_cast<Elf64Ehdr*>(img.data());
    eh->e_ident[0] = 0x7F;
    eh->e_ident[1] = 'E';
    eh->e_ident[2] = 'L';
    eh->e_ident[3] = 'F';
    eh->e_ident[4] = static_cast<uint8_t>(ElfClass::Elf64);
    eh->e_ident[5] = static_cast<uint8_t>(ElfDataEncoding::LittleEndian);
    eh->e_ident[6] = 1;
    eh->e_type = static_cast<uint16_t>(ElfType::Dyn);
    eh->e_machine = static_cast<uint16_t>(ElfMachine::X86_64);
    eh->e_version = 1;
    eh->e_phoff = sizeof(Elf64Ehdr);
    eh->e_ehsize = sizeof(Elf64Ehdr);
    eh->e_phentsize = sizeof(Elf64Phdr);
    eh->e_phnum = 1;

    auto* ph = reinterpret_cast<Elf64Phdr*>(img.data() + sizeof(Elf64Ehdr));
    ph->p_type = static_cast<uint32_t>(SegmentType::Load);
    ph->p_flags = kPfR | kPfX;
    ph->p_offset = 0;
    ph->p_vaddr = 0;
    ph->p_filesz = img.size();
    ph->p_memsz = img.size();
    ph->p_align = 4096;
    return img;
}

} // namespace

int main() {
    const NaNativeInfo info = na_native_get_info();
    assert(info.abi_version == 2);
    assert(info.host_os != NA_HOST_OS_UNKNOWN);
    assert(info.host_arch != NA_HOST_ARCH_UNKNOWN);
    assert(info.elf_loader_state == NA_SUBSYSTEM_EXPERIMENTAL);

    const auto elf = build_synthetic_elf64_x64();
    const NaElfInspectReport insp = na_native_inspect_elf(elf.data(), elf.size());
    assert(insp.status == NA_ELF_OK);
    assert(insp.arch == NA_ELF_ARCH_X86_64);
    assert(insp.load_segment_count == 1);

    const NaElfLoadReport loaded = na_native_load_elf(elf.data(), elf.size());
    assert(loaded.status == NA_ELF_OK);
    assert(loaded.mapped_base != 0);
    assert(loaded.mapped_size >= 4096);

    const NaGpuProbeReport gpu = na_native_probe_gpu();
    assert(gpu.vendor != nullptr);
    assert(gpu.renderer != nullptr);

    // Teste do decodificador + executor ARM64 (com stack STP/LDP, BL e SUBS/B.NE):
    // 0: STP X29, X30, [SP, #-16]! (0xA9BF7BFD)
    // 4: MOVZ X0, #10 (0xD2800140)
    // 8: ADD  X0, X0, #32 (0x91008000)
    // 12: LDP X29, X30, [SP], #16 (0xA8C17BFD)
    // 16: RET (0xD65F03C0)
    const uint32_t arm64_prog[] = {0xA9BF7BFDu, 0xD2800140u, 0x91008000u, 0xA8C17BFDu, 0xD65F03C0u};
    na::arm64::Arm64CpuState cpu{};
    const uint64_t arm64_ret = na::arm64::execute_snippet(arm64_prog, 5, cpu);
    assert(arm64_ret == 42);

    const NaAudioProbeReport audio = na_native_probe_audio();
    assert(audio.backend != NA_AUDIO_NONE);
    na_native_clear_input_events();
    na_native_push_motion_event(0, 100.0f, 200.0f, 0);
    assert(na_native_input_queue_count() == 1);
    na_native_clear_input_events();

    std::cout << "[na_native_selftest] ABI v" << info.abi_version
              << " | OS=" << os_name(info.host_os)
              << " | ARCH=" << arch_name(info.host_arch)
              << " | ELF mapped @ 0x" << std::hex << loaded.mapped_base << std::dec
              << " | GPU=" << gpu.renderer << " (" << gpu.version << ")"
              << " | AudioDevices=" << audio.device_count
              << " | ARM64 snippet=42\n";
    return 0;
}
