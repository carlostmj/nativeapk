#include "na_assets.hpp"
#include "na_no_exceptions.hpp"

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_SYSV_ABI __attribute__((sysv_abi))
#else
#define NA_SYSV_ABI
#endif

namespace {

struct OpenAssetHandle {
    std::vector<uint8_t> data;
    size_t cursor = 0;
};

struct AssetRegistry {
    std::mutex mu;
    std::unordered_map<std::string, std::vector<uint8_t>> files;
};

AssetRegistry& registry() {
    static AssetRegistry r;
    return r;
}

std::string normalize_asset_path(std::string_view path) {
    std::string normalized(path);
    std::replace(normalized.begin(), normalized.end(), '\\', '/');
    if (const auto archive = normalized.find("!/"); archive != std::string::npos)
        normalized.erase(0, archive + 2);
    // Unity often resolves APK asset paths against Android's app data directory
    // before opening them through libc (for example .../assets/bin/Data/Managed).
    // The virtual filesystem stores the corresponding APK entry without that
    // device-specific prefix, so map the path back to its assets/ component.
    if (const auto assets = normalized.find("/assets/"); assets != std::string::npos)
        normalized.erase(0, assets + 1);
    while (!normalized.empty() && normalized.front() == '/') normalized.erase(0, 1);
    if (normalized.starts_with("assets/")) normalized.erase(0, 7);
    return normalized;
}

void* impl_open_asset(const char* filename) noexcept {
    if (!filename) return nullptr;
    try {
        auto& reg = registry();
        std::lock_guard lock(reg.mu);
        auto it = reg.files.find(filename);
        if (it == reg.files.end()) {
            return nullptr;
        }
        return new OpenAssetHandle{it->second, 0};
    } catch (...) {
        return nullptr;
    }
}

int32_t impl_read_asset(void* handle, void* buf, size_t count) noexcept {
    if (!handle || !buf) return -1;
    auto* a = static_cast<OpenAssetHandle*>(handle);
    const size_t avail = a->data.size() > a->cursor ? (a->data.size() - a->cursor) : 0;
    const size_t to_read = std::min(avail, count);
    if (to_read > 0) {
        std::memcpy(buf, a->data.data() + a->cursor, to_read);
        a->cursor += to_read;
    }
    return static_cast<int32_t>(to_read);
}

int64_t impl_seek_asset(void* handle, int64_t offset, int whence) noexcept {
    if (!handle) return -1;
    auto* a = static_cast<OpenAssetHandle*>(handle);
    int64_t base = 0;
    switch (static_cast<na::assets::AssetSeekOrigin>(whence)) {
    case na::assets::AssetSeekOrigin::Set: base = 0; break;
    case na::assets::AssetSeekOrigin::Cur: base = static_cast<int64_t>(a->cursor); break;
    case na::assets::AssetSeekOrigin::End: base = static_cast<int64_t>(a->data.size()); break;
    default: return -1;
    }
    const int64_t target = base + offset;
    if (target < 0 || static_cast<size_t>(target) > a->data.size()) return -1;
    a->cursor = static_cast<size_t>(target);
    return target;
}

int64_t impl_get_length(void* handle) noexcept {
    if (!handle) return 0;
    return static_cast<int64_t>(static_cast<OpenAssetHandle*>(handle)->data.size());
}

const void* impl_get_buffer(void* handle) noexcept {
    if (!handle) return nullptr;
    return static_cast<OpenAssetHandle*>(handle)->data.data();
}

void impl_close_asset(void* handle) noexcept {
    delete static_cast<OpenAssetHandle*>(handle);
}

// --- Trampolins SysV AMD64 ---

NA_SYSV_ABI void* shim_asset_manager_open(void*, const char* filename, int) {
    void* asset = impl_open_asset(filename);
    if (std::getenv("NA_TRACE_NATIVE")) {
        std::fprintf(stderr, "[na-assets] AAssetManager_open %s -> %s\n",
                     filename ? filename : "<null>", asset ? "found" : "missing");
    }
    return asset;
}
NA_SYSV_ABI int32_t shim_asset_read(void* a, void* buf, size_t count) {
    return impl_read_asset(a, buf, count);
}
NA_SYSV_ABI int64_t shim_asset_seek(void* a, int64_t off, int whence) {
    return impl_seek_asset(a, off, whence);
}
NA_SYSV_ABI int64_t shim_asset_get_length(void* a) { return impl_get_length(a); }
NA_SYSV_ABI const void* shim_asset_get_buffer(void* a) { return impl_get_buffer(a); }
NA_SYSV_ABI void shim_asset_close(void* a) { impl_close_asset(a); }
NA_SYSV_ABI void* shim_asset_open_dir(void*, const char* path) {
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-assets] AAssetManager_openDir %s -> missing\n", path ? path : "<null>");
    return nullptr;
}
NA_SYSV_ABI const char* shim_asset_dir_next(void*) { return nullptr; }
NA_SYSV_ABI void shim_asset_dir_close(void*) {}

struct AssetSym {
    const char* name;
    void* addr;
};

const AssetSym kAssetSyms[] = {
    {"AAssetManager_open", reinterpret_cast<void*>(&shim_asset_manager_open)},
    {"AAsset_read", reinterpret_cast<void*>(&shim_asset_read)},
    {"AAsset_seek", reinterpret_cast<void*>(&shim_asset_seek)},
    {"AAsset_seek64", reinterpret_cast<void*>(&shim_asset_seek)},
    {"AAsset_getLength", reinterpret_cast<void*>(&shim_asset_get_length)},
    {"AAsset_getLength64", reinterpret_cast<void*>(&shim_asset_get_length)},
    {"AAsset_getBuffer", reinterpret_cast<void*>(&shim_asset_get_buffer)},
    {"AAsset_close", reinterpret_cast<void*>(&shim_asset_close)},
    {"AAssetManager_openDir", reinterpret_cast<void*>(&shim_asset_open_dir)},
    {"AAssetDir_getNextFileName", reinterpret_cast<void*>(&shim_asset_dir_next)},
    {"AAssetDir_close", reinterpret_cast<void*>(&shim_asset_dir_close)},
};

} // namespace

namespace na::assets {

void register_asset(const char* path, const uint8_t* data, size_t len) noexcept {
    if (!path || !data) return;
    try {
        auto& reg = registry();
        std::lock_guard lock(reg.mu);
        reg.files[normalize_asset_path(path)] = std::vector<uint8_t>(data, data + len);
    } catch (...) {
    }
}

void clear_assets() noexcept {
    try {
        auto& reg = registry();
        std::lock_guard lock(reg.mu);
        reg.files.clear();
    } catch (...) {
    }
}

uint32_t asset_count() noexcept {
    try {
        auto& reg = registry();
        std::lock_guard lock(reg.mu);
        return static_cast<uint32_t>(reg.files.size());
    } catch (...) {
        return 0;
    }
}

bool copy_asset(const char* path, std::vector<uint8_t>& bytes) noexcept {
    if (!path) return false;
    try {
        const auto normalized = normalize_asset_path(path);

        auto& reg = registry();
        std::lock_guard lock(reg.mu);
        auto it = reg.files.find(normalized);
        if (it == reg.files.end()) return false;
        bytes = it->second;
        return true;
    } catch (...) {
        return false;
    }
}

void* resolve_asset_symbol(const char* name) noexcept {
    if (!name) return nullptr;
    const std::string_view sv(name);
    for (const auto& e : kAssetSyms) {
        if (sv == e.name) {
            return e.addr;
        }
    }
    return nullptr;
}

} // namespace na::assets
