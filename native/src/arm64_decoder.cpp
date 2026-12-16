#include "na_arm64.hpp"
#include "na_elf_types.hpp"
#include "na_native.h"

#include <cstring>
#include <vector>

namespace na::arm64 {

namespace {

constexpr int64_t sign_extend(uint64_t val, unsigned bits) noexcept {
    const uint64_t mask = 1ULL << (bits - 1);
    return static_cast<int64_t>((val ^ mask) - mask);
}

bool eval_cond(Arm64Cond cond, const Arm64CpuState& c) noexcept {
    switch (cond) {
    case Arm64Cond::Eq: return c.flag_z;
    case Arm64Cond::Ne: return !c.flag_z;
    case Arm64Cond::Cs: return c.flag_c;
    case Arm64Cond::Cc: return !c.flag_c;
    case Arm64Cond::Mi: return c.flag_n;
    case Arm64Cond::Pl: return !c.flag_n;
    case Arm64Cond::Vs: return c.flag_v;
    case Arm64Cond::Vc: return !c.flag_v;
    case Arm64Cond::Hi: return c.flag_c && !c.flag_z;
    case Arm64Cond::Ls: return !c.flag_c || c.flag_z;
    case Arm64Cond::Ge: return c.flag_n == c.flag_v;
    case Arm64Cond::Lt: return c.flag_n != c.flag_v;
    case Arm64Cond::Gt: return !c.flag_z && (c.flag_n == c.flag_v);
    case Arm64Cond::Le: return c.flag_z || (c.flag_n != c.flag_v);
    case Arm64Cond::Al:
    case Arm64Cond::Nv:
    default: return true;
    }
}

} // namespace

DecodedInsn decode_insn(uint32_t w) noexcept {
    DecodedInsn d{};
    d.raw = w;
    d.is_64bit = ((w >> 31) & 1) != 0;
    d.rd = static_cast<uint8_t>(w & 0x1F);
    d.rn = static_cast<uint8_t>((w >> 5) & 0x1F);
    d.rt2 = static_cast<uint8_t>((w >> 10) & 0x1F);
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
    if ((w & 0xFF000010) == 0x54000000) {
        d.kind = Arm64InsnKind::BranchCond;
        d.cond = static_cast<Arm64Cond>(w & 0xF);
        d.imm = sign_extend((w >> 5) & 0x7FFFF, 19) * 4;
        return d;
    }
    if ((w & 0x7E000000) == 0x34000000) {
        d.kind = Arm64InsnKind::BranchCond;
        d.is_cbz_variant = true;
        d.is_cbnz = ((w >> 24) & 1) != 0;
        d.imm = sign_extend((w >> 5) & 0x7FFFF, 19) * 4;
        return d;
    }
    if ((w & 0x7E000000) == 0x36000000) {
        d.kind = Arm64InsnKind::BranchCond;
        return d;
    }

    if ((w & 0x1F000000) == 0x10000000) {
        d.kind = Arm64InsnKind::Adrp;
        const bool is_adrp = ((w >> 31) & 1) != 0;
        const int64_t immlo = (w >> 29) & 0x3;
        const int64_t immhi = sign_extend((w >> 5) & 0x7FFFF, 19);
        const int64_t full = (immhi << 2) | immlo;
        d.imm = is_adrp ? (full << 12) : full;
        d.is_64bit = is_adrp;
        return d;
    }

    if ((w & 0x1F800000) == 0x12800000) {
        const uint32_t opc = (w >> 29) & 0x3;
        d.shift = static_cast<uint8_t>(((w >> 21) & 0x3) * 16);
        d.imm = static_cast<int64_t>((w >> 5) & 0xFFFF);
        if (opc == 0) d.kind = Arm64InsnKind::Movn;
        else if (opc == 2) d.kind = Arm64InsnKind::Movz;
        else if (opc == 3) d.kind = Arm64InsnKind::Movk;
        return d;
    }

    if ((w & 0x1F800000) == 0x11000000) {
        const bool is_sub = ((w >> 30) & 1) != 0;
        d.set_flags = ((w >> 29) & 1) != 0;
        const uint32_t sh = (w >> 22) & 1;
        d.imm = static_cast<int64_t>(((w >> 10) & 0xFFF) << (sh ? 12 : 0));
        d.kind = is_sub ? Arm64InsnKind::SubImm : Arm64InsnKind::AddImm;
        return d;
    }

    if ((w & 0x1F200000) == 0x0B000000) {
        const bool is_sub = ((w >> 30) & 1) != 0;
        d.set_flags = ((w >> 29) & 1) != 0;
        d.kind = is_sub ? Arm64InsnKind::SubReg : Arm64InsnKind::AddReg;
        return d;
    }

    // Load/Store pair (STP / LDP): bits [29:25]
    if ((w & 0x3A000000) == 0x28000000) {
        d.kind = Arm64InsnKind::LoadStorePair;
        d.is_load = ((w >> 22) & 1) != 0;
        const uint32_t opc = (w >> 30) & 0x3;
        d.is_64bit = (opc == 2);
        const uint32_t mode_bits = (w >> 23) & 0x3;
        if (mode_bits == 1) d.pair_mode = PairAddrMode::PostIndex;
        else if (mode_bits == 3) d.pair_mode = PairAddrMode::PreIndex;
        else d.pair_mode = PairAddrMode::SignedOffset;
        const int64_t scale = d.is_64bit ? 8 : 4;
        d.imm = sign_extend((w >> 15) & 0x7F, 7) * scale;
        return d;
    }

    // Load/Store unsigned offset: 1x11 1001 0L imm12 Rn Rt
    if ((w & 0x3B000000) == 0x39000000) {
        d.kind = Arm64InsnKind::LoadStoreImm;
        const uint32_t size = (w >> 30) & 0x3;
        d.is_load = ((w >> 22) & 1) != 0;
        d.is_64bit = (size == 3);
        d.imm = static_cast<int64_t>(((w >> 10) & 0xFFF) << size);
        return d;
    }
    if ((w & 0x3B200000) == 0x38000000) {
        d.kind = Arm64InsnKind::LoadStoreImm;
        return d;
    }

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

    std::vector<uint8_t> stack(65536, 0);
    const uint64_t stack_base = reinterpret_cast<uint64_t>(stack.data());
    if (cpu.sp == 0) {
        cpu.sp = stack_base + stack.size() - 16;
    }

    auto valid_mem = [&](uint64_t addr, size_t sz) -> bool {
        return addr >= stack_base && addr + sz <= stack_base + stack.size();
    };

    size_t steps = 0;
    while (cpu.pc / 4 < count && steps < max_steps) {
        ++steps;
        const size_t idx = static_cast<size_t>(cpu.pc / 4);
        const DecodedInsn d = decode_insn(words[idx]);
        uint64_t next_pc = cpu.pc + 4;

        auto read_reg = [&](uint8_t r) -> uint64_t { return r == 31 ? 0 : cpu.x[r]; };
        auto write_reg = [&](uint8_t r, uint64_t val) {
            if (r < 31) cpu.x[r] = d.is_64bit ? val : static_cast<uint32_t>(val);
        };
        auto update_sub_flags = [&](uint64_t a, uint64_t b, uint64_t res) {
            cpu.flag_z = (d.is_64bit ? res : static_cast<uint32_t>(res)) == 0;
            cpu.flag_n = d.is_64bit ? ((res >> 63) != 0) : (((res >> 31) & 1) != 0);
            cpu.flag_c = a >= b;
            cpu.flag_v = false;
        };

        switch (d.kind) {
        case Arm64InsnKind::Nop:
            break;
        case Arm64InsnKind::Ret: {
            const uint64_t lr = cpu.x[d.rn];
            if (lr == 0 || lr / 4 >= count) return cpu.x[0];
            next_pc = lr;
            break;
        }
        case Arm64InsnKind::Adrp: {
            const uint64_t base = d.is_64bit ? (cpu.pc & ~0xFFFULL) : cpu.pc;
            write_reg(d.rd, static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm));
            break;
        }
        case Arm64InsnKind::Movz:
            write_reg(d.rd, static_cast<uint64_t>(d.imm) << d.shift);
            break;
        case Arm64InsnKind::Movn:
            write_reg(d.rd, ~(static_cast<uint64_t>(d.imm) << d.shift));
            break;
        case Arm64InsnKind::Movk: {
            const uint64_t mask = ~(0xFFFFULL << d.shift);
            write_reg(d.rd, (read_reg(d.rd) & mask) | (static_cast<uint64_t>(d.imm) << d.shift));
            break;
        }
        case Arm64InsnKind::AddImm: {
            const uint64_t base = d.rn == 31 ? cpu.sp : read_reg(d.rn);
            const uint64_t res = base + static_cast<uint64_t>(d.imm);
            if (d.set_flags) {
                cpu.flag_z = res == 0;
                cpu.flag_n = (res >> 63) != 0;
            }
            if (!(d.set_flags && d.rd == 31)) {
                if (d.rd == 31 && !d.set_flags) cpu.sp = res;
                else write_reg(d.rd, res);
            }
            break;
        }
        case Arm64InsnKind::SubImm: {
            const uint64_t base = d.rn == 31 ? cpu.sp : read_reg(d.rn);
            const uint64_t res = base - static_cast<uint64_t>(d.imm);
            if (d.set_flags) update_sub_flags(base, static_cast<uint64_t>(d.imm), res);
            if (!(d.set_flags && d.rd == 31)) {
                if (d.rd == 31 && !d.set_flags) cpu.sp = res;
                else write_reg(d.rd, res);
            }
            break;
        }
        case Arm64InsnKind::AddReg:
            write_reg(d.rd, read_reg(d.rn) + read_reg(d.rm));
            break;
        case Arm64InsnKind::SubReg: {
            const uint64_t a = read_reg(d.rn);
            const uint64_t b = read_reg(d.rm);
            const uint64_t res = a - b;
            if (d.set_flags) update_sub_flags(a, b, res);
            if (!(d.set_flags && d.rd == 31)) write_reg(d.rd, res);
            break;
        }
        case Arm64InsnKind::LoadStorePair: {
            uint64_t base = d.rn == 31 ? cpu.sp : read_reg(d.rn);
            const uint64_t addr = (d.pair_mode == PairAddrMode::PostIndex)
                                      ? base
                                      : static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
            const size_t elem_sz = d.is_64bit ? 8 : 4;
            if (valid_mem(addr, elem_sz * 2)) {
                if (d.is_load) {
                    uint64_t v1 = 0, v2 = 0;
                    std::memcpy(&v1, reinterpret_cast<const void*>(addr), elem_sz);
                    std::memcpy(&v2, reinterpret_cast<const void*>(addr + elem_sz), elem_sz);
                    write_reg(d.rd, v1);
                    write_reg(d.rt2, v2);
                } else {
                    const uint64_t v1 = read_reg(d.rd);
                    const uint64_t v2 = read_reg(d.rt2);
                    std::memcpy(reinterpret_cast<void*>(addr), &v1, elem_sz);
                    std::memcpy(reinterpret_cast<void*>(addr + elem_sz), &v2, elem_sz);
                }
            }
            if (d.pair_mode != PairAddrMode::SignedOffset) {
                const uint64_t wb = static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
                if (d.rn == 31) cpu.sp = wb;
                else write_reg(d.rn, wb);
            }
            break;
        }
        case Arm64InsnKind::LoadStoreImm: {
            const uint64_t base = d.rn == 31 ? cpu.sp : read_reg(d.rn);
            const uint64_t addr = static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
            const size_t sz = d.is_64bit ? 8 : 4;
            if (valid_mem(addr, sz)) {
                if (d.is_load) {
                    uint64_t v = 0;
                    std::memcpy(&v, reinterpret_cast<const void*>(addr), sz);
                    write_reg(d.rd, v);
                } else {
                    const uint64_t v = read_reg(d.rd);
                    std::memcpy(reinterpret_cast<void*>(addr), &v, sz);
                }
            }
            break;
        }
        case Arm64InsnKind::Branch: {
            const int64_t target = static_cast<int64_t>(cpu.pc) + d.imm;
            if (target < 0) return cpu.x[0];
            next_pc = static_cast<uint64_t>(target);
            break;
        }
        case Arm64InsnKind::BranchLink: {
            const int64_t target = static_cast<int64_t>(cpu.pc) + d.imm;
            if (target >= 0 && static_cast<size_t>(target / 4) < count) {
                cpu.x[30] = next_pc;
                next_pc = static_cast<uint64_t>(target);
            }
            break;
        }
        case Arm64InsnKind::BranchCond: {
            const bool taken = d.is_cbz_variant
                                   ? ((read_reg(d.rd) == 0) ^ d.is_cbnz)
                                   : eval_cond(d.cond, cpu);
            if (taken) {
                const int64_t target = static_cast<int64_t>(cpu.pc) + d.imm;
                if (target >= 0) next_pc = static_cast<uint64_t>(target);
            }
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
