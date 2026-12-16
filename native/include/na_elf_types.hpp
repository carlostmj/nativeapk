#pragma once

#include <cstdint>

namespace na::elf {

enum class ElfClass : uint8_t {
    Elf32 = 1,
    Elf64 = 2,
};

enum class ElfDataEncoding : uint8_t {
    LittleEndian = 1,
    BigEndian = 2,
};

enum class ElfType : uint16_t {
    None = 0,
    Rel = 1,
    Exec = 2,
    Dyn = 3,
    Core = 4,
};

enum class ElfMachine : uint16_t {
    X86 = 3,
    Arm = 40,
    X86_64 = 62,
    Aarch64 = 183,
};

enum class SegmentType : uint32_t {
    Null = 0,
    Load = 1,
    Dynamic = 2,
    Interp = 3,
    Note = 4,
    Phdr = 6,
    Tls = 7,
    GnuRelro = 0x6474e552,
};

enum class DynTag : int64_t {
    Null = 0,
    Needed = 1,
    PltRelSz = 2,
    Hash = 4,
    StrTab = 5,
    SymTab = 6,
    Rela = 7,
    RelaSz = 8,
    RelaEnt = 9,
    StrSz = 10,
    SymEnt = 11,
    Init = 12,
    Fini = 13,
    InitArray = 25,
    FiniArray = 26,
    InitArraySz = 27,
    FiniArraySz = 28,
    JmpRel = 23,
    Rel = 17,
    RelSz = 18,
    RelEnt = 19,
    GnuHash = 0x6ffffef5,
};

enum class RelocX86 : uint32_t {
    None = 0,
    Abs32 = 1,
    Pc32 = 2,
    Copy = 5,
    GlobDat = 6,
    JumpSlot = 7,
    Relative = 8,
};

enum class RelocX64 : uint32_t {
    None = 0,
    Abs64 = 1,
    Copy = 5,
    GlobDat = 6,
    JumpSlot = 7,
    Relative = 8,
};

enum class RelocAarch64 : uint32_t {
    None = 0,
    Abs64 = 257,
    Copy = 1024,
    GlobDat = 1025,
    JumpSlot = 1026,
    Relative = 1027,
};

enum class UnifiedRelocKind {
    None,
    Relative,
    SymbolAbs64,
    SymbolSlot,
    Copy,
    Unknown,
};

constexpr UnifiedRelocKind classify_reloc(ElfMachine arch, uint32_t rtype) noexcept {
    if (arch == ElfMachine::X86_64) {
        switch (static_cast<RelocX64>(rtype)) {
        case RelocX64::None:
            return UnifiedRelocKind::None;
        case RelocX64::Relative:
            return UnifiedRelocKind::Relative;
        case RelocX64::Abs64:
            return UnifiedRelocKind::SymbolAbs64;
        case RelocX64::GlobDat:
        case RelocX64::JumpSlot:
            return UnifiedRelocKind::SymbolSlot;
        case RelocX64::Copy:
            return UnifiedRelocKind::Copy;
        default:
            return UnifiedRelocKind::Unknown;
        }
    }
    if (arch == ElfMachine::Aarch64) {
        switch (static_cast<RelocAarch64>(rtype)) {
        case RelocAarch64::None:
            return UnifiedRelocKind::None;
        case RelocAarch64::Relative:
            return UnifiedRelocKind::Relative;
        case RelocAarch64::Abs64:
            return UnifiedRelocKind::SymbolAbs64;
        case RelocAarch64::GlobDat:
        case RelocAarch64::JumpSlot:
            return UnifiedRelocKind::SymbolSlot;
        case RelocAarch64::Copy:
            return UnifiedRelocKind::Copy;
        default:
            return UnifiedRelocKind::Unknown;
        }
    }
    return UnifiedRelocKind::Unknown;
}

struct Elf64Ehdr {
    uint8_t e_ident[16];
    uint16_t e_type;
    uint16_t e_machine;
    uint32_t e_version;
    uint64_t e_entry;
    uint64_t e_phoff;
    uint64_t e_shoff;
    uint32_t e_flags;
    uint16_t e_ehsize;
    uint16_t e_phentsize;
    uint16_t e_phnum;
    uint16_t e_shentsize;
    uint16_t e_shnum;
    uint16_t e_shstrndx;
};

struct Elf64Phdr {
    uint32_t p_type;
    uint32_t p_flags;
    uint64_t p_offset;
    uint64_t p_vaddr;
    uint64_t p_paddr;
    uint64_t p_filesz;
    uint64_t p_memsz;
    uint64_t p_align;
};

struct Elf64Dyn {
    int64_t d_tag;
    uint64_t d_val;
};

struct Elf64Sym {
    uint32_t st_name;
    uint8_t st_info;
    uint8_t st_other;
    uint16_t st_shndx;
    uint64_t st_value;
    uint64_t st_size;
};

struct Elf64Rela {
    uint64_t r_offset;
    uint64_t r_info;
    int64_t r_addend;
};

struct Elf32Ehdr {
    uint8_t e_ident[16];
    uint16_t e_type;
    uint16_t e_machine;
    uint32_t e_version;
    uint32_t e_entry;
    uint32_t e_phoff;
    uint32_t e_shoff;
    uint32_t e_flags;
    uint16_t e_ehsize;
    uint16_t e_phentsize;
    uint16_t e_phnum;
    uint16_t e_shentsize;
    uint16_t e_shnum;
    uint16_t e_shstrndx;
};

struct Elf32Phdr {
    uint32_t p_type;
    uint32_t p_offset;
    uint32_t p_vaddr;
    uint32_t p_paddr;
    uint32_t p_filesz;
    uint32_t p_memsz;
    uint32_t p_flags;
    uint32_t p_align;
};

struct Elf32Dyn {
    int32_t d_tag;
    uint32_t d_val;
};

struct Elf32Sym {
    uint32_t st_name;
    uint32_t st_value;
    uint32_t st_size;
    uint8_t st_info;
    uint8_t st_other;
    uint16_t st_shndx;
};

struct Elf32Rel {
    uint32_t r_offset;
    uint32_t r_info;
};

struct Elf64Shdr {
    uint32_t sh_name;
    uint32_t sh_type;
    uint64_t sh_flags;
    uint64_t sh_addr;
    uint64_t sh_offset;
    uint64_t sh_size;
    uint32_t sh_link;
    uint32_t sh_info;
    uint64_t sh_addralign;
    uint64_t sh_entsize;
};

constexpr uint32_t kShtProgbits = 1;
constexpr uint64_t kShfExecInstr = 0x4;
constexpr uint32_t kPfX = 1;
constexpr uint32_t kPfW = 2;
constexpr uint32_t kPfR = 4;

constexpr uint32_t elf64_r_sym(uint64_t info) noexcept {
    return static_cast<uint32_t>(info >> 32);
}

constexpr uint32_t elf64_r_type(uint64_t info) noexcept {
    return static_cast<uint32_t>(info & 0xFFFFFFFFu);
}

constexpr uint32_t elf32_r_sym(uint32_t info) noexcept { return info >> 8; }
constexpr uint32_t elf32_r_type(uint32_t info) noexcept { return info & 0xFFu; }

} // namespace na::elf
