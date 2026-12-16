#include "na_arm64.hpp"
#include "na_elf_types.hpp"
#include "na_native.h"

#include <algorithm>
#include <cstring>
#include <string_view>
#include <vector>

namespace na::arm64 {

namespace {

constexpr int64_t sign_extend(uint64_t val, unsigned bits) noexcept {
    const uint64_t mask = 1ULL << (bits - 1);
    return static_cast<int64_t>((val ^ mask) - mask);
}

uint64_t mask_width(bool is_64bit) noexcept {
    return is_64bit ? ~0ULL : 0xFFFF'FFFFULL;
}

uint64_t ror_bits(uint64_t val, unsigned shift, unsigned width) noexcept {
    const uint64_t wmask = (width == 64) ? ~0ULL : ((1ULL << width) - 1);
    val &= wmask;
    shift %= width;
    if (shift == 0) return val;
    return ((val >> shift) | (val << (width - shift))) & wmask;
}

uint64_t decode_bitmask_imm(bool is_64bit, uint32_t n, uint32_t immr, uint32_t imms) noexcept {
    const unsigned width = is_64bit ? 64 : 32;
    const uint32_t comb = (n << 6) | (~imms & 0x3F);
    unsigned len = 0;
    for (int i = 6; i >= 0; --i) {
        if ((comb & (1u << i)) != 0) {
            len = static_cast<unsigned>(i);
            break;
        }
    }
    if (len < 1) return 0;
    const unsigned esize = 1u << len;
    const uint32_t levels = esize - 1;
    const uint32_t s = imms & levels;
    const uint32_t r = immr & levels;
    const uint64_t welem = (s + 1 >= 64) ? ~0ULL : ((1ULL << (s + 1)) - 1);
    const uint64_t rot = ror_bits(welem, r, esize);
    uint64_t out = 0;
    for (unsigned pos = 0; pos < width; pos += esize) {
        out |= (rot << pos);
    }
    return out & mask_width(is_64bit);
}

uint64_t apply_shift(uint64_t val, ShiftKind kind, uint8_t amount, bool is_64bit) noexcept {
    const unsigned width = is_64bit ? 64 : 32;
    val &= mask_width(is_64bit);
    const unsigned sh = amount % width;
    if (sh == 0) return val;
    switch (kind) {
    case ShiftKind::Lsl:
        return (val << sh) & mask_width(is_64bit);
    case ShiftKind::Lsr:
        return val >> sh;
    case ShiftKind::Asr:
        return is_64bit
                   ? static_cast<uint64_t>(static_cast<int64_t>(val) >> sh)
                   : static_cast<uint64_t>(static_cast<uint32_t>(static_cast<int32_t>(val) >> sh));
    case ShiftKind::Ror:
        return ror_bits(val, sh, width);
    }
    return val;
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

uint64_t exec_range(const uint8_t* mem_base, size_t mem_size, uint64_t base_va,
                    Arm64CpuState& cpu, size_t max_steps) noexcept {
    if (!mem_base || mem_size < 4) return 0;

    std::vector<uint8_t> stack(65536, 0);
    const uint64_t stack_base = reinterpret_cast<uint64_t>(stack.data());
    if (cpu.sp == 0) {
        cpu.sp = stack_base + stack.size() - 64;
    }
    const uint64_t sentinel_lr = base_va + mem_size;
    if (cpu.x[30] == 0) {
        cpu.x[30] = sentinel_lr;
    }

    auto read_mem = [&](uint64_t addr, size_t sz, uint64_t& out) -> bool {
        if (addr >= stack_base && addr + sz <= stack_base + stack.size()) {
            out = 0;
            std::memcpy(&out, reinterpret_cast<const void*>(addr), sz);
            return true;
        }
        if (addr >= base_va && addr + sz <= base_va + mem_size) {
            out = 0;
            std::memcpy(&out, mem_base + (addr - base_va), sz);
            return true;
        }
        return false;
    };

    auto write_mem = [&](uint64_t addr, size_t sz, uint64_t val) -> bool {
        if (addr >= stack_base && addr + sz <= stack_base + stack.size()) {
            std::memcpy(reinterpret_cast<void*>(addr), &val, sz);
            return true;
        }
        return false;
    };

    size_t steps = 0;
    while (cpu.pc >= base_va && cpu.pc + 4 <= base_va + mem_size && steps < max_steps) {
        ++steps;
        uint32_t word = 0;
        std::memcpy(&word, mem_base + (cpu.pc - base_va), 4);
        const DecodedInsn d = decode_insn(word);
        uint64_t next_pc = cpu.pc + 4;

        auto read_reg = [&](uint8_t r) -> uint64_t {
            if (r >= 31) return 0;
            return cpu.x[r] & mask_width(d.is_64bit);
        };
        auto read_reg64 = [&](uint8_t r) -> uint64_t { return r >= 31 ? 0 : cpu.x[r]; };
        auto write_reg = [&](uint8_t r, uint64_t val) {
            if (r < 31) cpu.x[r] = val & mask_width(d.is_64bit);
        };
        auto update_zn = [&](uint64_t res) {
            const uint64_t masked = res & mask_width(d.is_64bit);
            cpu.flag_z = masked == 0;
            cpu.flag_n = d.is_64bit ? ((masked >> 63) != 0) : (((masked >> 31) & 1) != 0);
        };
        auto update_sub_flags = [&](uint64_t a, uint64_t b, uint64_t res) {
            update_zn(res);
            cpu.flag_c = (a & mask_width(d.is_64bit)) >= (b & mask_width(d.is_64bit));
            cpu.flag_v = false;
        };

        switch (d.kind) {
        case Arm64InsnKind::Nop:
            break;
        case Arm64InsnKind::Ret: {
            const uint64_t lr = read_reg64(d.rn);
            if (lr == sentinel_lr || lr < base_va || lr + 4 > base_va + mem_size) {
                cpu.steps_executed = static_cast<uint32_t>(steps);
                return cpu.x[0];
            }
            next_pc = lr;
            break;
        }
        case Arm64InsnKind::BranchReg: {
            const uint64_t target = read_reg64(d.rn);
            if (d.is_link) {
                cpu.x[30] = next_pc;
            }
            if (target >= base_va && target + 4 <= base_va + mem_size) {
                next_pc = target;
            }
            break;
        }
        case Arm64InsnKind::Adrp: {
            const uint64_t base = d.is_64bit ? (cpu.pc & ~0xFFFULL) : cpu.pc;
            const uint64_t res = static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
            if (d.rd < 31) cpu.x[d.rd] = res;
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
            write_reg(d.rd, (read_reg64(d.rd) & mask) | (static_cast<uint64_t>(d.imm) << d.shift));
            break;
        }
        case Arm64InsnKind::AddImm: {
            const uint64_t base = d.rn == 31 ? cpu.sp : read_reg(d.rn);
            const uint64_t res = base + static_cast<uint64_t>(d.imm);
            if (d.set_flags) {
                update_zn(res);
                cpu.flag_c = (res & mask_width(d.is_64bit)) < (base & mask_width(d.is_64bit));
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
        case Arm64InsnKind::AddReg: {
            const uint64_t rhs = apply_shift(read_reg(d.rm), d.shift_kind, d.shift, d.is_64bit);
            const uint64_t res = read_reg(d.rn) + rhs;
            if (d.set_flags) update_zn(res);
            if (!(d.set_flags && d.rd == 31)) write_reg(d.rd, res);
            break;
        }
        case Arm64InsnKind::SubReg: {
            const uint64_t a = read_reg(d.rn);
            const uint64_t b = apply_shift(read_reg(d.rm), d.shift_kind, d.shift, d.is_64bit);
            const uint64_t res = a - b;
            if (d.set_flags) update_sub_flags(a, b, res);
            if (!(d.set_flags && d.rd == 31)) write_reg(d.rd, res);
            break;
        }
        case Arm64InsnKind::LogicalReg: {
            const uint64_t a = read_reg(d.rn);
            uint64_t b = apply_shift(read_reg(d.rm), d.shift_kind, d.shift, d.is_64bit);
            if (d.invert_rm) b = ~b & mask_width(d.is_64bit);
            uint64_t res = 0;
            switch (d.logical_op) {
            case LogicalOp::And: res = a & b; break;
            case LogicalOp::Orr: res = a | b; break;
            case LogicalOp::Eor: res = a ^ b; break;
            case LogicalOp::Ands:
                res = a & b;
                update_zn(res);
                cpu.flag_c = false;
                cpu.flag_v = false;
                break;
            }
            if (!(d.logical_op == LogicalOp::Ands && d.rd == 31)) {
                write_reg(d.rd, res);
            }
            break;
        }
        case Arm64InsnKind::LogicalImm: {
            const uint64_t a = read_reg(d.rn);
            const uint64_t b = d.uimm;
            uint64_t res = 0;
            switch (d.logical_op) {
            case LogicalOp::And: res = a & b; break;
            case LogicalOp::Orr: res = a | b; break;
            case LogicalOp::Eor: res = a ^ b; break;
            case LogicalOp::Ands:
                res = a & b;
                update_zn(res);
                cpu.flag_c = false;
                cpu.flag_v = false;
                break;
            }
            if (d.logical_op != LogicalOp::Ands && d.rd == 31) {
                cpu.sp = res;
            } else if (!(d.logical_op == LogicalOp::Ands && d.rd == 31)) {
                write_reg(d.rd, res);
            }
            break;
        }
        case Arm64InsnKind::Bitfield: {
            const unsigned width = d.is_64bit ? 64 : 32;
            const uint64_t src = read_reg(d.rn);
            uint64_t dst_val = (d.bitfield_kind == BitfieldKind::Bfm) ? read_reg(d.rd) : 0;
            if (d.imms >= d.immr) {
                const unsigned len = static_cast<unsigned>(d.imms - d.immr + 1);
                const uint64_t len_mask = (len >= 64) ? ~0ULL : ((1ULL << len) - 1);
                const uint64_t extracted = (src >> d.immr) & len_mask;
                if (d.bitfield_kind == BitfieldKind::Sbfm) {
                    dst_val = static_cast<uint64_t>(sign_extend(extracted, len));
                } else {
                    dst_val = (dst_val & ~len_mask) | extracted;
                }
            } else {
                const unsigned shift = width - d.immr;
                const unsigned len = static_cast<unsigned>(d.imms + 1);
                const uint64_t len_mask = (len >= 64) ? ~0ULL : ((1ULL << len) - 1);
                const uint64_t ins = (src & len_mask) << shift;
                const uint64_t ins_mask = len_mask << shift;
                dst_val = (dst_val & ~ins_mask) | ins;
            }
            write_reg(d.rd, dst_val);
            break;
        }
        case Arm64InsnKind::CondSelect: {
            uint64_t res = 0;
            if (eval_cond(d.cond, cpu)) {
                res = read_reg(d.rn);
            } else {
                const uint64_t rm_val = read_reg(d.rm);
                switch (d.csel_kind) {
                case CondSelectKind::Csel: res = rm_val; break;
                case CondSelectKind::Csinc: res = rm_val + 1; break;
                case CondSelectKind::Csinv: res = ~rm_val; break;
                case CondSelectKind::Csneg: res = (~rm_val) + 1; break;
                }
            }
            write_reg(d.rd, res);
            break;
        }
        case Arm64InsnKind::MulDiv: {
            const uint64_t n = read_reg(d.rn);
            const uint64_t m = read_reg(d.rm);
            const uint64_t a = read_reg(d.ra);
            uint64_t res = 0;
            switch (d.muldiv_op) {
            case MulDivOp::Madd: res = a + (n * m); break;
            case MulDivOp::Msub: res = a - (n * m); break;
            case MulDivOp::Udiv: res = m == 0 ? 0 : (n / m); break;
            case MulDivOp::Sdiv:
                if (m == 0) res = 0;
                else if (d.is_64bit)
                    res = static_cast<uint64_t>(static_cast<int64_t>(n) / static_cast<int64_t>(m));
                else
                    res = static_cast<uint64_t>(static_cast<uint32_t>(
                        static_cast<int32_t>(n) / static_cast<int32_t>(m)));
                break;
            case MulDivOp::Lslv: res = apply_shift(n, ShiftKind::Lsl, static_cast<uint8_t>(m), d.is_64bit); break;
            case MulDivOp::Lsrv: res = apply_shift(n, ShiftKind::Lsr, static_cast<uint8_t>(m), d.is_64bit); break;
            case MulDivOp::Asrv: res = apply_shift(n, ShiftKind::Asr, static_cast<uint8_t>(m), d.is_64bit); break;
            case MulDivOp::Rorv: res = apply_shift(n, ShiftKind::Ror, static_cast<uint8_t>(m), d.is_64bit); break;
            }
            write_reg(d.rd, res);
            break;
        }
        case Arm64InsnKind::LoadStorePair: {
            const uint64_t base = d.rn == 31 ? cpu.sp : read_reg64(d.rn);
            const uint64_t addr = (d.pair_mode == PairAddrMode::PostIndex)
                                      ? base
                                      : static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
            const size_t elem_sz = d.mem_bytes;
            if (d.is_load) {
                uint64_t v1 = 0, v2 = 0;
                if (read_mem(addr, elem_sz, v1) && read_mem(addr + elem_sz, elem_sz, v2)) {
                    write_reg(d.rd, v1);
                    write_reg(d.rt2, v2);
                }
            } else {
                const uint64_t v1 = read_reg(d.rd);
                const uint64_t v2 = read_reg(d.rt2);
                (void)write_mem(addr, elem_sz, v1);
                (void)write_mem(addr + elem_sz, elem_sz, v2);
            }
            if (d.pair_mode != PairAddrMode::SignedOffset) {
                const uint64_t wb = static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
                if (d.rn == 31) cpu.sp = wb;
                else if (d.rn < 31) cpu.x[d.rn] = wb;
            }
            break;
        }
        case Arm64InsnKind::LoadStoreImm: {
            const uint64_t base = d.rn == 31 ? cpu.sp : read_reg64(d.rn);
            const uint64_t addr = (d.pair_mode == PairAddrMode::PostIndex)
                                      ? base
                                      : static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
            const size_t sz = d.mem_bytes;
            if (d.is_load) {
                uint64_t v = 0;
                if (read_mem(addr, sz, v)) write_reg(d.rd, v);
            } else {
                (void)write_mem(addr, sz, read_reg(d.rd));
            }
            if (d.pair_mode != PairAddrMode::SignedOffset) {
                const uint64_t wb = static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
                if (d.rn == 31) cpu.sp = wb;
                else if (d.rn < 31) cpu.x[d.rn] = wb;
            }
            break;
        }
        case Arm64InsnKind::Branch: {
            const int64_t target = static_cast<int64_t>(cpu.pc) + d.imm;
            if (target < static_cast<int64_t>(base_va)) {
                cpu.steps_executed = static_cast<uint32_t>(steps);
                return cpu.x[0];
            }
            next_pc = static_cast<uint64_t>(target);
            break;
        }
        case Arm64InsnKind::BranchLink: {
            const int64_t target = static_cast<int64_t>(cpu.pc) + d.imm;
            if (target >= static_cast<int64_t>(base_va) &&
                static_cast<uint64_t>(target) + 4 <= base_va + mem_size) {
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
                if (target >= static_cast<int64_t>(base_va)) next_pc = static_cast<uint64_t>(target);
            }
            break;
        }
        default:
            break;
        }

        cpu.pc = next_pc;
    }

    cpu.steps_executed = static_cast<uint32_t>(steps);
    return cpu.x[0];
}

} // namespace

DecodedInsn decode_insn(uint32_t w) noexcept {
    DecodedInsn d{};
    d.raw = w;
    d.is_64bit = ((w >> 31) & 1) != 0;
    d.rd = static_cast<uint8_t>(w & 0x1F);
    d.rn = static_cast<uint8_t>((w >> 5) & 0x1F);
    d.rt2 = static_cast<uint8_t>((w >> 10) & 0x1F);
    d.ra = d.rt2;
    d.rm = static_cast<uint8_t>((w >> 16) & 0x1F);

    if ((w & 0xFFFFF01F) == 0xD503201F) {
        d.kind = Arm64InsnKind::Nop;
        return d;
    }
    if ((w & 0xFFFFFC1F) == 0xD65F0000) {
        d.kind = Arm64InsnKind::Ret;
        return d;
    }
    if ((w & 0xFFFFFC1F) == 0xD61F0000 || (w & 0xFFFFFC1F) == 0xD63F0000) {
        d.kind = Arm64InsnKind::BranchReg;
        d.is_link = ((w >> 21) & 1) != 0;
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

    if ((w & 0x1F800000) == 0x12000000) {
        d.kind = Arm64InsnKind::LogicalImm;
        d.logical_op = static_cast<LogicalOp>((w >> 29) & 0x3);
        d.uimm = decode_bitmask_imm(d.is_64bit, (w >> 22) & 1, (w >> 16) & 0x3F, (w >> 10) & 0x3F);
        return d;
    }

    if ((w & 0x1F800000) == 0x13000000) {
        d.kind = Arm64InsnKind::Bitfield;
        d.bitfield_kind = static_cast<BitfieldKind>((w >> 29) & 0x3);
        d.immr = static_cast<uint8_t>((w >> 16) & 0x3F);
        d.imms = static_cast<uint8_t>((w >> 10) & 0x3F);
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

    if ((w & 0x1F000000) == 0x0A000000) {
        d.kind = Arm64InsnKind::LogicalReg;
        d.logical_op = static_cast<LogicalOp>((w >> 29) & 0x3);
        d.shift_kind = static_cast<ShiftKind>((w >> 22) & 0x3);
        d.invert_rm = ((w >> 21) & 1) != 0;
        d.shift = static_cast<uint8_t>((w >> 10) & 0x3F);
        return d;
    }

    if ((w & 0x1F200000) == 0x0B000000 || (w & 0x1F200000) == 0x0B200000) {
        const bool is_sub = ((w >> 30) & 1) != 0;
        d.set_flags = ((w >> 29) & 1) != 0;
        d.shift_kind = static_cast<ShiftKind>((w >> 22) & 0x3);
        d.shift = static_cast<uint8_t>((w >> 10) & 0x3F);
        d.kind = is_sub ? Arm64InsnKind::SubReg : Arm64InsnKind::AddReg;
        return d;
    }

    if ((w & 0x1FE00000) == 0x1A800000) {
        d.kind = Arm64InsnKind::CondSelect;
        d.cond = static_cast<Arm64Cond>((w >> 12) & 0xF);
        const uint32_t op = (w >> 30) & 1;
        const uint32_t op2 = (w >> 10) & 0x3;
        d.csel_kind = static_cast<CondSelectKind>((op << 1) | (op2 & 1));
        return d;
    }

    if ((w & 0x1FE00000) == 0x1B000000) {
        d.kind = Arm64InsnKind::MulDiv;
        d.muldiv_op = ((w >> 15) & 1) ? MulDivOp::Msub : MulDivOp::Madd;
        return d;
    }

    if ((w & 0x1FE00000) == 0x1AC00000) {
        d.kind = Arm64InsnKind::MulDiv;
        const uint32_t opc = (w >> 10) & 0x3F;
        switch (opc) {
        case 2: d.muldiv_op = MulDivOp::Udiv; break;
        case 3: d.muldiv_op = MulDivOp::Sdiv; break;
        case 8: d.muldiv_op = MulDivOp::Lslv; break;
        case 9: d.muldiv_op = MulDivOp::Lsrv; break;
        case 10: d.muldiv_op = MulDivOp::Asrv; break;
        case 11: d.muldiv_op = MulDivOp::Rorv; break;
        default: d.muldiv_op = MulDivOp::Udiv; break;
        }
        return d;
    }

    if ((w & 0x3A000000) == 0x28000000) {
        if (((w >> 26) & 1) != 0) {
            d.kind = Arm64InsnKind::SimdOrFp;
            return d;
        }
        d.kind = Arm64InsnKind::LoadStorePair;
        d.is_load = ((w >> 22) & 1) != 0;
        const uint32_t opc = (w >> 30) & 0x3;
        d.is_64bit = (opc == 2);
        d.mem_bytes = d.is_64bit ? 8 : 4;
        const uint32_t mode_bits = (w >> 23) & 0x3;
        if (mode_bits == 1) d.pair_mode = PairAddrMode::PostIndex;
        else if (mode_bits == 3) d.pair_mode = PairAddrMode::PreIndex;
        else d.pair_mode = PairAddrMode::SignedOffset;
        const int64_t scale = d.is_64bit ? 8 : 4;
        d.imm = sign_extend((w >> 15) & 0x7F, 7) * scale;
        return d;
    }

    if ((w & 0x3B000000) == 0x39000000) {
        if (((w >> 26) & 1) != 0) {
            d.kind = Arm64InsnKind::SimdOrFp;
            return d;
        }
        d.kind = Arm64InsnKind::LoadStoreImm;
        const uint32_t size = (w >> 30) & 0x3;
        d.is_load = ((w >> 22) & 1) != 0;
        d.is_64bit = (size == 3);
        d.mem_bytes = static_cast<uint8_t>(1u << size);
        d.imm = static_cast<int64_t>(((w >> 10) & 0xFFF) << size);
        return d;
    }
    if ((w & 0x3B200000) == 0x38000000) {
        if (((w >> 26) & 1) != 0) {
            d.kind = Arm64InsnKind::SimdOrFp;
            return d;
        }
        d.kind = Arm64InsnKind::LoadStoreImm;
        const uint32_t size = (w >> 30) & 0x3;
        d.is_load = ((w >> 22) & 1) != 0;
        d.is_64bit = (size == 3);
        d.mem_bytes = static_cast<uint8_t>(1u << size);
        d.imm = sign_extend((w >> 12) & 0x1FF, 9);
        const uint32_t mode_bits = (w >> 10) & 0x3;
        if (mode_bits == 1) d.pair_mode = PairAddrMode::PostIndex;
        else if (mode_bits == 3) d.pair_mode = PairAddrMode::PreIndex;
        else d.pair_mode = PairAddrMode::SignedOffset;
        return d;
    }
    if ((w & 0x3B000000) == 0x18000000) {
        d.kind = Arm64InsnKind::LoadStoreImm;
        d.is_load = true;
        return d;
    }

    if ((w & 0x1E000000) == 0x1E000000 || (w & 0x0E000000) == 0x0E000000) {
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
        case Arm64InsnKind::BranchReg:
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
    const uint64_t base_va = 0x100000ULL;
    if (cpu.pc < base_va) cpu.pc += base_va;
    return exec_range(reinterpret_cast<const uint8_t*>(words), count * 4, base_va, cpu, max_steps);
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

    auto accumulate_stats = [&](const uint8_t* ptr, size_t sz) {
        const auto st = na::arm64::analyze_code_bytes(ptr, sz);
        out.total_insns += st.total_insns;
        out.known_insns += st.known_insns;
        out.branch_insns += st.branch_insns;
        out.call_bl_insns += st.call_bl_insns;
        out.ret_insns += st.ret_insns;
        out.adrp_insns += st.adrp_insns;
        out.load_store_insns += st.load_store_insns;
        out.svc_insns += st.svc_insns;
    };

    bool scanned_sections = false;
    if (eh->e_shoff > 0 && eh->e_shnum > 0 && eh->e_shentsize >= sizeof(Elf64Shdr) &&
        eh->e_shoff + static_cast<uint64_t>(eh->e_shnum) * eh->e_shentsize <= len) {
        for (uint16_t i = 0; i < eh->e_shnum; ++i) {
            const auto* sh = reinterpret_cast<const Elf64Shdr*>(
                data + eh->e_shoff + static_cast<size_t>(i) * eh->e_shentsize);
            if (sh->sh_type == kShtProgbits && (sh->sh_flags & kShfExecInstr) != 0 &&
                sh->sh_offset + sh->sh_size <= len) {
                accumulate_stats(data + sh->sh_offset, static_cast<size_t>(sh->sh_size));
                scanned_sections = true;
            }
        }
    }

    if (!scanned_sections) {
        for (uint16_t i = 0; i < eh->e_phnum; ++i) {
            const auto* ph = reinterpret_cast<const Elf64Phdr*>(
                data + eh->e_phoff + static_cast<size_t>(i) * eh->e_phentsize);
            if (static_cast<SegmentType>(ph->p_type) == SegmentType::Load && (ph->p_flags & kPfX) != 0) {
                if (ph->p_offset + ph->p_filesz > len) {
                    out.status = NA_ELF_INVALID_BOUNDS;
                    return out;
                }
                accumulate_stats(data + ph->p_offset, static_cast<size_t>(ph->p_filesz));
            }
        }
    }
    out.status = NA_ELF_OK;
    return out;
}

extern "C" NaArm64ExecReport na_native_exec_arm64_export(const uint8_t* data, size_t len,
                                                           const char* symbol_name,
                                                           uint64_t arg0, uint64_t arg1) {
    using namespace na::elf;
    NaArm64ExecReport out{};
    if (!data || !symbol_name || len < sizeof(Elf64Ehdr)) {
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

    uint64_t min_vaddr = UINT64_MAX;
    uint64_t max_vaddr = 0;
    uint64_t dyn_vaddr = 0;
    uint64_t dyn_size = 0;
    for (uint16_t i = 0; i < eh->e_phnum; ++i) {
        const auto* ph = reinterpret_cast<const Elf64Phdr*>(
            data + eh->e_phoff + static_cast<size_t>(i) * eh->e_phentsize);
        if (static_cast<SegmentType>(ph->p_type) == SegmentType::Load) {
            min_vaddr = std::min(min_vaddr, ph->p_vaddr);
            max_vaddr = std::max(max_vaddr, ph->p_vaddr + ph->p_memsz);
        } else if (static_cast<SegmentType>(ph->p_type) == SegmentType::Dynamic) {
            dyn_vaddr = ph->p_vaddr;
            dyn_size = ph->p_memsz;
        }
    }
    if (min_vaddr >= max_vaddr || max_vaddr - min_vaddr > 64ULL * 1024 * 1024) {
        out.status = NA_ELF_INVALID_BOUNDS;
        return out;
    }

    const uint64_t base_va = 0x400000ULL;
    const size_t image_size = static_cast<size_t>(max_vaddr - min_vaddr);
    std::vector<uint8_t> image(image_size, 0);
    for (uint16_t i = 0; i < eh->e_phnum; ++i) {
        const auto* ph = reinterpret_cast<const Elf64Phdr*>(
            data + eh->e_phoff + static_cast<size_t>(i) * eh->e_phentsize);
        if (static_cast<SegmentType>(ph->p_type) == SegmentType::Load) {
            if (ph->p_offset + ph->p_filesz > len) {
                out.status = NA_ELF_INVALID_BOUNDS;
                return out;
            }
            const size_t dst_off = static_cast<size_t>(ph->p_vaddr - min_vaddr);
            if (ph->p_filesz > 0) {
                std::memcpy(image.data() + dst_off, data + ph->p_offset, static_cast<size_t>(ph->p_filesz));
            }
        }
    }

    uint64_t symtab_va = 0, strtab_va = 0, strtab_sz = 0, syment = sizeof(Elf64Sym);
    uint64_t rela_va = 0, rela_sz = 0, rela_ent = sizeof(Elf64Rela);
    if (dyn_vaddr >= min_vaddr && dyn_vaddr + dyn_size <= max_vaddr) {
        const auto* dyn = reinterpret_cast<const Elf64Dyn*>(image.data() + (dyn_vaddr - min_vaddr));
        const size_t cnt = dyn_size / sizeof(Elf64Dyn);
        for (size_t i = 0; i < cnt && dyn[i].d_tag != 0; ++i) {
            switch (static_cast<DynTag>(dyn[i].d_tag)) {
            case DynTag::SymTab: symtab_va = dyn[i].d_val; break;
            case DynTag::StrTab: strtab_va = dyn[i].d_val; break;
            case DynTag::StrSz: strtab_sz = dyn[i].d_val; break;
            case DynTag::SymEnt: syment = dyn[i].d_val; break;
            case DynTag::Rela: rela_va = dyn[i].d_val; break;
            case DynTag::RelaSz: rela_sz = dyn[i].d_val; break;
            case DynTag::RelaEnt: rela_ent = dyn[i].d_val; break;
            default: break;
            }
        }
    }

    if (rela_va >= min_vaddr && rela_va + rela_sz <= max_vaddr && rela_ent >= sizeof(Elf64Rela)) {
        const size_t rcnt = rela_sz / rela_ent;
        for (size_t i = 0; i < rcnt; ++i) {
            const auto* r = reinterpret_cast<const Elf64Rela*>(
                image.data() + (rela_va - min_vaddr) + i * rela_ent);
            const uint32_t rtype = static_cast<uint32_t>(r->r_info & 0xFFFFFFFF);
            if (rtype == 1027 && r->r_offset >= min_vaddr && r->r_offset + 8 <= max_vaddr) {
                const uint64_t val = base_va + static_cast<uint64_t>(r->r_addend);
                std::memcpy(image.data() + (r->r_offset - min_vaddr), &val, 8);
            }
        }
    }

    uint64_t target_va = 0;
    if (symtab_va >= min_vaddr && strtab_va >= min_vaddr && syment >= sizeof(Elf64Sym)) {
        const auto* strtab = reinterpret_cast<const char*>(image.data() + (strtab_va - min_vaddr));
        const size_t sym_count = (strtab_va > symtab_va) ? ((strtab_va - symtab_va) / syment) : 0;
        for (size_t i = 0; i < sym_count; ++i) {
            const auto* s = reinterpret_cast<const Elf64Sym*>(
                image.data() + (symtab_va - min_vaddr) + i * syment);
            if (s->st_value != 0 && s->st_name < strtab_sz) {
                if (std::string_view(strtab + s->st_name) == symbol_name) {
                    target_va = base_va + (s->st_value - min_vaddr);
                    break;
                }
            }
        }
    }

    out.status = NA_ELF_OK;
    if (target_va == 0) {
        return out;
    }

    out.found_symbol = 1;
    na::arm64::Arm64CpuState cpu{};
    cpu.x[0] = arg0;
    cpu.x[1] = arg1;
    cpu.pc = target_va;
    out.return_value = na::arm64::exec_range(image.data(), image.size(), base_va, cpu, 16384);
    out.steps_executed = cpu.steps_executed;
    out.end_pc = cpu.pc;
    return out;
}
