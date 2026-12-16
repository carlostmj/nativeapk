#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum NaHostOs {
    NA_HOST_OS_UNKNOWN = 0,
    NA_HOST_OS_WINDOWS = 1,
    NA_HOST_OS_LINUX = 2,
} NaHostOs;

typedef enum NaHostArch {
    NA_HOST_ARCH_UNKNOWN = 0,
    NA_HOST_ARCH_X86_64 = 1,
    NA_HOST_ARCH_AARCH64 = 2,
} NaHostArch;

typedef enum NaSubsystemState {
    NA_SUBSYSTEM_UNIMPLEMENTED = 0,
    NA_SUBSYSTEM_EXPERIMENTAL = 1,
    NA_SUBSYSTEM_READY = 2,
} NaSubsystemState;

typedef enum NaElfStatus {
    NA_ELF_OK = 0,
    NA_ELF_INVALID_MAGIC = 1,
    NA_ELF_UNSUPPORTED_CLASS = 2,
    NA_ELF_UNSUPPORTED_ARCH = 3,
    NA_ELF_INVALID_BOUNDS = 4,
    NA_ELF_MEMORY_ERROR = 5,
    NA_ELF_RELOC_ERROR = 6,
} NaElfStatus;

typedef enum NaElfArch {
    NA_ELF_ARCH_UNKNOWN = 0,
    NA_ELF_ARCH_X86_64 = 1,
    NA_ELF_ARCH_AARCH64 = 2,
    NA_ELF_ARCH_X86 = 3,
    NA_ELF_ARCH_ARM = 4,
} NaElfArch;

typedef struct NaNativeInfo {
    uint32_t abi_version;
    NaHostOs host_os;
    NaHostArch host_arch;
    NaSubsystemState elf_loader_state;
    NaSubsystemState graphics_bridge_state;
    NaSubsystemState arm64_translator_state;
} NaNativeInfo;

typedef struct NaElfInspectReport {
    NaElfStatus status;
    NaElfArch arch;
    uint16_t elf_type;
    uint32_t load_segment_count;
    uint64_t virtual_span;
    uint32_t dynamic_symbol_count;
    uint32_t needed_lib_count;
    uint32_t jni_export_count;
    uint8_t has_jni_onload;
} NaElfInspectReport;

typedef struct NaElfLoadReport {
    NaElfStatus status;
    uint64_t mapped_base;
    uint64_t mapped_size;
    uint32_t relocations_applied;
    uint32_t bionic_symbols_resolved;
    uint32_t stubbed_symbols;
    uint8_t has_jni_onload;
    uint64_t jni_onload_addr;
} NaElfLoadReport;

/** Retorna metadados e estado dos subsistemas nativos C++20. */
NaNativeInfo na_native_get_info(void);

/** Inspeciona um binário ELF64 em memória sem mapeá-lo como executável. */
NaElfInspectReport na_native_inspect_elf(const uint8_t* data, size_t len);

/** Mapeia segmentos PT_LOAD de um ELF64 x86_64 em memória, aplica relocações e resolve Bionic. */
NaElfLoadReport na_native_load_elf(const uint8_t* data, size_t len);

#ifdef __cplusplus
}
#endif
