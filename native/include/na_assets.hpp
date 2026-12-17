#pragma once

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace na::assets {

enum class AssetSeekOrigin : int {
    Set = 0,
    Cur = 1,
    End = 2,
};

/** Registra um arquivo de `assets/` do APK no gerenciador de assets em memória. */
void register_asset(const char* path, const uint8_t* data, size_t len) noexcept;

/** Limpa os assets registrados (útil entre sessões/testes). */
void clear_assets() noexcept;

/** Retorna quantos assets estão carregados em memória. */
uint32_t asset_count() noexcept;

/** Copies an APK asset by path, accepting Android and archive path prefixes. */
bool copy_asset(const char* path, std::vector<uint8_t>& bytes) noexcept;

/** Resolve símbolos NDK `AAssetManager_*` e `AAsset_*` (ABI SysV AMD64). */
void* resolve_asset_symbol(const char* name) noexcept;

} // namespace na::assets
