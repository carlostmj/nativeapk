#include "na_bionic.hpp"
#include "na_elf_types.hpp"
#include "na_jni.hpp"
#include "na_native.h"

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <limits>
#include <mutex>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_SYSV_ABI __attribute__((sysv_abi))
#if defined(__i386__)
#define NA_FORCE_ALIGN __attribute__((force_align_arg_pointer))
#define NA_NOINLINE __attribute__((noinline))
#else
#define NA_FORCE_ALIGN
#define NA_NOINLINE
#endif
#else
#define NA_SYSV_ABI
#define NA_FORCE_ALIGN
#define NA_NOINLINE
#endif

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#else
#include <sys/mman.h>
#include <unistd.h>
#endif

namespace {

using namespace na::elf;

constexpr uint64_t kPageSize = 4096;

NA_NOINLINE void call_elf_initializer(uint64_t address) {
#if defined(_WIN32) && defined(__i386__)
    uintptr_t saved_sp = 0;
    const uintptr_t target = static_cast<uintptr_t>(address);
    asm volatile("movl %%esp, %0" : "=m"(saved_sp));
    asm volatile("andl $-16, %%esp\n\tcall *%0"
                 :
                 : "r"(target)
                 : "eax", "ecx", "edx", "memory", "cc");
    asm volatile("movl %0, %%esp" : : "m"(saved_sp) : "memory");
#else
    using InitFn = void(NA_SYSV_ABI*)();
    reinterpret_cast<InitFn>(address)();
#endif
}

uint64_t align_down(uint64_t v) noexcept { return v & ~(kPageSize - 1); }
uint64_t align_up(uint64_t v) noexcept { return (v + kPageSize - 1) & ~(kPageSize - 1); }

NaElfArch map_machine(uint16_t machine) noexcept {
    switch (static_cast<ElfMachine>(machine)) {
    case ElfMachine::X86_64:
        return NA_ELF_ARCH_X86_64;
    case ElfMachine::Aarch64:
        return NA_ELF_ARCH_AARCH64;
    case ElfMachine::X86:
        return NA_ELF_ARCH_X86;
    case ElfMachine::Arm:
        return NA_ELF_ARCH_ARM;
    default:
        return NA_ELF_ARCH_UNKNOWN;
    }
}

struct ParsedElf64 {
    NaElfStatus status = NA_ELF_OK;
    const Elf64Ehdr* ehdr = nullptr;
    std::vector<const Elf64Phdr*> loads;
    const Elf64Phdr* dynamic_phdr = nullptr;
    uint64_t min_vaddr = std::numeric_limits<uint64_t>::max();
    uint64_t max_vaddr = 0;
};

ParsedElf64 parse_elf64_headers(const uint8_t* data, size_t len) noexcept {
    ParsedElf64 res;
    if (!data || len < sizeof(Elf64Ehdr)) {
        res.status = NA_ELF_INVALID_BOUNDS;
        return res;
    }
    const auto* eh = reinterpret_cast<const Elf64Ehdr*>(data);
    if (eh->e_ident[0] != 0x7F || eh->e_ident[1] != 'E' || eh->e_ident[2] != 'L' ||
        eh->e_ident[3] != 'F') {
        res.status = NA_ELF_INVALID_MAGIC;
        return res;
    }
    if (eh->e_ident[4] != static_cast<uint8_t>(ElfClass::Elf64) ||
        eh->e_ident[5] != static_cast<uint8_t>(ElfDataEncoding::LittleEndian)) {
        res.status = NA_ELF_UNSUPPORTED_CLASS;
        return res;
    }
    if (eh->e_phoff + static_cast<uint64_t>(eh->e_phnum) * eh->e_phentsize > len ||
        eh->e_phentsize < sizeof(Elf64Phdr)) {
        res.status = NA_ELF_INVALID_BOUNDS;
        return res;
    }

    res.ehdr = eh;
    for (uint16_t i = 0; i < eh->e_phnum; ++i) {
        const auto* ph = reinterpret_cast<const Elf64Phdr*>(
            data + eh->e_phoff + static_cast<size_t>(i) * eh->e_phentsize);
        const auto ptype = static_cast<SegmentType>(ph->p_type);
        if (ptype == SegmentType::Load) {
            if (ph->p_offset + ph->p_filesz > len || ph->p_memsz < ph->p_filesz) {
                res.status = NA_ELF_INVALID_BOUNDS;
                return res;
            }
            const uint64_t seg_start = align_down(ph->p_vaddr);
            const uint64_t seg_end = align_up(ph->p_vaddr + ph->p_memsz);
            res.min_vaddr = std::min(res.min_vaddr, seg_start);
            res.max_vaddr = std::max(res.max_vaddr, seg_end);
            res.loads.push_back(ph);
        } else if (ptype == SegmentType::Dynamic) {
            res.dynamic_phdr = ph;
        }
    }

    if (res.loads.empty() || res.max_vaddr <= res.min_vaddr) {
        res.status = NA_ELF_INVALID_BOUNDS;
    }
    return res;
}

// Converte um endereço virtual (vaddr) de ELF para offset no arquivo usando os segmentos PT_LOAD.
const uint8_t* vaddr_to_file_ptr(
    const uint8_t* data, size_t len, const std::vector<const Elf64Phdr*>& loads, uint64_t vaddr,
    size_t* out_avail = nullptr) noexcept {
    for (const auto* ph : loads) {
        if (vaddr >= ph->p_vaddr && vaddr < ph->p_vaddr + ph->p_filesz) {
            const uint64_t off = ph->p_offset + (vaddr - ph->p_vaddr);
            if (off < len) {
                if (out_avail) {
                    *out_avail = static_cast<size_t>(std::min<uint64_t>(
                        len - off, ph->p_filesz - (vaddr - ph->p_vaddr)));
                }
                return data + off;
            }
        }
    }
    return nullptr;
}

struct DynamicMeta {
    uint64_t strtab_vaddr = 0;
    uint64_t strsz = 0;
    uint64_t symtab_vaddr = 0;
    uint64_t syment = sizeof(Elf64Sym);
    uint64_t rela_vaddr = 0;
    uint64_t relasz = 0;
    uint64_t jmprel_vaddr = 0;
    uint64_t pltrelsz = 0;
    uint64_t hash_vaddr = 0;
    uint64_t gnu_hash_vaddr = 0;
    uint64_t init_vaddr = 0;
    uint64_t init_array_vaddr = 0;
    uint64_t init_array_sz = 0;
    uint32_t needed_count = 0;
};

DynamicMeta parse_dynamic_raw(
    const uint8_t* data, size_t len, const Elf64Phdr* dyn_phdr) noexcept {
    DynamicMeta dm;
    if (!dyn_phdr || dyn_phdr->p_offset + dyn_phdr->p_filesz > len) {
        return dm;
    }
    const size_t count = static_cast<size_t>(dyn_phdr->p_filesz / sizeof(Elf64Dyn));
    const auto* entries = reinterpret_cast<const Elf64Dyn*>(data + dyn_phdr->p_offset);
    for (size_t i = 0; i < count; ++i) {
        const auto tag = static_cast<DynTag>(entries[i].d_tag);
        if (tag == DynTag::Null) {
            break;
        }
        switch (tag) {
        case DynTag::Needed:
            ++dm.needed_count;
            break;
        case DynTag::StrTab:
            dm.strtab_vaddr = entries[i].d_val;
            break;
        case DynTag::StrSz:
            dm.strsz = entries[i].d_val;
            break;
        case DynTag::SymTab:
            dm.symtab_vaddr = entries[i].d_val;
            break;
        case DynTag::SymEnt:
            if (entries[i].d_val >= sizeof(Elf64Sym)) {
                dm.syment = entries[i].d_val;
            }
            break;
        case DynTag::Init:
            dm.init_vaddr = entries[i].d_val;
            break;
        case DynTag::InitArray:
            dm.init_array_vaddr = entries[i].d_val;
            break;
        case DynTag::InitArraySz:
            dm.init_array_sz = entries[i].d_val;
            break;
        case DynTag::Rela:
            dm.rela_vaddr = entries[i].d_val;
            break;
        case DynTag::RelaSz:
            dm.relasz = entries[i].d_val;
            break;
        case DynTag::JmpRel:
            dm.jmprel_vaddr = entries[i].d_val;
            break;
        case DynTag::PltRelSz:
            dm.pltrelsz = entries[i].d_val;
            break;
        case DynTag::Hash:
            dm.hash_vaddr = entries[i].d_val;
            break;
        case DynTag::GnuHash:
            dm.gnu_hash_vaddr = entries[i].d_val;
            break;
        default:
            break;
        }
    }
    return dm;
}

uint32_t estimate_sym_count(
    const uint8_t* data, size_t len, const ParsedElf64& parsed, const DynamicMeta& dm) noexcept {
    if (dm.hash_vaddr != 0) {
        size_t avail = 0;
        const uint8_t* p = vaddr_to_file_ptr(data, len, parsed.loads, dm.hash_vaddr, &avail);
        if (p && avail >= 8) {
            // DT_HASH: [nbucket (u32), nchain (u32)] -> nchain == sym count
            return reinterpret_cast<const uint32_t*>(p)[1];
        }
    }
    if (dm.symtab_vaddr != 0 && dm.strtab_vaddr > dm.symtab_vaddr) {
        return static_cast<uint32_t>((dm.strtab_vaddr - dm.symtab_vaddr) / dm.syment);
    }
    return 0;
}

void* alloc_rw_memory(size_t size) noexcept {
#if defined(_WIN32)
    return VirtualAlloc(nullptr, size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
#else
    void* p = mmap(nullptr, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    return p == MAP_FAILED ? nullptr : p;
#endif
}

void protect_segment(void* addr, size_t size, uint32_t p_flags) noexcept {
    const bool r = (p_flags & kPfR) != 0;
    const bool w = (p_flags & kPfW) != 0;
    const bool x = (p_flags & kPfX) != 0;
#if defined(_WIN32)
    DWORD prot = PAGE_NOACCESS;
    if (x && w) {
        prot = PAGE_EXECUTE_READWRITE;
    } else if (x) {
        prot = PAGE_EXECUTE_READ;
    } else if (w) {
        prot = PAGE_READWRITE;
    } else if (r) {
        prot = PAGE_READONLY;
    }
    DWORD old_prot = 0;
    VirtualProtect(addr, size, prot, &old_prot);
#else
    int prot = PROT_NONE;
    if (r) prot |= PROT_READ;
    if (w) prot |= PROT_WRITE;
    if (x) prot |= PROT_EXEC;
    mprotect(addr, size, prot);
#endif
}

struct LoadedModuleRecord {
    uint64_t load_bias = 0;
    uint64_t mapped_base = 0;
    uint64_t mapped_size = 0;
    const void* syms = nullptr;
    bool syms_32 = false;
    const char* strs = nullptr;
    uint32_t sym_count = 0;
    uint64_t strsz = 0;
    uint64_t jni_onload_addr = 0;
};

std::mutex g_modules_mu;
uint32_t g_next_module_id = 1;
std::unordered_map<uint32_t, LoadedModuleRecord> g_modules;
std::unordered_map<std::string, uint32_t> g_library_modules;
std::unordered_map<uint32_t, std::string> g_module_names;

std::string library_basename(const char* name) {
    if (!name) return {};
    std::string value(name);
    const auto slash = value.find_last_of("/\\");
    if (slash != std::string::npos) value.erase(0, slash + 1);
    return value;
}

struct DynamicMeta32 {
    uint32_t strtab_vaddr = 0;
    uint32_t strsz = 0;
    uint32_t symtab_vaddr = 0;
    uint32_t syment = sizeof(Elf32Sym);
    uint32_t rel_vaddr = 0;
    uint32_t relsz = 0;
    uint32_t jmprel_vaddr = 0;
    uint32_t pltrelsz = 0;
    uint32_t hash_vaddr = 0;
    uint32_t init_vaddr = 0;
    uint32_t init_array_vaddr = 0;
    uint32_t init_array_sz = 0;
};

NaElfLoadReport load_elf32_x86(const uint8_t* data, size_t len) noexcept {
    NaElfLoadReport rep{};
    if (!data || len < sizeof(Elf32Ehdr) || data[4] != static_cast<uint8_t>(ElfClass::Elf32)) {
        rep.status = NA_ELF_UNSUPPORTED_CLASS;
        return rep;
    }
    const auto* eh = reinterpret_cast<const Elf32Ehdr*>(data);
    if (eh->e_ident[0] != 0x7F || eh->e_ident[1] != 'E' || eh->e_ident[2] != 'L' ||
        eh->e_ident[3] != 'F' || eh->e_ident[5] != static_cast<uint8_t>(ElfDataEncoding::LittleEndian)) {
        rep.status = NA_ELF_INVALID_MAGIC;
        return rep;
    }
    if (eh->e_machine != static_cast<uint16_t>(ElfMachine::X86)) {
        rep.status = NA_ELF_UNSUPPORTED_ARCH;
        return rep;
    }
    if (eh->e_phentsize < sizeof(Elf32Phdr) ||
        static_cast<uint64_t>(eh->e_phoff) + static_cast<uint64_t>(eh->e_phnum) * eh->e_phentsize > len) {
        rep.status = NA_ELF_INVALID_BOUNDS;
        return rep;
    }

    std::vector<const Elf32Phdr*> loads;
    const Elf32Phdr* dyn_phdr = nullptr;
    uint32_t min_va = UINT32_MAX;
    uint32_t max_va = 0;
    for (uint16_t i = 0; i < eh->e_phnum; ++i) {
        const auto* ph = reinterpret_cast<const Elf32Phdr*>(data + eh->e_phoff + static_cast<size_t>(i) * eh->e_phentsize);
        if (ph->p_type == static_cast<uint32_t>(SegmentType::Load)) {
            if (static_cast<uint64_t>(ph->p_offset) + ph->p_filesz > len || ph->p_memsz < ph->p_filesz ||
                static_cast<uint64_t>(ph->p_vaddr) + ph->p_memsz > UINT32_MAX) {
                rep.status = NA_ELF_INVALID_BOUNDS;
                return rep;
            }
            min_va = std::min(min_va, static_cast<uint32_t>(align_down(ph->p_vaddr)));
            max_va = std::max(max_va, static_cast<uint32_t>(align_up(static_cast<uint64_t>(ph->p_vaddr) + ph->p_memsz)));
            loads.push_back(ph);
        } else if (ph->p_type == static_cast<uint32_t>(SegmentType::Dynamic)) {
            dyn_phdr = ph;
        }
    }
    if (loads.empty() || max_va <= min_va) {
        rep.status = NA_ELF_INVALID_BOUNDS;
        return rep;
    }
    const uint64_t span = static_cast<uint64_t>(max_va) - min_va;
    void* base_ptr = alloc_rw_memory(static_cast<size_t>(span));
    if (!base_ptr) {
        rep.status = NA_ELF_MEMORY_ERROR;
        return rep;
    }
    auto* base_bytes = static_cast<uint8_t*>(base_ptr);
    const uint64_t base_addr = reinterpret_cast<uintptr_t>(base_ptr);
    const uint64_t load_bias = base_addr - min_va;
    if (load_bias + max_va > UINT32_MAX) {
        rep.status = NA_ELF_MEMORY_ERROR;
        return rep;
    }
    for (const auto* ph : loads) {
        std::memcpy(base_bytes + (ph->p_vaddr - min_va), data + ph->p_offset, ph->p_filesz);
    }

    DynamicMeta32 dm;
    if (dyn_phdr && static_cast<uint64_t>(dyn_phdr->p_offset) + dyn_phdr->p_filesz <= len) {
        const size_t count = dyn_phdr->p_filesz / sizeof(Elf32Dyn);
        const auto* entries = reinterpret_cast<const Elf32Dyn*>(data + dyn_phdr->p_offset);
        for (size_t i = 0; i < count && entries[i].d_tag != 0; ++i) {
            switch (static_cast<DynTag>(entries[i].d_tag)) {
            case DynTag::StrTab: dm.strtab_vaddr = entries[i].d_val; break;
            case DynTag::StrSz: dm.strsz = entries[i].d_val; break;
            case DynTag::SymTab: dm.symtab_vaddr = entries[i].d_val; break;
            case DynTag::SymEnt: if (entries[i].d_val >= sizeof(Elf32Sym)) dm.syment = entries[i].d_val; break;
            case DynTag::Rel: dm.rel_vaddr = entries[i].d_val; break;
            case DynTag::RelSz: dm.relsz = entries[i].d_val; break;
            case DynTag::JmpRel: dm.jmprel_vaddr = entries[i].d_val; break;
            case DynTag::PltRelSz: dm.pltrelsz = entries[i].d_val; break;
            case DynTag::Hash: dm.hash_vaddr = entries[i].d_val; break;
            case DynTag::Init: dm.init_vaddr = entries[i].d_val; break;
            case DynTag::InitArray: dm.init_array_vaddr = entries[i].d_val; break;
            case DynTag::InitArraySz: dm.init_array_sz = entries[i].d_val; break;
            default: break;
            }
        }
    }
    const auto loaded_ptr = [&](uint32_t va) -> uint8_t* {
        if (va < min_va || va >= max_va) return nullptr;
        return base_bytes + (va - min_va);
    };
    const auto* syms = reinterpret_cast<const Elf32Sym*>(loaded_ptr(dm.symtab_vaddr));
    const char* strs = reinterpret_cast<const char*>(loaded_ptr(dm.strtab_vaddr));
    uint32_t sym_count = 0;
    if (auto* hash = loaded_ptr(dm.hash_vaddr)) {
        sym_count = reinterpret_cast<const uint32_t*>(hash)[1];
    } else if (dm.symtab_vaddr && dm.strtab_vaddr > dm.symtab_vaddr) {
        sym_count = (dm.strtab_vaddr - dm.symtab_vaddr) / dm.syment;
    }
    if (sym_count > 1'000'000) {
        rep.status = NA_ELF_INVALID_BOUNDS;
        return rep;
    }

    const auto resolve_sym = [&](uint32_t index) -> uint32_t {
        if (!syms || !strs || index >= sym_count) return 0;
        const auto& sym = syms[index];
        if (sym.st_shndx != 0) return static_cast<uint32_t>(load_bias + sym.st_value);
        if (sym.st_name >= dm.strsz) return 0;
        const auto resolved = na::bionic::resolve_symbol(strs + sym.st_name);
        if (std::getenv("NA_TRACE_NATIVE") && std::strcmp(strs + sym.st_name, "pthread_mutex_lock") == 0) {
            std::fprintf(stderr, "[na-native] resolve pthread_mutex_lock -> %p category=%u\n",
                         resolved.address, static_cast<unsigned>(resolved.category));
        }
        if (resolved.category == na::bionic::SymbolCategory::FallbackStub) {
            ++rep.stubbed_symbols;
            if (std::getenv("NA_TRACE_NATIVE")) {
                std::fprintf(stderr, "[na-native] unresolved ELF import: %s\n", strs + sym.st_name);
            }
        }
        else ++rep.bionic_symbols_resolved;
        return static_cast<uint32_t>(reinterpret_cast<uintptr_t>(resolved.address));
    };
    const auto apply_rel = [&](uint32_t rel_vaddr, uint32_t rel_bytes) -> bool {
        auto* raw = loaded_ptr(rel_vaddr);
        if (!raw || rel_bytes == 0) return rel_bytes == 0;
        if (rel_bytes % sizeof(Elf32Rel) != 0 || static_cast<uint64_t>(rel_vaddr) + rel_bytes > max_va) return false;
        const auto* rels = reinterpret_cast<const Elf32Rel*>(raw);
        const size_t count = rel_bytes / sizeof(Elf32Rel);
        for (size_t i = 0; i < count; ++i) {
            const auto& rel = rels[i];
            if (rel.r_offset < min_va || static_cast<uint64_t>(rel.r_offset) + sizeof(uint32_t) > max_va) return false;
            auto* slot = reinterpret_cast<uint32_t*>(loaded_ptr(rel.r_offset));
            const uint32_t addend = *slot;
            const uint32_t type = elf32_r_type(rel.r_info);
            const uint32_t symbol = elf32_r_sym(rel.r_info);
            const uint32_t sym_addr = type == static_cast<uint32_t>(RelocX86::Relative) ? 0 : resolve_sym(symbol);
            switch (static_cast<RelocX86>(type)) {
            case RelocX86::None:
            case RelocX86::Copy:
                continue;
            case RelocX86::Relative: *slot = static_cast<uint32_t>(load_bias + addend); break;
            case RelocX86::Abs32: *slot = sym_addr + addend; break;
            case RelocX86::Pc32: *slot = sym_addr + addend - static_cast<uint32_t>(load_bias + rel.r_offset); break;
            case RelocX86::GlobDat:
            case RelocX86::JumpSlot: *slot = sym_addr; break;
            default: return false;
            }
            ++rep.relocations_applied;
        }
        return true;
    };
    if ((dm.relsz && !apply_rel(dm.rel_vaddr, dm.relsz)) ||
        (dm.pltrelsz && !apply_rel(dm.jmprel_vaddr, dm.pltrelsz))) {
        rep.status = NA_ELF_RELOC_ERROR;
        return rep;
    }
    uint64_t onload = 0;
    if (syms && strs) {
        for (uint32_t i = 0; i < sym_count; ++i) {
            if (syms[i].st_shndx != 0 && syms[i].st_name < dm.strsz &&
                std::string_view(strs + syms[i].st_name) == "JNI_OnLoad") {
                onload = load_bias + syms[i].st_value;
                break;
            }
        }
    }
    for (const auto* ph : loads) {
        protect_segment(reinterpret_cast<void*>(load_bias + align_down(ph->p_vaddr)),
                        static_cast<size_t>(align_up(static_cast<uint64_t>(ph->p_vaddr) + ph->p_memsz) - align_down(ph->p_vaddr)),
                        ph->p_flags);
    }
    {
        std::lock_guard lock(g_modules_mu);
        rep.module_id = g_next_module_id++;
        g_modules[rep.module_id] = LoadedModuleRecord{
            .load_bias = load_bias,
            .mapped_base = base_addr,
            .mapped_size = span,
            .syms = syms,
            .syms_32 = true,
            .strs = strs,
            .sym_count = sym_count,
            .strsz = dm.strsz,
            .jni_onload_addr = onload,
        };
    }
    const auto run_x86_initializer = [&](uint32_t address, const char* source) {
        if (address == 0 || address == UINT32_MAX) return;
        const uint64_t runtime_address = address < load_bias ? load_bias + address : address;
        const uint64_t virtual_address = runtime_address - load_bias;
        bool executable = false;
        for (const auto* ph : loads) {
            if ((ph->p_flags & kPfX) != 0 && virtual_address >= ph->p_vaddr &&
                virtual_address < static_cast<uint64_t>(ph->p_vaddr) + ph->p_memsz) {
                executable = true;
                break;
            }
        }
        if (!executable) return;
        if (std::getenv("NA_TRACE_NATIVE")) {
            std::fprintf(stderr, "[na-native] ELF constructor %s at 0x%08x\n", source,
                         static_cast<uint32_t>(runtime_address));
        }
        call_elf_initializer(runtime_address);
    };
    run_x86_initializer(dm.init_vaddr, "DT_INIT");
    if (dm.init_array_sz != 0 && dm.init_array_sz % sizeof(uint32_t) == 0 &&
        dm.init_array_sz <= 1024 * 1024 && dm.init_array_vaddr >= min_va &&
        static_cast<uint64_t>(dm.init_array_vaddr) + dm.init_array_sz <= max_va) {
        const auto* initializers = reinterpret_cast<const uint32_t*>(loaded_ptr(dm.init_array_vaddr));
        for (uint32_t i = 0; i < dm.init_array_sz / sizeof(uint32_t); ++i) {
            run_x86_initializer(initializers[i], "DT_INIT_ARRAY");
        }
    }
    rep.status = NA_ELF_OK;
    rep.mapped_base = base_addr;
    rep.mapped_size = span;
    rep.has_jni_onload = onload != 0;
    rep.jni_onload_addr = onload;
    return rep;
}

// No Windows x86_64, `%fs` aponta para 0 (não mapeado), enquanto `%gs:0x1480` é o slot seguro
// `TEB.TlsSlots[0]` por thread. Reescreve `mov/xor/cmp/sub %fs:0x28, %reg` (9 bytes) para `%gs:0x1480`.
uint32_t patch_windows_fs_canary(uint8_t* code, size_t len) noexcept {
#if !defined(_WIN32)
    (void)code;
    (void)len;
    return 0;
#else
    uint32_t count = 0;
    if (len < 9) return 0;
    for (size_t i = 0; i + 9 <= len; ++i) {
        if (code[i] == 0x64 && (code[i + 1] == 0x48 || code[i + 1] == 0x4C) &&
            (code[i + 2] == 0x8B || code[i + 2] == 0x33 || code[i + 2] == 0x3B ||
             code[i + 2] == 0x2B) &&
            code[i + 4] == 0x25 && code[i + 5] == 0x28 && code[i + 6] == 0x00 &&
            code[i + 7] == 0x00 && code[i + 8] == 0x00) {
            code[i] = 0x65;     // %gs:
            code[i + 5] = 0x80; // 0x1480 (TEB.TlsSlots[0])
            code[i + 6] = 0x14;
            ++count;
            i += 8;
        }
    }
    return count;
#endif
}

NaElfInspectReport inspect_elf32(const uint8_t* data, size_t len) noexcept {
    NaElfInspectReport rep{};
    if (!data || len < sizeof(Elf32Ehdr)) {
        rep.status = NA_ELF_INVALID_BOUNDS;
        return rep;
    }
    const auto* eh = reinterpret_cast<const Elf32Ehdr*>(data);
    if (eh->e_phoff + static_cast<uint64_t>(eh->e_phnum) * eh->e_phentsize > len ||
        eh->e_phentsize < sizeof(Elf32Phdr)) {
        rep.status = NA_ELF_INVALID_BOUNDS;
        return rep;
    }

    uint32_t min_va = UINT32_MAX;
    uint32_t max_va = 0;
    std::vector<const Elf32Phdr*> loads;
    const Elf32Phdr* dyn_phdr = nullptr;
    for (uint16_t i = 0; i < eh->e_phnum; ++i) {
        const auto* ph = reinterpret_cast<const Elf32Phdr*>(
            data + eh->e_phoff + static_cast<size_t>(i) * eh->e_phentsize);
        const auto pt = static_cast<SegmentType>(ph->p_type);
        if (pt == SegmentType::Load) {
            if (ph->p_offset + ph->p_filesz > len || ph->p_memsz < ph->p_filesz) {
                rep.status = NA_ELF_INVALID_BOUNDS;
                return rep;
            }
            min_va = std::min(min_va, ph->p_vaddr & ~0xFFFu);
            max_va = std::max(max_va, (ph->p_vaddr + ph->p_memsz + 0xFFFu) & ~0xFFFu);
            loads.push_back(ph);
        } else if (pt == SegmentType::Dynamic) {
            dyn_phdr = ph;
        }
    }
    if (loads.empty() || max_va <= min_va) {
        rep.status = NA_ELF_INVALID_BOUNDS;
        return rep;
    }

    auto va_ptr32 = [&](uint32_t va, size_t* avail_out) -> const uint8_t* {
        for (const auto* ph : loads) {
            if (va >= ph->p_vaddr && va < ph->p_vaddr + ph->p_filesz) {
                const uint32_t delta = va - ph->p_vaddr;
                if (avail_out) *avail_out = static_cast<size_t>(ph->p_filesz - delta);
                return data + ph->p_offset + delta;
            }
        }
        if (avail_out) *avail_out = 0;
        return nullptr;
    };

    rep.status = NA_ELF_OK;
    rep.arch = map_machine(eh->e_machine);
    rep.elf_type = eh->e_type;
    rep.load_segment_count = static_cast<uint32_t>(loads.size());
    rep.virtual_span = static_cast<uint64_t>(max_va - min_va);

    uint32_t symtab_va = 0, strtab_va = 0, strsz = 0, hash_va = 0;
    uint32_t syment = sizeof(Elf32Sym);
    if (dyn_phdr && dyn_phdr->p_offset + dyn_phdr->p_filesz <= len) {
        const size_t cnt = dyn_phdr->p_filesz / sizeof(Elf32Dyn);
        const auto* entries = reinterpret_cast<const Elf32Dyn*>(data + dyn_phdr->p_offset);
        for (size_t i = 0; i < cnt && entries[i].d_tag != 0; ++i) {
            switch (static_cast<DynTag>(entries[i].d_tag)) {
            case DynTag::Needed: ++rep.needed_lib_count; break;
            case DynTag::StrTab: strtab_va = entries[i].d_val; break;
            case DynTag::StrSz: strsz = entries[i].d_val; break;
            case DynTag::SymTab: symtab_va = entries[i].d_val; break;
            case DynTag::SymEnt: if (entries[i].d_val >= sizeof(Elf32Sym)) syment = entries[i].d_val; break;
            case DynTag::Hash: hash_va = entries[i].d_val; break;
            default: break;
            }
        }
    }

    uint32_t sym_count = 0;
    if (hash_va != 0) {
        size_t avail = 0;
        if (const uint8_t* p = va_ptr32(hash_va, &avail); p && avail >= 8) {
            sym_count = reinterpret_cast<const uint32_t*>(p)[1];
        }
    } else if (symtab_va != 0 && strtab_va > symtab_va) {
        sym_count = (strtab_va - symtab_va) / syment;
    }
    rep.dynamic_symbol_count = sym_count;

    size_t sym_avail = 0, str_avail = 0;
    const uint8_t* sym_ptr = va_ptr32(symtab_va, &sym_avail);
    const char* str_ptr = reinterpret_cast<const char*>(va_ptr32(strtab_va, &str_avail));
    if (sym_ptr && str_ptr) {
        const size_t safe_syms = std::min<size_t>(sym_count, sym_avail / syment);
        const size_t str_limit = strsz > 0 ? std::min<size_t>(strsz, str_avail) : str_avail;
        for (size_t i = 0; i < safe_syms; ++i) {
            const auto* sym = reinterpret_cast<const Elf32Sym*>(sym_ptr + i * syment);
            if (sym->st_shndx == 0 || sym->st_name >= str_limit) continue;
            const std::string_view name(str_ptr + sym->st_name);
            if (name == "JNI_OnLoad") rep.has_jni_onload = 1;
            else if (name.rfind("Java_", 0) == 0) ++rep.jni_export_count;
        }
    }
    return rep;
}

} // namespace

extern "C" NaElfInspectReport na_native_inspect_elf(const uint8_t* data, size_t len) {
    NaElfInspectReport rep{};
    if (data && len >= 16 && data[0] == 0x7F && data[1] == 'E' && data[2] == 'L' && data[3] == 'F' &&
        data[4] == static_cast<uint8_t>(ElfClass::Elf32) &&
        data[5] == static_cast<uint8_t>(ElfDataEncoding::LittleEndian)) {
        return inspect_elf32(data, len);
    }
    const ParsedElf64 parsed = parse_elf64_headers(data, len);
    if (parsed.status != NA_ELF_OK) {
        rep.status = parsed.status;
        return rep;
    }

    rep.status = NA_ELF_OK;
    rep.arch = map_machine(parsed.ehdr->e_machine);
    rep.elf_type = parsed.ehdr->e_type;
    rep.load_segment_count = static_cast<uint32_t>(parsed.loads.size());
    rep.virtual_span = parsed.max_vaddr - parsed.min_vaddr;

    const DynamicMeta dm = parse_dynamic_raw(data, len, parsed.dynamic_phdr);
    rep.needed_lib_count = dm.needed_count;

    const uint32_t sym_count = estimate_sym_count(data, len, parsed, dm);
    rep.dynamic_symbol_count = sym_count;

    size_t sym_avail = 0;
    size_t str_avail = 0;
    const uint8_t* sym_ptr = vaddr_to_file_ptr(data, len, parsed.loads, dm.symtab_vaddr, &sym_avail);
    const char* str_ptr = reinterpret_cast<const char*>(
        vaddr_to_file_ptr(data, len, parsed.loads, dm.strtab_vaddr, &str_avail));

    if (sym_ptr && str_ptr) {
        const size_t safe_syms = std::min<size_t>(sym_count, sym_avail / dm.syment);
        const size_t str_limit = dm.strsz > 0 ? std::min<size_t>(dm.strsz, str_avail) : str_avail;
        for (size_t i = 0; i < safe_syms; ++i) {
            const auto* sym = reinterpret_cast<const Elf64Sym*>(sym_ptr + i * dm.syment);
            if (sym->st_shndx == 0 || sym->st_name >= str_limit) {
                continue;
            }
            const std::string_view name(str_ptr + sym->st_name);
            if (name == "JNI_OnLoad") {
                rep.has_jni_onload = 1;
            } else if (name.rfind("Java_", 0) == 0) {
                ++rep.jni_export_count;
            }
        }
    }

    return rep;
}

extern "C" NaElfLoadReport na_native_load_elf(const uint8_t* data, size_t len) {
    NaElfLoadReport rep{};
    if (data && len >= 16 && data[0] == 0x7F && data[1] == 'E' && data[2] == 'L' &&
        data[3] == 'F' && data[4] == static_cast<uint8_t>(ElfClass::Elf32)) {
        return load_elf32_x86(data, len);
    }
    const ParsedElf64 parsed = parse_elf64_headers(data, len);
    if (parsed.status != NA_ELF_OK) {
        rep.status = parsed.status;
        return rep;
    }
    const NaElfArch elf_arch = map_machine(parsed.ehdr->e_machine);
    if (elf_arch != NA_ELF_ARCH_X86_64 && elf_arch != NA_ELF_ARCH_AARCH64) {
        rep.status = NA_ELF_UNSUPPORTED_ARCH;
        return rep;
    }
    // AArch64 images are guest code on this host. This loader executes ELF
    // constructors and JNI exports as host function pointers, so only the
    // dedicated ARM64 guest runtime may load them.
    if (elf_arch == NA_ELF_ARCH_AARCH64) {
        rep.status = NA_ELF_UNSUPPORTED_ARCH;
        return rep;
    }
    const ElfMachine machine = static_cast<ElfMachine>(parsed.ehdr->e_machine);

    const uint64_t span = parsed.max_vaddr - parsed.min_vaddr;
    void* base_ptr = alloc_rw_memory(static_cast<size_t>(span));
    if (!base_ptr) {
        rep.status = NA_ELF_MEMORY_ERROR;
        return rep;
    }
    auto* base_bytes = static_cast<uint8_t*>(base_ptr);
    const uint64_t base_addr = reinterpret_cast<uint64_t>(base_ptr);
    const uint64_t load_bias = base_addr - parsed.min_vaddr;

    for (const auto* ph : parsed.loads) {
        const uint64_t dst_off = ph->p_vaddr - parsed.min_vaddr;
        if (dst_off + ph->p_filesz > span) {
            rep.status = NA_ELF_INVALID_BOUNDS;
            return rep;
        }
        std::memcpy(base_bytes + dst_off, data + ph->p_offset, static_cast<size_t>(ph->p_filesz));
    }

    const DynamicMeta dm = parse_dynamic_raw(data, len, parsed.dynamic_phdr);
    const uint32_t sym_count = estimate_sym_count(data, len, parsed, dm);
    const auto* syms = dm.symtab_vaddr
                           ? reinterpret_cast<const Elf64Sym*>(load_bias + dm.symtab_vaddr)
                           : nullptr;
    const char* strs = dm.strtab_vaddr
                           ? reinterpret_cast<const char*>(load_bias + dm.strtab_vaddr)
                           : nullptr;

    auto apply_rela_table = [&](uint64_t rela_vaddr, uint64_t rela_bytes) -> bool {
        if (rela_vaddr == 0 || rela_bytes == 0) {
            return true;
        }
        const auto* relas = reinterpret_cast<const Elf64Rela*>(load_bias + rela_vaddr);
        const size_t count = static_cast<size_t>(rela_bytes / sizeof(Elf64Rela));
        for (size_t i = 0; i < count; ++i) {
            const auto& r = relas[i];
            if (r.r_offset < parsed.min_vaddr || r.r_offset + 8 > parsed.max_vaddr) {
                return false;
            }
            auto* slot = reinterpret_cast<uint64_t*>(load_bias + r.r_offset);
            const UnifiedRelocKind rkind = classify_reloc(machine, elf64_r_type(r.r_info));
            const uint32_t rsym = elf64_r_sym(r.r_info);

            switch (rkind) {
            case UnifiedRelocKind::None:
            case UnifiedRelocKind::Copy:
            case UnifiedRelocKind::Unknown:
                break;
            case UnifiedRelocKind::Relative:
                *slot = load_bias + static_cast<uint64_t>(r.r_addend);
                ++rep.relocations_applied;
                break;
            case UnifiedRelocKind::SymbolSlot:
            case UnifiedRelocKind::SymbolAbs64: {
                uint64_t sym_addr = 0;
                if (syms && strs && rsym < sym_count) {
                    const auto& sym = syms[rsym];
                    if (sym.st_shndx != 0) {
                        sym_addr = load_bias + sym.st_value;
                    } else {
                        const char* sname = strs + sym.st_name;
                        const auto resolved = na::bionic::resolve_symbol(sname);
                        sym_addr = reinterpret_cast<uint64_t>(resolved.address);
                        if (resolved.category == na::bionic::SymbolCategory::FallbackStub) {
                            ++rep.stubbed_symbols;
                        } else {
                            ++rep.bionic_symbols_resolved;
                        }
                    }
                }
                if (rkind == UnifiedRelocKind::SymbolAbs64) {
                    *slot = sym_addr + static_cast<uint64_t>(r.r_addend);
                } else {
                    *slot = sym_addr;
                }
                ++rep.relocations_applied;
                break;
            }
            }
        }
        return true;
    };

    if (!apply_rela_table(dm.rela_vaddr, dm.relasz) ||
        !apply_rela_table(dm.jmprel_vaddr, dm.pltrelsz)) {
        rep.status = NA_ELF_RELOC_ERROR;
        return rep;
    }

    if (syms && strs) {
        for (uint32_t i = 0; i < sym_count; ++i) {
            const auto& sym = syms[i];
            if (sym.st_shndx == 0 || (dm.strsz > 0 && sym.st_name >= dm.strsz)) {
                continue;
            }
            if (std::string_view(strs + sym.st_name) == "JNI_OnLoad") {
                rep.has_jni_onload = 1;
                rep.jni_onload_addr = load_bias + sym.st_value;
                break;
            }
        }
    }

    for (const auto* ph : parsed.loads) {
        const uint64_t seg_start = align_down(ph->p_vaddr);
        const uint64_t seg_end = align_up(ph->p_vaddr + ph->p_memsz);
        if (elf_arch == NA_ELF_ARCH_X86_64) {
            if ((ph->p_flags & kPfX) != 0) {
                rep.fs_canary_patches += patch_windows_fs_canary(
                    base_bytes + (ph->p_vaddr - parsed.min_vaddr),
                    static_cast<size_t>(ph->p_filesz));
            }
            protect_segment(
                reinterpret_cast<void*>(load_bias + seg_start),
                static_cast<size_t>(seg_end - seg_start),
                ph->p_flags);
        }
    }

    {
        std::lock_guard lock(g_modules_mu);
        rep.module_id = g_next_module_id++;
        g_modules[rep.module_id] = LoadedModuleRecord{
            .load_bias = load_bias,
            .mapped_base = base_addr,
            .mapped_size = span,
            .syms = syms,
            .syms_32 = false,
            .strs = strs,
            .sym_count = sym_count,
            .strsz = dm.strsz,
            .jni_onload_addr = rep.jni_onload_addr,
        };
    }

    const auto run_x64_initializer = [&](uint64_t address, const char* source) {
        if (address == 0 || address == UINT64_MAX) return;
        const uint64_t runtime_address = address < load_bias ? load_bias + address : address;
        const uint64_t virtual_address = runtime_address - load_bias;
        bool executable = false;
        for (const auto* ph : parsed.loads) {
            if ((ph->p_flags & kPfX) != 0 && virtual_address >= ph->p_vaddr &&
                virtual_address < ph->p_vaddr + ph->p_memsz) {
                executable = true;
                break;
            }
        }
        if (!executable) return;
        if (std::getenv("NA_TRACE_NATIVE")) {
            std::fprintf(stderr, "[na-native] ELF constructor %s at 0x%llx\n", source,
                         static_cast<unsigned long long>(runtime_address));
        }
        call_elf_initializer(runtime_address);
    };
    run_x64_initializer(dm.init_vaddr, "DT_INIT");
    if (dm.init_array_sz != 0 && dm.init_array_sz % sizeof(uint64_t) == 0 &&
        dm.init_array_sz <= 1024 * 1024 && dm.init_array_vaddr >= parsed.min_vaddr &&
        dm.init_array_vaddr + dm.init_array_sz <= parsed.max_vaddr) {
        const auto* initializers = reinterpret_cast<const uint64_t*>(load_bias + dm.init_array_vaddr);
        for (uint64_t i = 0; i < dm.init_array_sz / sizeof(uint64_t); ++i) {
            run_x64_initializer(initializers[i], "DT_INIT_ARRAY");
        }
    }

    rep.status = NA_ELF_OK;
    rep.mapped_base = base_addr;
    rep.mapped_size = span;
    return rep;
}

extern "C" uint64_t na_native_find_export(uint32_t module_id, const char* symbol_name) {
    if (!symbol_name) return 0;
    LoadedModuleRecord rec;
    {
        std::lock_guard lock(g_modules_mu);
        auto it = g_modules.find(module_id);
        if (it == g_modules.end()) return 0;
        rec = it->second;
    }
    if (!rec.syms || !rec.strs) return 0;
    const std::string_view target(symbol_name);
    for (uint32_t i = 0; i < rec.sym_count; ++i) {
        uint16_t shndx = 0;
        uint32_t name_offset = 0;
        uint64_t value = 0;
        if (rec.syms_32) {
            const auto& sym = static_cast<const Elf32Sym*>(rec.syms)[i];
            shndx = sym.st_shndx;
            name_offset = sym.st_name;
            value = sym.st_value;
        } else {
            const auto& sym = static_cast<const Elf64Sym*>(rec.syms)[i];
            shndx = sym.st_shndx;
            name_offset = sym.st_name;
            value = sym.st_value;
        }
        if (shndx == 0 || (rec.strsz > 0 && name_offset >= rec.strsz)) {
            continue;
        }
        if (std::string_view(rec.strs + name_offset) == target) {
            return rec.load_bias + value;
        }
    }
    return 0;
}

extern "C" void na_native_register_library(uint32_t module_id, const char* library_name) {
    if (!library_name || library_name[0] == '\0') return;
    std::lock_guard lock(g_modules_mu);
    if (g_modules.contains(module_id)) {
        const auto name = library_basename(library_name);
        g_library_modules[name] = module_id;
        g_module_names[module_id] = name;
    }
}

extern "C" void na_native_trace_guest_address(uint64_t address) {
    std::lock_guard lock(g_modules_mu);
    for (const auto& [module_id, module] : g_modules) {
        if (address < module.mapped_base || address - module.mapped_base >= module.mapped_size) continue;
        const auto name = g_module_names.find(module_id);
        std::fprintf(stderr, "[na-native] guest address %p -> %s module=%u offset=0x%llx\n",
                     reinterpret_cast<void*>(static_cast<uintptr_t>(address)),
                     name == g_module_names.end() ? "<unregistered>" : name->second.c_str(), module_id,
                     static_cast<unsigned long long>(address - module.load_bias));
        return;
    }
}

extern "C" void* na_native_dlopen(const char* library_name) {
    const std::string name = library_basename(library_name);
    if (name.empty()) return nullptr;
    std::lock_guard lock(g_modules_mu);
    const auto it = g_library_modules.find(name);
    if (it == g_library_modules.end()) return nullptr;
    const uintptr_t opaque = (static_cast<uintptr_t>(it->second) << 4) | 1u;
    return reinterpret_cast<void*>(opaque);
}

extern "C" uint64_t na_native_dlsym(void* handle, const char* symbol_name) {
    if (!handle || !symbol_name) return 0;
    const uintptr_t opaque = reinterpret_cast<uintptr_t>(handle);
    if ((opaque & 0xFu) != 1u) return 0;
    const uint32_t module_id = static_cast<uint32_t>(opaque >> 4);
    return na_native_find_export(module_id, symbol_name);
}

extern "C" NaJniCallReport na_native_call_jni_onload(uint32_t module_id) {
    NaJniCallReport out{};
    const uint64_t fn = na_native_find_export(module_id, "JNI_OnLoad");
    if (fn == 0) {
        out.return_code = -1;
        return out;
    }
    na::jni::reset_counters();
    out.return_code = na::jni::invoke_jni_onload(fn);
    const auto c = na::jni::get_counters();
    out.classes_found = c.classes_found;
    out.fields_resolved = c.fields_resolved;
    out.methods_resolved = c.methods_resolved;
    out.natives_registered = c.natives_registered;
    out.direct_buffers_created = c.direct_buffers_created;
    return out;
}

extern "C" uint64_t na_native_smoke_test_libgdx(uint32_t module_id, int32_t size_bytes) {
    const uint64_t new_fn =
        na_native_find_export(module_id, "Java_com_badlogic_gdx_utils_BufferUtils_newDisposableByteBuffer");
    const uint64_t get_fn =
        na_native_find_export(module_id, "Java_com_badlogic_gdx_utils_BufferUtils_getBufferAddress");
    const uint64_t free_fn =
        na_native_find_export(module_id, "Java_com_badlogic_gdx_utils_BufferUtils_freeMemory");
    return na::jni::test_libgdx_direct_buffer(new_fn, get_fn, free_fn, size_bytes);
}
