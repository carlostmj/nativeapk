#include "na_arm64.hpp"
#include "na_elf_types.hpp"
#include "na_native.h"

#include <algorithm>
#include <cstring>

namespace na::arm64 {

namespace {

constexpr int64_t sign_extend(uint64_t val, unsigned bits) noexcept {
    const uint64_t mask = 1ULL << (bits - 1);
    return static_cast<int64_t>((val ^ mask) - mask);
}

} // namespace

DecodedInsn decode_insn(uint32_t w) noexcept {
    DecodedInsn d{};
    d.raw = w;
    d.is_64bit = ((w >> 31) & 1) != 0;
    d.rd = static_cast<uint8_t>(w & 0x1F);
    d.rn = static_cast<uint8_t>((w >> 5) & 0x1F);
    d.rm = static_cast<uint8_t>((w >> 16) & 0x1F);

    if (w == 0xD503201F) {
        d.kind = Arm64InsnKind::Nop;
        return d;
    }
    if ((w & 0xFFFFFC1F) == 0xD65F0000) {
        d.kind = Arm64InsnKind::Ret;
        return d;
    }
    if ((w & 0xFFE0001F) == 0xD4000001) {
        d.kind = Arm64InsnKind::Svc;
        d.imm = static_cast<int64_t>((w >> 5) & 0xFFFF);
        return d;
    }

    // B / BL: 000101 imm26 / 100101 imm26
    if ((w & 0xFC000000) == 0x14000000) {
        d.kind = Arm64InsnKind::Branch;
        d.imm = sign_extend(w & 0x03FFFFFF, 26) * 4;
        return d;
    }
    if ((w & 0xFC000000) == 0x94000000) {
        d.kind = Arm64InsnKind::BranchLink;
        d.imm = sign_extend(w & 0x03FFFFFF, 26) * 4;
        return d;
    }
    // B.cond: 01010100 imm19 0 cond
    if ((w & 0xFF000010) == 0x54000000) {
        d.kind = Arm64InsnKind::BranchCond;
        d.imm = sign_extend((w >> 5) & 0x7FFFF, 19) * 4;
        return d;
    }
    // CBZ/CBNZ/TBZ/TBNZ
    if ((w & 0x7E000000) == 0x34000000 || (w & 0x7E000000) == 0x36000000) {
        d.kind = Arm64InsnKind::BranchCond;
        return d;
    }

    // ADRP / ADR
    if ((w & 0x1F000000) == 0x10000000) {
        d.kind = Arm64InsnKind::Adrp;
        return d;
    }

    // MOVN (opc=00), MOVZ (opc=10), MOVK (opc=11): sf opc 100101 hw imm16 Rd
    if ((w & 0x1F800000) == 0x12800000) {
        const uint32_t opc = (w >> 29) & 0x3;
        d.shift = static_cast<uint8_t>(((w >> 21) & 0x3) * 16);
        d.imm = static_cast<int64_t>((w >> 5) & 0xFFFF);
        if (opc == 0) d.kind = Arm64InsnKind::Movn;
        else if (opc == 2) d.kind = Arm64InsnKind::Movz;
        else if (opc == 3) d.kind = Arm64InsnKind::Movk;
        return d;
    }

    // ADD / SUB immediate: sf op S 100010 sh imm12 Rn Rd
    if ((w & 0x1F800000) == 0x11000000) {
        const bool is_sub = ((w >> 30) & 1) != 0;
        const uint32_t sh = (w >> 22) & 1;
        d.imm = static_cast<int64_t>(((w >> 10) & 0xFFF) << (sh ? 12 : 0));
        d.kind = is_sub ? Arm64InsnKind::SubImm : Arm64InsnKind::AddImm;
        return d;
    }

    // ADD / SUB shifted register: sf op S 01011 shift 0 Rm imm6 Rn Rd
    if ((w & 0x1F200000) == 0x0B000000) {
        const bool is_sub = ((w >> 30) & 1) != 0;
        d.kind = is_sub ? Arm64InsnKind::SubReg : Arm64InsnKind::AddReg;
        return d;
    }

    // Load/Store pair (STP / LDP)
    if ((w & 0x3A000000) == 0x28000000) {
        d.kind = Arm64InsnKind::LoadStorePair;
        return d;
    }

    // Load/Store unsigned/unscaled immediate
    if ((w & 0x3B000000) == 0x39000000 || (w & 0x3B200000) == 0x38000000) {
        d.kind = Arm64InsnKind::LoadStoreImm;
        return d;
    }

    // SIMD / FP data processing
    if ((w & 0x0E000000) == 0x0E000000) {
        d.kind = Arm64InsnKind::SimdOrFp;
        return d;
    }

    d.kind = Arm64InsnKind::Unknown;
    return d;
}

Arm64CodeStats analyze_code_bytes(const uint8_t* bytes, size_t len) noexcept {
    Arm64CodeStats stats{};
    if (!bytes || len < 4) return stats;

    const size_t count = len / 4;
    for (size_t i = 0; i < count; ++i) {
        uint32_t word = 0;
        std::memcpy(&word, bytes + i * 4, 4);
        const DecodedInsn d = decode_insn(word);
        ++stats.total_insns;
        if (d.kind != Arm64InsnKind::Unknown) {
            ++stats.known_insns;
        }
        switch (d.kind) {
        case Arm64InsnKind::Branch:
        case Arm64InsnKind::BranchCond:
            ++stats.branch_insns;
            break;
        case Arm64InsnKind::BranchLink:
            ++stats.call_bl_insns;
            break;
        case Arm64InsnKind::Ret:
            ++stats.ret_insns;
            break;
        case Arm64InsnKind::Adrp:
            ++stats.adrp_insns;
            break;
        case Arm64InsnKind::LoadStoreImm:
        case Arm64InsnKind::LoadStorePair:
            ++stats.load_store_insns;
            break;
        case Arm64InsnKind::Svc:
            ++stats.svc_insns;
            break;
        default:
            break;
        }
    }
    return stats;
}

uint64_t execute_snippet(const uint32_t* words, size_t count, Arm64CpuState& cpu,
                         size_t max_steps) noexcept {
    if (!words || count == 0) return 0;
    size_t steps = 0;
    while (cpu.pc / 4 < count && steps < max_steps) {
        ++steps;
        const size_t idx = static_cast<size_t>(cpu.pc / 4);
        const DecodedInsn d = decode_insn(words[idx]);
        uint64_t next_pc = cpu.pc + 4;

        auto read_reg = [&](uint8_t r) -> uint64_t {
            if (r == 31) return 0;
            return cpu.x[r];
        };
        auto write_reg = [&](uint8_t r, uint64_t val) {
            if (r < 31) {
                cpu.x[r] = d.is_64bit ? val : static_cast<uint32_t>(val);
            }
        };

        switch (d.kind) {
        case Arm64InsnKind::Nop:
            break;
        case Arm64InsnKind::Ret:
            return cpu.x[0];
        case Arm64InsnKind::Movz:
            write_reg(d.rd, static_cast<uint64_t>(d.imm) << d.shift);
            break;
        case Arm64InsnKind::Movn:
            write_reg(d.rd, ~(static_cast<uint64_t>(d.imm) << d.shift));
            break;
        case Arm64InsnKind::Movk: {
            const uint64_t mask = ~(0xFFFFULL << d.shift);
            const uint64_t cur = read_reg(d.rd) & mask;
            write_reg(d.rd, cur | (static_cast<uint64_t>(d.imm) << d.shift));
            break;
        }
        case Arm64InsnKind::AddImm: {
            const uint64_t base = d.rn == 31 ? cpu.sp : read_reg(d.rn);
            write_reg(d.rd, base + static_cast<uint64_t>(d.imm));
            break;
        }
        case Arm64InsnKind::SubImm: {
            const uint64_t base = d.rn == 31 ? cpu.sp : read_reg(d.rn);
            write_reg(d.rd, base - static_cast<uint64_t>(d.imm));
            break;
        }
        case Arm64InsnKind::AddReg:
            write_reg(d.rd, read_reg(d.rn) + read_reg(d.rm));
            break;
        case Arm64InsnKind::SubReg:
            write_reg(d.rd, read_reg(d.rn) - read_reg(d.rm));
            break;
        case Arm64InsnKind::Branch: {
            const int64_t target = static_cast<int64_t>(cpu.pc) + d.imm;
            if (target < 0) return cpu.x[0];
            next_pc = static_cast<uint64_t>(target);
            break;
        }
        default:
            break;
        }

        cpu.pc = next_pc;
    }
    return cpu.x[0];
}

} // namespace na::arm64

