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
    Adrp = 5,
    Movz = 6,
    Movn = 7,
    Movk = 8,
    AddImm = 9,
    SubImm = 10,
    AddReg = 11,
    SubReg = 12,
    LoadStoreImm = 13,
    LoadStorePair = 14,
    Svc = 15,
    SimdOrFp = 16,
    Unknown = 17,
};

struct DecodedInsn {
    Arm64InsnKind kind = Arm64InsnKind::Unknown;
    uint32_t raw = 0;
    uint8_t rd = 0;
    uint8_t rn = 0;
    uint8_t rm = 0;
    uint8_t shift = 0;
    int64_t imm = 0;
    bool is_64bit = true;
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
    uint64_t sp = 0;
    uint64_t pc = 0;
    uint32_t nzcv = 0;
};

DecodedInsn decode_insn(uint32_t word) noexcept;
Arm64CodeStats analyze_code_bytes(const uint8_t* bytes, size_t len) noexcept;
uint64_t execute_snippet(const uint32_t* words, size_t count, Arm64CpuState& cpu,
                         size_t max_steps = 4096) noexcept;

} // namespace na::arm64
