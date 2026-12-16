#pragma once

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

/**
 * Informações estruturadas do núcleo nativo C++20 expostas via C ABI.
 */
typedef struct NaNativeInfo {
    uint32_t abi_version;
    NaHostOs host_os;
    NaHostArch host_arch;
    NaSubsystemState elf_loader_state;
    NaSubsystemState graphics_bridge_state;
    NaSubsystemState arm64_translator_state;
} NaNativeInfo;

/** Retorna metadados e estado dos subsistemas nativos C++20. */
NaNativeInfo na_native_get_info(void);

#ifdef __cplusplus
}
#endif