extern "C" NaArm64AnalysisReport na_native_inspect_arm64_elf(const uint8_t* data, size_t len) {
    using namespace na::elf;
    NaArm64AnalysisReport out{};
    if (!data || len < sizeof(Elf64Ehdr)) {
        out.status = NA_ELF_INVALID_BOUNDS;
        return out;
    }
    const auto* eh = reinterpret_cast<const Elf64Ehdr*>(data);
    if (eh->e_ident[0] != 0x7F || eh->e_ident[1] != 'E' || eh->e_ident[2] != 'L' ||
        eh->e_ident[3] != 'F') {
        out.status = NA_ELF_INVALID_MAGIC;
        return out;
    }
    if (static_cast<ElfMachine>(eh->e_machine) != ElfMachine::Aarch64) {
        out.status = NA_ELF_UNSUPPORTED_ARCH;
        return out;
    }
    if (eh->e_phoff + static_cast<uint64_t>(eh->e_phnum) * eh->e_phentsize > len) {
        out.status = NA_ELF_INVALID_BOUNDS;
        return out;
    }

    for (uint16_t i = 0; i < eh->e_phnum; ++i) {
        const auto* ph = reinterpret_cast<const Elf64Phdr*>(
            data + eh->e_phoff + static_cast<size_t>(i) * eh->e_phentsize);
        if (static_cast<SegmentType>(ph->p_type) == SegmentType::Load && (ph->p_flags & kPfX) != 0) {
            if (ph->p_offset + ph->p_filesz > len) {
                out.status = NA_ELF_INVALID_BOUNDS;
                return out;
            }
            const auto st =
                na::arm64::analyze_code_bytes(data + ph->p_offset, static_cast<size_t>(ph->p_filesz));
            out.total_insns += st.total_insns;
            out.known_insns += st.known_insns;
            out.branch_insns += st.branch_insns;
            out.call_bl_insns += st.call_bl_insns;
            out.ret_insns += st.ret_insns;
            out.adrp_insns += st.adrp_insns;
            out.load_store_insns += st.load_store_insns;
            out.svc_insns += st.svc_insns;
        }
    }
    out.status = NA_ELF_OK;
    return out;
}
