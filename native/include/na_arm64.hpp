#pragma once

#include <array>
#include <cstddef>
#include <cstdint>

namespace na::arm64 {

enum class Arm64InsnKind : uint32_t {
    Nop = 0,
    Ret = 1,
    Branch = 2,
    BranchLink = 3,
    BranchCond = 4,
    BranchReg = 5,
    Adrp = 6,
    Movz = 7,
    Movn = 8,
    Movk = 9,
    AddImm = 10,
    SubImm = 11,
    AddReg = 12,
    SubReg = 13,
    LogicalReg = 14,
    LogicalImm = 15,
    Bitfield = 16,
    CondSelect = 17,
    MulDiv = 18,
    LoadStoreImm = 19,
    LoadStorePair = 20,
    Svc = 21,
    SimdOrFp = 22,
    Unknown = 23,
};

enum class Arm64Cond : uint8_t {
    Eq = 0, Ne = 1, Cs = 2, Cc = 3, Mi = 4, Pl = 5, Vs = 6, Vc = 7,
    Hi = 8, Ls = 9, Ge = 10, Lt = 11, Gt = 12, Le = 13, Al = 14, Nv = 15,
};

enum class PairAddrMode : uint8_t {
    PostIndex = 1,
    SignedOffset = 2,
    PreIndex = 3,
};

enum class LogicalOp : uint8_t {
    And = 0,
    Orr = 1,
    Eor = 2,
    Ands = 3,
};

enum class ShiftKind : uint8_t {
    Lsl = 0,
    Lsr = 1,
    Asr = 2,
    Ror = 3,
};

enum class BitfieldKind : uint8_t {
    Sbfm = 0,
    Bfm = 1,
    Ubfm = 2,
};

enum class CondSelectKind : uint8_t {
    Csel = 0,
    Csinc = 1,
    Csinv = 2,
    Csneg = 3,
};

enum class MulDivOp : uint8_t {
    Madd = 0,
    Msub = 1,
    Udiv = 2,
    Sdiv = 3,
    Lslv = 4,
    Lsrv = 5,
    Asrv = 6,
    Rorv = 7,
};

enum class Arm64FpOp : uint8_t {
    None = 0,
    FmovFromGpr = 1,
    FmovToGpr = 2,
    FpLoad = 3,
    FpStore = 4,
};

struct DecodedInsn {
    Arm64InsnKind kind = Arm64InsnKind::Unknown;
    uint32_t raw = 0;
    uint8_t rd = 0;
    uint8_t rt2 = 0;
    uint8_t rn = 0;
    uint8_t rm = 0;
    uint8_t ra = 0;
    uint8_t shift = 0;
    uint8_t imms = 0;
    uint8_t immr = 0;
    Arm64Cond cond = Arm64Cond::Al;
    PairAddrMode pair_mode = PairAddrMode::SignedOffset;
    LogicalOp logical_op = LogicalOp::And;
    ShiftKind shift_kind = ShiftKind::Lsl;
    BitfieldKind bitfield_kind = BitfieldKind::Ubfm;
    CondSelectKind csel_kind = CondSelectKind::Csel;
    MulDivOp muldiv_op = MulDivOp::Madd;
    Arm64FpOp fp_op = Arm64FpOp::None;
    bool is_64bit = true;
    bool set_flags = false;
    bool invert_rm = false;
    bool is_load = false;
    bool is_link = false;
    bool is_cbnz = false;
    bool is_cbz_variant = false;
    bool is_extended_reg = false;
    uint8_t extend_option = 0;
    uint8_t mem_bytes = 8;
    int64_t imm = 0;
    uint64_t uimm = 0;
};

struct Arm64CodeStats {
    uint32_t total_insns;
    uint32_t known_insns;
    uint32_t branch_insns;
    uint32_t call_bl_insns;
    uint32_t ret_insns;
    uint32_t adrp_insns;
    uint32_t load_store_insns;
    uint32_t svc_insns;
};

struct Arm64CpuState {
    std::array<uint64_t, 31> x{};
    std::array<uint64_t, 32> v{};
    uint64_t sp = 0;
    uint64_t pc = 0;
    bool flag_n = false;
    bool flag_z = false;
    bool flag_c = false;
    bool flag_v = false;
    uint32_t steps_executed = 0;
    uint32_t extern_calls = 0;
};

DecodedInsn decode_insn(uint32_t word) noexcept;
Arm64CodeStats analyze_code_bytes(const uint8_t* bytes, size_t len) noexcept;
uint64_t execute_snippet(const uint32_t* words, size_t count, Arm64CpuState& cpu,
                         size_t max_steps = 4096) noexcept;

} // namespace na::arm64
