#pragma once

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Informações básicas do runtime nativo C++20.
 * Essa ABI em C permite que os crates em Rust chamem o núcleo C++20
 * (futuro loader ELF, ponte Bionic/SysV, ANGLE/Vulkan e tradutor ARM64).
 */
typedef struct NaNativeInfo {
    uint32_t abi_version;
    const char* host_os;
    const char* host_arch;
    uint8_t elf_loader_ready;
    uint8_t graphics_bridge_ready;
    uint8_t arm64_translator_ready;
} NaNativeInfo;

/** Retorna metadados do núcleo nativo para diagnóstico e validação de FFI. */
NaNativeInfo na_native_get_info(void);

#ifdef __cplusplus
}
#endif
