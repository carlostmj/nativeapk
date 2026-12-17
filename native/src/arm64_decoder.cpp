#include "na_arm64.hpp"
#include "na_assets.hpp"
#include "na_elf_types.hpp"
#include "na_gles.hpp"
#include "na_native.h"

#include <algorithm>
#include <array>
#include <chrono>
#include <cstdlib>
#include <cstdio>
#include <functional>
#include <cstring>
#include <memory>
#include <mutex>
#include <sstream>
#include <iomanip>
#include <string>
#include <string_view>
#include <unordered_set>
#include <unordered_map>
#include <vector>

#ifdef NA_HAS_DYNARMIC
#include <dynarmic/interface/A64/a64.h>
#include <dynarmic/interface/A64/config.h>
#include <dynarmic/interface/exclusive_monitor.h>
#endif

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_SYSV_ABI __attribute__((sysv_abi))
#else
#define NA_SYSV_ABI
#endif

namespace na::arm64 {

namespace {

constexpr uint64_t kImageBaseVa = 0x400000ULL;
constexpr uint64_t kHeapBaseVa = 0x2000'0000ULL;
constexpr size_t kHeapSize = 1024 * 1024;
constexpr uint64_t kStackBaseVa = 0x3000'0000ULL;
constexpr size_t kStackSize = 128 * 1024;
constexpr uint64_t kTrampolineBaseVa = 0x7FFF'0000ULL;
constexpr uint64_t kLibcGuestHandle = 0x7FFE'0000ULL;
constexpr uint64_t kReturnAddressVa = 0x7FFE'FFF0ULL;
constexpr uint64_t kUnityGuestPageMapVa = 0x4000'0000ULL;
constexpr size_t kMaxGuestHeapSize = 512 * 1024 * 1024;

struct Arm64GuestEnv;
#ifdef NA_HAS_DYNARMIC
uint64_t exec_dynarmic(Arm64GuestEnv& env, Arm64CpuState& cpu, uint64_t instruction_budget);
#endif

struct Arm64GuestRegion {
    uint64_t base_va = 0;
    uint8_t* data = nullptr;
    size_t size = 0;
};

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

uint64_t apply_extend(uint64_t val, uint8_t option, uint8_t shift, bool is_64bit) noexcept {
    uint64_t ext = val;
    switch (option & 0x7) {
    case 0: ext = static_cast<uint8_t>(val); break; // UXTB
    case 1: ext = static_cast<uint16_t>(val); break; // UXTH
    case 2: ext = static_cast<uint32_t>(val); break; // UXTW
    case 3: ext = val; break; // UXTX
    case 4: ext = static_cast<uint64_t>(static_cast<int64_t>(static_cast<int8_t>(val))); break; // SXTB
    case 5: ext = static_cast<uint64_t>(static_cast<int64_t>(static_cast<int16_t>(val))); break; // SXTH
    case 6: ext = static_cast<uint64_t>(static_cast<int64_t>(static_cast<int32_t>(val))); break; // SXTW
    case 7: ext = val; break; // SXTX
    }
    return ((ext << (shift & 0x7)) & mask_width(is_64bit));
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

struct Arm64GuestEnv {
    struct JniMethodInfo {
        std::string class_name;
        std::string name;
        std::string signature;
    };
    uint8_t* image = nullptr;
    size_t image_size = 0;
    uint64_t base_va = kImageBaseVa;
    std::vector<uint8_t> heap;
    size_t heap_bump = 16;
    std::vector<uint8_t> stack;
    std::array<uint32_t, 4096> unity_heap_page_map{};
    bool unity_heap_registered = false;
    std::vector<std::string> trampolines;
    std::vector<Arm64GuestRegion> regions;
    std::vector<std::pair<uint64_t, uint64_t>> executable_ranges;
    uint64_t return_va = 0;
    std::unordered_map<uint64_t, void*> host_handles;
    std::unordered_map<uint64_t, std::string> jni_classes;
    std::unordered_map<std::string, uint64_t> jni_class_handles;
    std::unordered_map<uint64_t, JniMethodInfo> jni_methods;
    std::unordered_map<uint64_t, uint64_t> jni_ref_objects;
    std::unordered_map<uint64_t, std::string> jni_object_classes;
    std::unordered_map<uint64_t, std::string> jni_string_values;
    std::unordered_map<uint64_t, uint64_t> jni_static_objects;
    std::unordered_map<std::string, uint64_t> registered_natives;
    std::unordered_map<std::string, uint64_t> guest_library_handles;
    std::unordered_map<std::string, uint64_t> guest_exports;
    std::unordered_set<std::string> external_calls_seen;
    std::unordered_set<uint64_t> pthread_once_completed;
    std::unordered_map<uint64_t, uint64_t> pthread_specific;
    std::unordered_map<uint64_t, std::string> locale_handles;
    std::unordered_map<uint64_t, uint64_t> jni_object_refs;
    uint64_t current_locale = 0;
    std::string current_module;
    uint64_t guest_java_vm = 0;
    uint64_t guest_jni_env = 0;
    uint64_t tpidr_el0 = 0;
    uint64_t next_host_handle = 0x5000'0000ULL;

    Arm64GuestEnv(uint8_t* img, size_t sz, uint64_t base)
        : image(img), image_size(sz), base_va(base), heap(kHeapSize, 0), stack(kStackSize, 0) {
        tpidr_el0 = guest_alloc(4096);
        // Bionic stores the stack-protector guard at TPIDR_EL0 + 0x28 on AArch64.
        write_mem(tpidr_el0 + 0x28, sizeof(uint64_t), 0x6a09e667f3bcc909ULL);
    }

    void* translate_ptr(uint64_t va, size_t len = 1) noexcept {
        for (const auto& region : regions) {
            if (va >= region.base_va && len <= region.size &&
                va - region.base_va <= region.size - len) {
                return region.data + (va - region.base_va);
            }
        }
        if (va >= base_va && va + len <= base_va + image_size) {
            return image + (va - base_va);
        }
        if (va >= kHeapBaseVa && va + len <= kHeapBaseVa + heap.size()) {
            return heap.data() + (va - kHeapBaseVa);
        }
        if (va >= kStackBaseVa && va + len <= kStackBaseVa + stack.size()) {
            return stack.data() + (va - kStackBaseVa);
        }
        if (va >= kUnityGuestPageMapVa &&
            va + len <= kUnityGuestPageMapVa + sizeof(unity_heap_page_map)) {
            return reinterpret_cast<uint8_t*>(unity_heap_page_map.data()) +
                (va - kUnityGuestPageMapVa);
        }
        return nullptr;
    }

    bool is_executable(uint64_t va) const noexcept {
        return std::any_of(executable_ranges.begin(), executable_ranges.end(),
            [va](const auto& range) { return va >= range.first && va < range.second; });
    }

    const char* translate_cstr(uint64_t va) noexcept {
        if (const void* p = translate_ptr(va, 1)) {
            return static_cast<const char*>(p);
        }
        return nullptr;
    }

    bool read_mem(uint64_t va, size_t sz, uint64_t& out) noexcept {
        if (sz == 0 || sz > 8) return false;
        if (const void* p = translate_ptr(va, sz)) {
            out = 0;
            std::memcpy(&out, p, sz);
            return true;
        }
        return false;
    }

    bool write_mem(uint64_t va, size_t sz, uint64_t val) noexcept {
        if (sz == 0 || sz > 8) return false;
        if (void* p = translate_ptr(va, sz)) {
            if (p >= image && p < image + image_size) {
                // Permite escrita em .data/.got dentro da imagem carregada.
            }
            std::memcpy(p, &val, sz);
            return true;
        }
        return false;
    }

    uint64_t guest_alloc(size_t bytes) noexcept {
        if (bytes > kMaxGuestHeapSize || heap_bump > kMaxGuestHeapSize - bytes) {
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-arm64-alloc-failed] module=%s bytes=%llu bump=%llu limit=%llu\n",
                    current_module.c_str(), static_cast<unsigned long long>(bytes),
                    static_cast<unsigned long long>(heap_bump),
                    static_cast<unsigned long long>(kMaxGuestHeapSize));
            return 0;
        }
        const size_t aligned = (bytes + 15) & ~size_t(15);
        if (aligned > kMaxGuestHeapSize - heap_bump) {
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-arm64-alloc-failed] module=%s bytes=%llu aligned=%llu bump=%llu limit=%llu\n",
                    current_module.c_str(), static_cast<unsigned long long>(bytes),
                    static_cast<unsigned long long>(aligned), static_cast<unsigned long long>(heap_bump),
                    static_cast<unsigned long long>(kMaxGuestHeapSize));
            return 0;
        }
        const size_t required = heap_bump + aligned;
        if (required > heap.size()) {
            const size_t grown = std::min(kMaxGuestHeapSize,
                std::max(required, heap.size() > kMaxGuestHeapSize / 2
                    ? kMaxGuestHeapSize : heap.size() * 2));
            heap.resize(grown, 0);
        }
        const uint64_t addr = kHeapBaseVa + heap_bump;
        heap_bump = required;
        return addr;
    }

    uint64_t jni_ref_for_object(uint64_t object_id, const std::string& class_name = {}) noexcept {
        if (object_id == 0) return 0;
        if (const auto it = jni_object_refs.find(object_id); it != jni_object_refs.end()) {
            if (!class_name.empty()) jni_object_classes[object_id] = class_name;
            return it->second;
        }
        const uint64_t object = guest_alloc(64);
        const uint64_t local_ref_slot = guest_alloc(8);
        if (!object || !local_ref_slot) return 0;
        // The Android JNI local reference is an indirect handle to its guest object.
        // Keep a stable per-Dalvik-object slot across native calls.
        write_mem(object, sizeof(object_id), object_id);
        write_mem(object + 8, sizeof(uint64_t), 1);
        write_mem(local_ref_slot, sizeof(object), object);
        jni_object_refs.emplace(object_id, local_ref_slot);
        jni_ref_objects.emplace(local_ref_slot, object_id);
        if (!class_name.empty()) jni_object_classes[object_id] = class_name;
        return local_ref_slot;
    }

    uint64_t jni_class_ref_for_name(const std::string& name) noexcept {
        if (const auto it = jni_class_handles.find(name); it != jni_class_handles.end())
            return it->second;
        const uint64_t handle = guest_alloc(name.size() + 1);
        if (!handle) return 0;
        if (void* dst = translate_ptr(handle, name.size() + 1))
            std::memcpy(dst, name.c_str(), name.size() + 1);
        jni_classes[handle] = name;
        jni_class_handles[name] = handle;
        return handle;
    }

    template <typename FnPtr>
    FnPtr sysv_proc(void* raw) noexcept {
        return reinterpret_cast<FnPtr>(reinterpret_cast<uintptr_t>(raw));
    }

    void dispatch_extern(const std::string& sym, Arm64CpuState& cpu) noexcept {
        ++cpu.extern_calls;
        if (std::getenv("NA_TRACE_NATIVE") && external_calls_seen.insert(current_module + "\t" + sym).second)
            std::fprintf(stderr, "[na-arm64-extern] %s %s\n", current_module.c_str(), sym.c_str());

        auto read_u64 = [&](uint64_t address, uint64_t& value) {
            return read_mem(address, sizeof(value), value);
        };
        auto read_guest_string = [&](uint64_t address) -> std::string {
            std::string value;
            value.reserve(64);
            for (size_t i = 0; i < 4096; ++i) {
                uint64_t byte = 0;
                if (!read_mem(address + i, 1, byte)) return {};
                if (byte == 0) return value;
                value.push_back(static_cast<char>(byte));
            }
            return {};
        };
        auto guest_now = [&]() {
            return std::chrono::duration_cast<std::chrono::nanoseconds>(
                std::chrono::system_clock::now().time_since_epoch()).count();
        };
        auto write_timespec = [&](uint64_t address, int64_t nanoseconds) {
            const int64_t sec = nanoseconds / 1'000'000'000;
            const int64_t nsec = nanoseconds % 1'000'000'000;
            return write_mem(address, sizeof(sec), static_cast<uint64_t>(sec)) &&
                   write_mem(address + sizeof(sec), sizeof(nsec), static_cast<uint64_t>(nsec));
        };
        if (sym == "malloc" || sym == "calloc") {
            const size_t size = sym == "calloc"
                ? (cpu.x[0] && cpu.x[1] > SIZE_MAX / cpu.x[0]
                    ? SIZE_MAX : static_cast<size_t>(cpu.x[0] * cpu.x[1]))
                : static_cast<size_t>(cpu.x[0]);
            const uint64_t ptr = guest_alloc(size ? size : 16);
            if (ptr && sym == "calloc") {
                if (void* dst = translate_ptr(ptr, size)) std::memset(dst, 0, size);
            }
            cpu.x[0] = ptr;
            return;
        }
        if (sym == "free") return;
        if (sym == "realloc") {
            const size_t size = static_cast<size_t>(cpu.x[1]);
            const uint64_t ptr = guest_alloc(size ? size : 16);
            if (ptr && cpu.x[0] && size) {
                if (void* dst = translate_ptr(ptr, size)) {
                    if (const void* src = translate_ptr(cpu.x[0], size)) std::memcpy(dst, src, size);
                }
            }
            cpu.x[0] = ptr;
            return;
        }
        if (sym == "memcpy" || sym == "__memcpy_chk" || sym == "memmove") {
            const size_t n = static_cast<size_t>(cpu.x[2]);
            if (void* dst = translate_ptr(cpu.x[0], n)) {
                if (const void* src = translate_ptr(cpu.x[1], n)) {
                    if (sym == "memmove") std::memmove(dst, src, n);
                    else std::memcpy(dst, src, n);
                }
            }
            return;
        }
        if (sym == "memset") {
            const uint64_t dst_va = cpu.x[0];
            const size_t n = static_cast<size_t>(cpu.x[2]);
            if (void* dst = translate_ptr(dst_va, n)) std::memset(dst, static_cast<int>(cpu.x[1]), n);
            cpu.x[0] = dst_va;
            return;
        }
        if (sym == "memcmp") {
            const size_t n = static_cast<size_t>(cpu.x[2]);
            const void* lhs = translate_ptr(cpu.x[0], n);
            const void* rhs = translate_ptr(cpu.x[1], n);
            cpu.x[0] = lhs && rhs ? static_cast<uint64_t>(static_cast<int64_t>(std::memcmp(lhs, rhs, n))) : 0;
            return;
        }
        if (sym == "strlen") {
            cpu.x[0] = read_guest_string(cpu.x[0]).size();
            return;
        }
        if (sym == "strcmp" || sym == "strncmp") {
            const std::string lhs = read_guest_string(cpu.x[0]);
            std::string rhs = read_guest_string(cpu.x[1]);
            if (sym == "strncmp") rhs.resize(std::min(rhs.size(), static_cast<size_t>(cpu.x[2])));
            std::string left = lhs;
            if (sym == "strncmp") left.resize(std::min(left.size(), static_cast<size_t>(cpu.x[2])));
            const int cmp = left.compare(rhs);
            cpu.x[0] = static_cast<uint64_t>(static_cast<int64_t>((cmp > 0) - (cmp < 0)));
            return;
        }
        if (sym == "strcpy" || sym == "strncpy") {
            const std::string src = read_guest_string(cpu.x[1]);
            const size_t n = sym == "strncpy" ? static_cast<size_t>(cpu.x[2]) : src.size() + 1;
            if (void* dst = translate_ptr(cpu.x[0], n)) {
                const size_t copied = std::min(src.size(), n);
                std::memcpy(dst, src.data(), copied);
                if (n > copied) std::memset(static_cast<uint8_t*>(dst) + copied, 0, n - copied);
            }
            return;
        }
        if (sym == "clock_gettime") {
            const bool ok = write_timespec(cpu.x[1], guest_now());
            cpu.x[0] = ok ? 0 : static_cast<uint64_t>(-14);
            return;
        }
        if (sym == "vsnprintf") {
            const uint64_t dst_va = cpu.x[0];
            const size_t capacity = static_cast<size_t>(std::min<uint64_t>(cpu.x[1], 1024 * 1024));
            if (capacity) {
                if (void* dst = translate_ptr(dst_va, capacity)) static_cast<char*>(dst)[0] = '\0';
            }
            cpu.x[0] = 0;
            return;
        }
        if (sym == "snprintf") {
            const uint64_t dst_va = cpu.x[0];
            const size_t capacity = static_cast<size_t>(std::min<uint64_t>(cpu.x[1], 1024 * 1024));
            const std::string format = read_guest_string(cpu.x[2]);
            std::string result;
            size_t arg_index = 3;
            auto next_arg = [&]() { return arg_index < 8 ? cpu.x[arg_index++] : uint64_t{0}; };
            for (size_t i = 0; i < format.size(); ++i) {
                if (format[i] != '%' || i + 1 >= format.size()) {
                    result.push_back(format[i]);
                    continue;
                }
                ++i;
                if (format[i] == '%') { result.push_back('%'); continue; }
                while (i < format.size() && std::string_view("-+ #0.123456789lzhtj").find(format[i]) != std::string_view::npos) ++i;
                if (i >= format.size()) break;
                const char spec = format[i];
                const uint64_t arg = next_arg();
                if (spec == 's') result += read_guest_string(arg);
                else if (spec == 'c') result.push_back(static_cast<char>(arg));
                else if (spec == 'd' || spec == 'i') result += std::to_string(static_cast<int64_t>(arg));
                else if (spec == 'u') result += std::to_string(arg);
                else if (spec == 'x' || spec == 'X' || spec == 'p') {
                    std::ostringstream value;
                    if (spec == 'p') value << "0x";
                    value << std::hex << (spec == 'X' ? std::uppercase : std::nouppercase) << arg;
                    result += value.str();
                } else {
                    result.push_back('%');
                    result.push_back(spec);
                }
            }
            if (capacity) {
                if (void* dst = translate_ptr(dst_va, capacity)) {
                    const size_t copied = std::min(result.size(), capacity - 1);
                    std::memcpy(dst, result.data(), copied);
                    static_cast<char*>(dst)[copied] = '\0';
                }
            }
            cpu.x[0] = result.size();
            return;
        }
        if (sym == "dlopen") {
            std::string name = read_guest_string(cpu.x[0]);
            const size_t slash = name.find_last_of("/\\");
            if (slash != std::string::npos) name.erase(0, slash + 1);
            const auto found = guest_library_handles.find(name);
            cpu.x[0] = found != guest_library_handles.end() ? found->second
                : (name == "libc.so" ? kLibcGuestHandle : 0);
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-dlopen] name=%s result=0x%llx flags=0x%llx\n",
                    name.c_str(), static_cast<unsigned long long>(cpu.x[0]),
                    static_cast<unsigned long long>(cpu.x[1]));
            return;
        }
        if (sym == "dlsym") {
            const uint64_t handle = cpu.x[0];
            const std::string name = read_guest_string(cpu.x[1]);
            const auto found = guest_exports.find(name);
            if (found != guest_exports.end()) {
                cpu.x[0] = found->second;
            } else if (cpu.x[0] == kLibcGuestHandle) {
                size_t index = 0;
                while (index < trampolines.size() && trampolines[index] != name) ++index;
                if (index == trampolines.size()) trampolines.push_back(name);
                cpu.x[0] = kTrampolineBaseVa + static_cast<uint64_t>(index) * 8ULL;
            } else {
                cpu.x[0] = 0;
            }
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-dlsym] name=%s handle=0x%llx result=0x%llx\n",
                    name.c_str(), static_cast<unsigned long long>(handle),
                    static_cast<unsigned long long>(cpu.x[0]));
            return;
        }
        if (sym == "dlerror") { cpu.x[0] = 0; return; }
        if (sym == "dlclose") { cpu.x[0] = 0; return; }
        if (sym == "getauxval") {
            const uint64_t type = cpu.x[0];
            switch (cpu.x[0]) {
            case 6: cpu.x[0] = 4096; break; // AT_PAGESZ
            case 16: cpu.x[0] = 0xFF; break; // baseline ARM64 FP/ASIMD + crypto/CRC capabilities
            case 26: cpu.x[0] = 0; break; // AT_HWCAP2
            case 23: cpu.x[0] = 0; break; // AT_SECURE
            default: cpu.x[0] = 0; break;
            }
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-getauxval] type=%llu value=0x%llx\n",
                    static_cast<unsigned long long>(type),
                    static_cast<unsigned long long>(cpu.x[0]));
            return;
        }
        if (sym == "__system_property_get") {
            const std::string name = read_guest_string(cpu.x[0]);
            std::string value;
            if (name == "ro.product.cpu.abi") value = "arm64-v8a";
            else if (name == "ro.product.cpu.abilist") value = "arm64-v8a,armeabi-v7a";
            else if (name == "ro.build.version.sdk") value = "35";
            else if (name == "ro.hardware") value = "nativeapk";
            const uint64_t dst_va = cpu.x[1];
            if (void* dst = translate_ptr(dst_va, value.size() + 1)) {
                std::memcpy(dst, value.c_str(), value.size() + 1);
                cpu.x[0] = value.size();
            } else {
                cpu.x[0] = 0;
            }
            return;
        }
        if (sym == "syscall") {
            const uint64_t number = cpu.x[0];
            if (number == 113) { // AArch64 __NR_clock_gettime
                cpu.x[0] = write_timespec(cpu.x[2], guest_now()) ? 0 : static_cast<uint64_t>(-14);
            } else if (number == 222) { // __NR_mmap
                const uint64_t address = guest_alloc(static_cast<size_t>(cpu.x[1]));
                cpu.x[0] = address ? address : static_cast<uint64_t>(-12);
            } else if (number == 226 || number == 215 || number == 233 || number == 124 ||
                       number == 172 || number == 178 || number == 98) {
                cpu.x[0] = number == 172 ? 1000 : number == 178 ? 1 : 0;
            } else {
                cpu.x[0] = static_cast<uint64_t>(-38); // -ENOSYS
            }
            return;
        }
        if (sym == "pthread_mutexattr_init" || sym == "pthread_mutexattr_settype" ||
            sym == "pthread_mutexattr_destroy" || sym == "pthread_mutex_init" ||
            sym == "pthread_mutex_lock" || sym == "pthread_mutex_unlock" ||
            sym == "pthread_rwlock_init" || sym == "pthread_condattr_init" ||
            sym == "pthread_condattr_setclock" || sym == "pthread_condattr_destroy" ||
            sym == "pthread_cond_init") {
            cpu.x[0] = 0;
            return;
        }
        if (sym == "pthread_once") {
            const uint64_t once = cpu.x[0];
            const uint64_t init = cpu.x[1];
            if (pthread_once_completed.insert(once).second && init) {
#ifdef NA_HAS_DYNARMIC
                Arm64CpuState nested{};
                nested.pc = init;
                exec_dynarmic(*this, nested, 1'000'000);
#endif
            }
            cpu.x[0] = 0;
            return;
        }
        if (sym == "pthread_key_create") {
            const uint64_t key_out = cpu.x[0];
            const uint32_t key = static_cast<uint32_t>(next_host_handle++);
            const bool wrote = write_mem(key_out, sizeof(key), key);
            cpu.x[0] = wrote ? 0 : static_cast<uint64_t>(-14);
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-pthread-tls] key_create out=0x%llx key=%u result=%lld\n",
                    static_cast<unsigned long long>(key_out), key,
                    static_cast<long long>(cpu.x[0]));
            return;
        }
        if (sym == "pthread_setspecific") {
            const uint64_t key = cpu.x[0], value = cpu.x[1];
            pthread_specific[cpu.x[0]] = cpu.x[1];
            cpu.x[0] = 0;
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-pthread-tls] set key=%llu value=0x%llx\n",
                    static_cast<unsigned long long>(key), static_cast<unsigned long long>(value));
            return;
        }
        if (sym == "pthread_getspecific") {
            const uint64_t key = cpu.x[0];
            const auto it = pthread_specific.find(key);
            cpu.x[0] = it == pthread_specific.end() ? 0 : it->second;
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-pthread-tls] get key=%llu value=0x%llx known=%d\n",
                    static_cast<unsigned long long>(key),
                    static_cast<unsigned long long>(cpu.x[0]), it != pthread_specific.end());
            return;
        }
        if (sym == "pthread_key_delete") {
            pthread_specific.erase(cpu.x[0]);
            cpu.x[0] = 0;
            return;
        }
        if (sym == "newlocale") {
            const std::string name = read_guest_string(cpu.x[1]);
            const uint64_t locale = guest_alloc(256);
            if (locale) {
                locale_handles[locale] = name.empty() ? "C" : name;
                if (cpu.x[2] && locale_handles.contains(cpu.x[2]))
                    locale_handles[locale] = locale_handles[cpu.x[2]];
            }
            cpu.x[0] = locale;
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-arm64-locale] newlocale name=%s ptr=0x%llx\n",
                    name.empty() ? "C" : name.c_str(), static_cast<unsigned long long>(locale));
            return;
        }
        if (sym == "duplocale") {
            const auto it = locale_handles.find(cpu.x[0]);
            const uint64_t copy = guest_alloc(256);
            if (copy && it != locale_handles.end()) locale_handles[copy] = it->second;
            cpu.x[0] = copy;
            return;
        }
        if (sym == "freelocale") {
            locale_handles.erase(cpu.x[0]);
            if (cpu.x[0] == current_locale) current_locale = 0;
            return;
        }
        if (sym == "uselocale") {
            const uint64_t requested = cpu.x[0];
            const uint64_t previous = current_locale;
            if (requested && locale_handles.contains(requested)) current_locale = requested;
            cpu.x[0] = previous;
            return;
        }
        if (sym == "strcoll" || sym == "strcmp") {
            const std::string lhs = read_guest_string(cpu.x[0]);
            const std::string rhs = read_guest_string(cpu.x[1]);
            cpu.x[0] = static_cast<uint64_t>(static_cast<int64_t>(lhs.compare(rhs)));
            return;
        }
        if (sym == "pthread_self") { cpu.x[0] = 1; return; }
        if (sym == "__cxa_atexit") { cpu.x[0] = 0; return; }
        if (sym == "__android_log_vprint") { cpu.x[0] = 0; return; }
        if (sym == "__jni_GetVersion") { cpu.x[0] = 0x00010006; return; }
        if (sym == "__jni_FindClass") {
            const std::string name = read_guest_string(cpu.x[1]);
            cpu.x[0] = jni_class_ref_for_name(name);
            return;
        }
        if (sym == "__jni_GetJavaVM") {
            cpu.x[0] = write_mem(cpu.x[1], sizeof(uint64_t), guest_java_vm) ? 0 : static_cast<uint64_t>(-1);
            return;
        }
        if (sym == "__vm_GetEnv") {
            cpu.x[0] = write_mem(cpu.x[1], sizeof(uint64_t), guest_jni_env) ? 0 : static_cast<uint64_t>(-1);
            return;
        }
        if (sym == "__vm_AttachCurrentThread" || sym == "__vm_AttachCurrentThreadAsDaemon") {
            cpu.x[0] = write_mem(cpu.x[1], sizeof(uint64_t), guest_jni_env) ? 0 : static_cast<uint64_t>(-1);
            return;
        }
        if (sym == "__jni_RegisterNatives") {
            const auto class_it = jni_classes.find(cpu.x[1]);
            if (class_it == jni_classes.end() || cpu.x[3] > 4096) { cpu.x[0] = static_cast<uint64_t>(-1); return; }
            const std::string& class_name = class_it->second;
            for (uint64_t i = 0; i < cpu.x[3]; ++i) {
                const uint64_t row = cpu.x[2] + i * 24;
                uint64_t name_ptr = 0, sig_ptr = 0, function = 0;
                if (!read_u64(row, name_ptr) || !read_u64(row + 8, sig_ptr) || !read_u64(row + 16, function)) {
                    cpu.x[0] = static_cast<uint64_t>(-1);
                    return;
                }
                const std::string method = read_guest_string(name_ptr);
                const std::string signature = read_guest_string(sig_ptr);
                if (method.empty() || signature.empty() || function == 0) {
                    cpu.x[0] = static_cast<uint64_t>(-1);
                    return;
                }
                registered_natives[class_name + "->" + method + signature] = function;
            }
            cpu.x[0] = 0;
            return;
        }
        if (sym == "__jni_NewGlobalRef") { cpu.x[0] = cpu.x[1]; return; }
        if (sym == "__jni_DeleteGlobalRef" || sym == "__jni_DeleteLocalRef" ||
            sym == "__jni_ExceptionClear" || sym == "__jni_UnregisterNatives") {
            cpu.x[0] = 0;
            return;
        }
        if (sym == "__jni_ExceptionCheck") { cpu.x[0] = 0; return; }
        if (sym == "__jni_ExceptionOccurred") { cpu.x[0] = 0; return; }
        if (sym == "__jni_GetMethodID" || sym == "__jni_GetStaticMethodID" ||
            sym == "__jni_GetStaticFieldID") {
            const uint64_t id = next_host_handle++;
            const auto cls = jni_classes.find(cpu.x[1]);
            jni_methods[id] = JniMethodInfo{
                cls == jni_classes.end() ? "java/lang/Object" : cls->second,
                read_guest_string(cpu.x[2]), read_guest_string(cpu.x[3])};
            cpu.x[0] = id;
            return;
        }
        if (sym == "__jni_GetStaticObjectField") {
            const auto field = jni_methods.find(cpu.x[2]);
            if (field == jni_methods.end()) { cpu.x[0] = 0; return; }
            if (const auto value = jni_static_objects.find(cpu.x[2]); value != jni_static_objects.end()) {
                cpu.x[0] = value->second;
                return;
            }
            const std::string& sig = field->second.signature;
            if (sig.size() < 3 || sig[0] != 'L' || sig.back() != ';') {
                cpu.x[0] = 0;
                return;
            }
            const std::string class_name = sig.substr(1, sig.size() - 2);
            const uint64_t id = next_host_handle++;
            if (class_name == "java/lang/String") jni_string_values[id] = "";
            const uint64_t ref = jni_ref_for_object(id, class_name);
            jni_static_objects[cpu.x[2]] = ref;
            cpu.x[0] = ref;
            return;
        }
        if (sym == "__jni_CallStaticVoidMethodV") {
            if (const auto method = jni_methods.find(cpu.x[2]);
                method != jni_methods.end() && std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-jni-static-void] %s->%s%s\n",
                    method->second.class_name.c_str(), method->second.name.c_str(),
                    method->second.signature.c_str());
            cpu.x[0] = 0;
            return;
        }
        if (sym == "__jni_PushLocalFrame") { cpu.x[0] = 0; return; }
        if (sym == "__jni_PopLocalFrame") { cpu.x[0] = cpu.x[1]; return; }
        if (sym == "__jni_NewLocalRef") { cpu.x[0] = cpu.x[1]; return; }
        if (sym == "__jni_DeleteLocalRef") { cpu.x[0] = 0; return; }
        if (sym == "__jni_GetObjectClass") {
            const auto ref = jni_ref_objects.find(cpu.x[1]);
            const auto cls = ref == jni_ref_objects.end() ? jni_object_classes.end()
                                                           : jni_object_classes.find(ref->second);
            cpu.x[0] = jni_class_ref_for_name(cls == jni_object_classes.end()
                ? "java/lang/Object" : cls->second);
            return;
        }
        if (sym == "__jni_NewObjectV") {
            const auto cls = jni_classes.find(cpu.x[1]);
            const std::string class_name = cls == jni_classes.end() ? "java/lang/Object" : cls->second;
            cpu.x[0] = jni_ref_for_object(next_host_handle++, class_name);
            return;
        }
        if (sym == "__jni_CallObjectMethodV") {
            const auto method = jni_methods.find(cpu.x[2]);
            if (method == jni_methods.end()) { cpu.x[0] = 0; return; }
            if (method->second.name == "getApplicationContext" ||
                method->second.name == "getBaseContext") { cpu.x[0] = cpu.x[1]; return; }
            const size_t close = method->second.signature.find(')');
            const std::string result = close == std::string::npos ? "V"
                : method->second.signature.substr(close + 1);
            if (result.size() < 3 || result[0] != 'L' || result.back() != ';') {
                cpu.x[0] = 0;
                return;
            }
            const std::string result_class = result.substr(1, result.size() - 2);
            const uint64_t id = next_host_handle++;
            if (result_class == "java/lang/String")
                jni_string_values[id] = method->second.name == "getPackageName"
                    ? "com.kiloo.subwaysurf" : "";
            cpu.x[0] = jni_ref_for_object(id, result_class);
            return;
        }
        if (sym == "__jni_NewStringUTF") {
            const std::string value = read_guest_string(cpu.x[1]);
            const uint64_t handle = guest_alloc(value.size() + 1);
            if (handle) {
                if (void* dst = translate_ptr(handle, value.size() + 1))
                    std::memcpy(dst, value.c_str(), value.size() + 1);
            }
            cpu.x[0] = handle;
            return;
        }
        if (sym == "__jni_GetStringUTFChars") {
            const auto ref = jni_ref_objects.find(cpu.x[1]);
            if (ref == jni_ref_objects.end()) { cpu.x[0] = cpu.x[1]; return; }
            const auto value = jni_string_values.find(ref->second);
            if (value == jni_string_values.end()) { cpu.x[0] = 0; return; }
            const uint64_t chars = guest_alloc(value->second.size() + 1);
            if (chars) {
                if (void* dst = translate_ptr(chars, value->second.size() + 1))
                    std::memcpy(dst, value->second.c_str(), value->second.size() + 1);
            }
            cpu.x[0] = chars;
            return;
        }
        if (sym == "__jni_GetStringUTFLength") {
            const std::string value = read_guest_string(cpu.x[1]);
            cpu.x[0] = value.size();
            return;
        }
        if (sym == "__jni_ReleaseStringUTFChars" || sym == "__jni_ReleaseStringChars") {
            cpu.x[0] = 0;
            return;
        }

        if (sym == "malloc" || sym == "calloc") {
            const size_t sz = (sym == "calloc") ? static_cast<size_t>(cpu.x[0] * cpu.x[1])
                                                : static_cast<size_t>(cpu.x[0]);
            const uint64_t ptr = guest_alloc(sz > 0 ? sz : 16);
            if (ptr != 0 && sym == "calloc") {
                if (void* hp = translate_ptr(ptr, sz)) std::memset(hp, 0, sz);
            }
            cpu.x[0] = ptr;
            return;
        }
        if (sym == "free") {
            return;
        }
        if (sym == "memcpy" || sym == "__memcpy_chk" || sym == "memmove") {
            const size_t n = static_cast<size_t>(cpu.x[2]);
            void* dst = translate_ptr(cpu.x[0], n);
            const void* src = translate_ptr(cpu.x[1], n);
            if (dst && src && n > 0) std::memmove(dst, src, n);
            return;
        }
        if (sym == "memset") {
            const size_t n = static_cast<size_t>(cpu.x[2]);
            void* dst = translate_ptr(cpu.x[0], n);
            if (dst && n > 0) std::memset(dst, static_cast<int>(cpu.x[1]), n);
            return;
        }
        if (sym == "strlen") {
            const char* s = translate_cstr(cpu.x[0]);
            cpu.x[0] = s ? std::strlen(s) : 0;
            return;
        }
        if (sym == "strcmp") {
            const char* a = translate_cstr(cpu.x[0]);
            const char* b = translate_cstr(cpu.x[1]);
            cpu.x[0] = (a && b) ? static_cast<uint64_t>(static_cast<int64_t>(std::strcmp(a, b))) : 0;
            return;
        }
        if (sym == "AAssetManager_open") {
            using Fn = NA_SYSV_ABI void* (*)(void*, const char*, int);
            if (void* raw = na::assets::resolve_asset_symbol("AAssetManager_open")) {
                const char* fname = translate_cstr(cpu.x[1]);
                void* handle = sysv_proc<Fn>(raw)(nullptr, fname, static_cast<int>(cpu.x[2]));
                if (!handle) {
                    cpu.x[0] = 0;
                    return;
                }
                const uint64_t tok = ++next_host_handle;
                host_handles[tok] = handle;
                cpu.x[0] = tok;
                return;
            }
            cpu.x[0] = 0;
            return;
        }
        if (sym == "AAsset_read") {
            using Fn = NA_SYSV_ABI int32_t (*)(void*, void*, size_t);
            auto it = host_handles.find(cpu.x[0]);
            void* raw = na::assets::resolve_asset_symbol("AAsset_read");
            const size_t count = static_cast<size_t>(cpu.x[2]);
            void* dst = translate_ptr(cpu.x[1], count);
            if (it != host_handles.end() && raw && dst) {
                const int32_t n = sysv_proc<Fn>(raw)(it->second, dst, count);
                cpu.x[0] = static_cast<uint64_t>(static_cast<int64_t>(n));
                return;
            }
            cpu.x[0] = static_cast<uint64_t>(-1);
            return;
        }
        if (sym == "AAsset_getLength" || sym == "AAsset_getLength64") {
            using Fn = NA_SYSV_ABI int64_t (*)(void*);
            auto it = host_handles.find(cpu.x[0]);
            void* raw = na::assets::resolve_asset_symbol("AAsset_getLength");
            if (it != host_handles.end() && raw) {
                cpu.x[0] = static_cast<uint64_t>(sysv_proc<Fn>(raw)(it->second));
                return;
            }
            cpu.x[0] = 0;
            return;
        }
        if (sym == "AAsset_close") {
            using Fn = NA_SYSV_ABI void (*)(void*);
            auto it = host_handles.find(cpu.x[0]);
            void* raw = na::assets::resolve_asset_symbol("AAsset_close");
            if (it != host_handles.end() && raw) {
                sysv_proc<Fn>(raw)(it->second);
                host_handles.erase(it);
            }
            cpu.x[0] = 0;
            return;
        }
        if (sym == "glClearColor") {
            auto f32 = [](uint64_t bits) noexcept {
                float f = 0.0f;
                const uint32_t u = static_cast<uint32_t>(bits);
                std::memcpy(&f, &u, sizeof(f));
                return f;
            };
            na::gles::host_gl_clear_color(f32(cpu.v[0]), f32(cpu.v[1]), f32(cpu.v[2]), f32(cpu.v[3]));
            cpu.x[0] = 0;
            return;
        }
        if (sym == "glClear") {
            na::gles::host_gl_clear(static_cast<uint32_t>(cpu.x[0]));
            cpu.x[0] = 0;
            return;
        }
        if (sym == "glViewport") {
            na::gles::host_gl_viewport(static_cast<int32_t>(cpu.x[0]), static_cast<int32_t>(cpu.x[1]),
                                       static_cast<int32_t>(cpu.x[2]), static_cast<int32_t>(cpu.x[3]));
            cpu.x[0] = 0;
            return;
        }
        if (sym == "glEnable") {
            na::gles::host_gl_enable(static_cast<uint32_t>(cpu.x[0]));
            cpu.x[0] = 0;
            return;
        }
        if (sym == "glDisable") {
            na::gles::host_gl_disable(static_cast<uint32_t>(cpu.x[0]));
            cpu.x[0] = 0;
            return;
        }
        if (sym == "glBlendFunc") {
            na::gles::host_gl_blend_func(static_cast<uint32_t>(cpu.x[0]), static_cast<uint32_t>(cpu.x[1]));
            cpu.x[0] = 0;
            return;
        }
        if (sym == "glGetError") {
            cpu.x[0] = 0;
            return;
        }
        if (sym == "__android_log_write" || sym == "__android_log_print") {
            const char* tag = translate_cstr(cpu.x[1]);
            const char* msg = translate_cstr(cpu.x[2]);
            std::fprintf(stderr, "[ARM64/AndroidLog/%llu][%s] %s\n",
                         static_cast<unsigned long long>(cpu.x[0]),
                         tag ? tag : "?", msg ? msg : "");
            cpu.x[0] = 0;
            return;
        }

        cpu.x[0] = 0;
    }
};

#ifdef NA_HAS_DYNARMIC
struct DynarmicCallbacks final : Dynarmic::A64::UserCallbacks {
    Arm64GuestEnv& env;
    Dynarmic::A64::Jit* jit = nullptr;
    uint64_t ticks = 0;
    uint64_t tick_budget = 10'000'000;
    uint32_t extern_calls = 0;
    uint32_t exclusive_debug_count = 0;
    uint32_t invalid_read_debug_count = 0;
    uint64_t stop_address = 0;
    int stop_reason = 0;
    uint64_t resume_address = 0;
    static constexpr uint32_t kReturnSvc = 0xFFFF;
    static constexpr uint32_t kRetInsn = 0xD65F03C0;

    explicit DynarmicCallbacks(Arm64GuestEnv& e, uint64_t budget = 10'000'000)
        : env(e), tick_budget(budget) {}
    std::optional<uint32_t> MemoryReadCode(uint64_t va) override {
        if (va >= kTrampolineBaseVa && va < kTrampolineBaseVa + env.trampolines.size() * 8ULL) {
            const uint64_t offset = va - kTrampolineBaseVa;
            const uint32_t slot = static_cast<uint32_t>(offset / 8);
            if ((offset & 4) != 0) return kRetInsn;
            return 0xD4000001U | ((slot + 1) << 5); // SVC #id, followed by RET
        }
        if (va == (env.return_va ? env.return_va : env.base_va + env.image_size))
            return 0xD4000001U | (kReturnSvc << 5);
        if (!env.is_executable(va)) {
            stop_address = va;
            stop_reason = 1;
            return std::nullopt;
        }
        uint64_t word = 0;
        if (!env.read_mem(va, 4, word)) {
            stop_address = va;
            stop_reason = 1;
            return std::nullopt;
        }
        return static_cast<uint32_t>(word);
    }
    uint8_t MemoryRead8(uint64_t a) override { uint64_t v=0; env.read_mem(a,1,v); return static_cast<uint8_t>(v); }
    uint16_t MemoryRead16(uint64_t a) override { uint64_t v=0; env.read_mem(a,2,v); return static_cast<uint16_t>(v); }
    uint32_t MemoryRead32(uint64_t a) override { uint64_t v=0; env.read_mem(a,4,v); return static_cast<uint32_t>(v); }
    uint64_t MemoryRead64(uint64_t a) override {
        uint64_t v=0;
        if (!env.unity_heap_registered && jit) {
            const uint64_t allocator = jit->GetRegister(0);
            const uint64_t candidate = jit->GetRegister(1);
            uint64_t page_root = 0, page_value = 0, vtable = 0, lookup_method = 0;
            const bool valid_allocator = allocator >= env.base_va && allocator < env.base_va + env.image_size &&
                env.read_mem(allocator, 8, vtable) && env.read_mem(vtable + 0x20, 8, lookup_method) &&
                env.is_executable(lookup_method);
            if (valid_allocator && candidate >= kHeapBaseVa &&
                candidate < kHeapBaseVa + env.heap.size() && std::getenv("NA_TRACE_NATIVE") &&
                jit->GetPC() >= lookup_method && jit->GetPC() <= lookup_method + 0x20) {
                env.read_mem(allocator + 0x40, 8, page_root);
                std::fprintf(stderr,
                    "[na-unity-pagemap-probe] pc=0x%llx read=0x%llx allocator=0x%llx candidate=0x%llx root=0x%llx heap=%llu\n",
                    static_cast<unsigned long long>(jit->GetPC()), static_cast<unsigned long long>(a),
                    static_cast<unsigned long long>(allocator), static_cast<unsigned long long>(candidate),
                    static_cast<unsigned long long>(page_root),
                    static_cast<unsigned long long>(env.heap.size()));
            }
            if (valid_allocator && candidate >= kHeapBaseVa &&
                candidate < kHeapBaseVa + env.heap.size() && a == allocator + 0x40 &&
                env.read_mem(a, 8, page_root)) {
                const uint64_t first_chunk = (kHeapBaseVa >> 28) & 0xFFF;
                const uint64_t last_heap_byte = kHeapBaseVa + env.heap.size() - 1;
                const uint64_t last_chunk = (last_heap_byte >> 28) & 0xFFF;
                uint64_t table_va = page_root;
                if (table_va == 0) {
                    env.unity_heap_page_map.fill(0xFFFF'FFFFU);
                    table_va = kUnityGuestPageMapVa;
                    if (!env.write_mem(a, 8, table_va)) table_va = 0;
                }
                bool mapped = table_va != 0;
                for (uint64_t chunk = first_chunk; mapped && chunk <= last_chunk; ++chunk) {
                    const uint64_t entry_va = table_va + chunk * sizeof(uint32_t);
                    mapped = env.write_mem(entry_va, sizeof(uint32_t), 0);
                    env.read_mem(entry_va, sizeof(uint32_t), page_value);
                }
                if (mapped) {
                    env.unity_heap_registered = true;
                    if (std::getenv("NA_TRACE_NATIVE"))
                        std::fprintf(stderr,
                            "[na-unity-heap] allocator=0x%llx old_table=0x%llx table=0x%llx chunks=%llu-%llu entry=%llu bytes=%llu\n",
                            static_cast<unsigned long long>(allocator),
                            static_cast<unsigned long long>(page_root),
                            static_cast<unsigned long long>(table_va),
                            static_cast<unsigned long long>(first_chunk),
                            static_cast<unsigned long long>(last_chunk),
                            static_cast<unsigned long long>(page_value),
                            static_cast<unsigned long long>(env.heap.size()));
                }
            }
        }
        if (!env.read_mem(a,8,v) && a < 0x10000 && invalid_read_debug_count < 32 &&
            std::getenv("NA_TRACE_NATIVE")) {
            ++invalid_read_debug_count;
            const uint64_t pc = jit ? jit->GetPC() : 0;
            uint64_t instruction = 0;
            env.read_mem(pc, 4, instruction);
            uint64_t allocator = 0, vtable = 0, allocator_method = 0, page_root = 0, heap_entry = 0;
            const uint64_t context = jit ? jit->GetRegister(20) : 0;
            const uint64_t heap_pointer = jit ? jit->GetRegister(24) : 0;
            env.read_mem(context + 0x180, 8, allocator);
            env.read_mem(allocator, 8, vtable);
            env.read_mem(vtable + 0x20, 8, allocator_method);
            env.read_mem(allocator + 0x40, 8, page_root);
            if (page_root) env.read_mem(page_root + (((heap_pointer >> 28) & 0xFFF) * 4), 4, heap_entry);
            char register_dump[1024]{};
            size_t written = 0;
            for (uint32_t reg = 0; reg < 29 && written < sizeof(register_dump); ++reg) {
                const int count = std::snprintf(register_dump + written,
                    sizeof(register_dump) - written, " x%u=0x%llx", reg,
                    static_cast<unsigned long long>(jit ? jit->GetRegister(reg) : 0));
                if (count <= 0) break;
                written += static_cast<size_t>(count);
            }
            std::fprintf(stderr, "[na-arm64-invalid-read] module=%s pc=0x%llx insn=0x%08llx addr=0x%llx allocator=0x%llx vtable=0x%llx alloc_method=0x%llx page_root=0x%llx heap_entry=0x%llx heap_ptr=0x%llx lr=0x%llx%s\n",
                env.current_module.c_str(), static_cast<unsigned long long>(pc),
                static_cast<unsigned long long>(instruction),
                static_cast<unsigned long long>(a),
                static_cast<unsigned long long>(allocator),
                static_cast<unsigned long long>(vtable),
                static_cast<unsigned long long>(allocator_method),
                static_cast<unsigned long long>(page_root),
                static_cast<unsigned long long>(heap_entry),
                static_cast<unsigned long long>(heap_pointer),
                static_cast<unsigned long long>(jit ? jit->GetRegister(30) : 0),
                register_dump);
        }
        return v;
    }
    Dynarmic::A64::Vector MemoryRead128(uint64_t a) override {
        Dynarmic::A64::Vector v{}; if (const void* p=env.translate_ptr(a,16)) std::memcpy(v.data(),p,16); return v;
    }
    void MemoryWrite8(uint64_t a,uint8_t v) override { env.write_mem(a,1,v); }
    void MemoryWrite16(uint64_t a,uint16_t v) override { env.write_mem(a,2,v); }
    void MemoryWrite32(uint64_t a,uint32_t v) override { env.write_mem(a,4,v); }
    void MemoryWrite64(uint64_t a,uint64_t v) override { env.write_mem(a,8,v); }
    void MemoryWrite128(uint64_t a,Dynarmic::A64::Vector v) override {
        if (void* p=env.translate_ptr(a,16)) std::memcpy(p,v.data(),16);
    }
    bool MemoryWriteExclusive8(uint64_t a,uint8_t value,uint8_t expected) override {
        uint64_t current=0;
        return env.read_mem(a,1,current) && static_cast<uint8_t>(current)==expected &&
               env.write_mem(a,1,value);
    }
    bool MemoryWriteExclusive16(uint64_t a,uint16_t value,uint16_t expected) override {
        uint64_t current=0;
        return env.read_mem(a,2,current) && static_cast<uint16_t>(current)==expected &&
               env.write_mem(a,2,value);
    }
    bool MemoryWriteExclusive32(uint64_t a,uint32_t value,uint32_t expected) override {
        uint64_t current=0;
        return env.read_mem(a,4,current) && static_cast<uint32_t>(current)==expected &&
               env.write_mem(a,4,value);
    }
    bool MemoryWriteExclusive64(uint64_t a,uint64_t value,uint64_t expected) override {
        uint64_t current=0;
        const bool readable=env.read_mem(a,8,current);
        const bool equal=readable && current==expected;
        const bool written=equal && env.write_mem(a,8,value);
        if (!written && env.current_module == "Dalvik->ARM64 JNI" && exclusive_debug_count < 16 &&
            std::getenv("NA_TRACE_NATIVE")) {
            ++exclusive_debug_count;
            std::fprintf(stderr, "[na-arm64-exclusive] module=%s pc=0x%llx addr=0x%llx expected=0x%llx current=0x%llx readable=%d x0=0x%llx x1=0x%llx x19=0x%llx x20=0x%llx x21=0x%llx x22=0x%llx\n",
                env.current_module.c_str(), static_cast<unsigned long long>(jit ? jit->GetPC() : 0),
                static_cast<unsigned long long>(a),
                static_cast<unsigned long long>(expected), static_cast<unsigned long long>(current), readable,
                static_cast<unsigned long long>(jit ? jit->GetRegister(0) : 0),
                static_cast<unsigned long long>(jit ? jit->GetRegister(1) : 0),
                static_cast<unsigned long long>(jit ? jit->GetRegister(19) : 0),
                static_cast<unsigned long long>(jit ? jit->GetRegister(20) : 0),
                static_cast<unsigned long long>(jit ? jit->GetRegister(21) : 0),
                static_cast<unsigned long long>(jit ? jit->GetRegister(22) : 0));
        }
        return written;
    }
    bool MemoryWriteExclusive128(uint64_t a,Dynarmic::A64::Vector value,
                                 Dynarmic::A64::Vector expected) override {
        void* raw=env.translate_ptr(a,16);
        if (!raw) return false;
        Dynarmic::A64::Vector current{};
        std::memcpy(current.data(),raw,16);
        if (current!=expected) return false;
        std::memcpy(raw,value.data(),16);
        return true;
    }
    void InterpreterFallback(uint64_t pc, size_t) override {
        stop_address = pc;
        stop_reason = 2;
        if (jit) jit->HaltExecution(Dynarmic::HaltReason::MemoryAbort);
    }
    void CallSVC(uint32_t swi) override {
        if (!jit) return;
        if (swi == kReturnSvc) { jit->HaltExecution(); return; }
        if (swi == 0 || swi > env.trampolines.size()) { jit->HaltExecution(Dynarmic::HaltReason::MemoryAbort); return; }
        ++extern_calls;
        Arm64CpuState cpu{};
        const auto regs = jit->GetRegisters();
        std::copy(regs.begin(), regs.end(), cpu.x.begin());
        cpu.sp = jit->GetSP();
        if (env.trampolines[swi - 1].rfind("__jni_Unimplemented_", 0) == 0 && std::getenv("NA_TRACE_NATIVE")) {
            std::string method_detail;
            if (swi - 1 == 142) {
                const auto method = env.jni_methods.find(cpu.x[2]);
                if (method != env.jni_methods.end())
                    method_detail = " class=" + method->second.class_name + " method=" +
                        method->second.name + method->second.signature;
            }
            std::fprintf(stderr, "[na-jni-missing] %s return=0x%llx x0=0x%llx x1=0x%llx x2=0x%llx x3=0x%llx\n",
                (env.trampolines[swi - 1] + method_detail).c_str(), static_cast<unsigned long long>(cpu.x[30]),
                static_cast<unsigned long long>(cpu.x[0]), static_cast<unsigned long long>(cpu.x[1]),
                static_cast<unsigned long long>(cpu.x[2]), static_cast<unsigned long long>(cpu.x[3]));
        }
        env.dispatch_extern(env.trampolines[swi - 1], cpu);
        jit->SetRegisters(cpu.x);
    }
    void ExceptionRaised(uint64_t pc, Dynarmic::A64::Exception exception) override {
        // ARM hint/event instructions do not need a host-side scheduler: they
        // are no-ops in this single-threaded guest until guest threads exist.
        switch (exception) {
        case Dynarmic::A64::Exception::WaitForInterrupt:
        case Dynarmic::A64::Exception::WaitForEvent:
        case Dynarmic::A64::Exception::SendEvent:
        case Dynarmic::A64::Exception::SendEventLocal:
        case Dynarmic::A64::Exception::Yield:
            resume_address = pc + 4;
            if (jit) jit->HaltExecution(Dynarmic::HaltReason::UserDefined1);
            return;
        default:
            break;
        }
        stop_address = pc;
        stop_reason = 3 + static_cast<int>(exception);
        if (jit) jit->HaltExecution(Dynarmic::HaltReason::MemoryAbort);
    }
    void AddTicks(uint64_t n) override { ticks += n; }
    uint64_t GetTicksRemaining() override {
        return ticks < tick_budget ? tick_budget - ticks : 0;
    }
    uint64_t GetCNTPCT() override { return ticks; }
};

uint64_t exec_dynarmic(Arm64GuestEnv& env, Arm64CpuState& cpu,
                       uint64_t instruction_budget = 10'000'000) {
    DynarmicCallbacks callbacks(env, instruction_budget);
    Dynarmic::A64::UserConfig config{&callbacks};
    config.enable_cycle_counting = true;
    config.tpidr_el0 = &env.tpidr_el0;
    Dynarmic::ExclusiveMonitor global_monitor(1);
    config.global_monitor = &global_monitor;
    Dynarmic::A64::Jit jit(config);
    callbacks.jit = &jit;
    jit.SetRegisters(cpu.x);
    jit.SetSP(cpu.sp ? cpu.sp : kStackBaseVa + kStackSize - 64);
    jit.SetPC(cpu.pc);
    jit.SetRegister(30, env.return_va ? env.return_va : env.base_va + env.image_size);
    do {
        callbacks.resume_address = 0;
        jit.Run();
        if (!callbacks.resume_address || callbacks.ticks >= instruction_budget) break;
        jit.SetPC(callbacks.resume_address);
        jit.ClearHalt(Dynarmic::HaltReason::UserDefined1);
    } while (true);
    cpu.x = jit.GetRegisters();
    cpu.sp = jit.GetSP();
    cpu.pc = jit.GetPC();
    cpu.steps_executed = static_cast<uint32_t>(std::min<uint64_t>(callbacks.ticks, UINT32_MAX));
    cpu.extern_calls = callbacks.extern_calls;
    if (callbacks.stop_reason && std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-arm64-stop] module=%s reason=%d address=0x%llx entry=0x%llx\n",
                     env.current_module.c_str(), callbacks.stop_reason,
                     static_cast<unsigned long long>(callbacks.stop_address),
                     static_cast<unsigned long long>(cpu.pc));
    return cpu.x[0];
}
#endif

uint64_t exec_env(Arm64GuestEnv& env, Arm64CpuState& cpu, size_t max_steps) noexcept {
    if (!env.image || env.image_size < 4) return 0;

    if (cpu.sp == 0) {
        cpu.sp = kStackBaseVa + kStackSize - 64;
    }
    const uint64_t sentinel_lr = env.base_va + env.image_size;
    if (cpu.x[30] == 0) {
        cpu.x[30] = sentinel_lr;
    }
    const uint64_t tramp_end = kTrampolineBaseVa + static_cast<uint64_t>(env.trampolines.size()) * 8ULL;

    auto valid_pc = [&](uint64_t va) -> bool {
        if (va >= env.base_va && va + 4 <= env.base_va + env.image_size) return true;
        if (va >= kTrampolineBaseVa && va + 4 <= tramp_end) return true;
        return false;
    };

    size_t steps = 0;
    while (steps < max_steps) {
        if (cpu.pc >= kTrampolineBaseVa && cpu.pc < tramp_end) {
            const size_t idx = static_cast<size_t>((cpu.pc - kTrampolineBaseVa) / 4ULL);
            env.dispatch_extern(env.trampolines[idx], cpu);
            if (cpu.x[30] == sentinel_lr) {
                break;
            }
            cpu.pc = cpu.x[30];
            continue;
        }
        if (cpu.pc < env.base_va || cpu.pc + 4 > env.base_va + env.image_size) {
            break;
        }

        ++steps;
        uint32_t word = 0;
        std::memcpy(&word, env.image + (cpu.pc - env.base_va), 4);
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
            if (lr == sentinel_lr || !valid_pc(lr)) {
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
            if (valid_pc(target)) {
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
            const uint64_t a = (d.is_extended_reg && d.rn == 31) ? cpu.sp : read_reg(d.rn);
            const uint64_t rhs = d.is_extended_reg
                                     ? apply_extend(read_reg64(d.rm), d.extend_option, d.shift, d.is_64bit)
                                     : apply_shift(read_reg(d.rm), d.shift_kind, d.shift, d.is_64bit);
            const uint64_t res = a + rhs;
            if (d.set_flags) update_zn(res);
            if (!(d.set_flags && d.rd == 31)) {
                if (d.is_extended_reg && d.rd == 31) cpu.sp = res;
                else write_reg(d.rd, res);
            }
            break;
        }
        case Arm64InsnKind::SubReg: {
            const uint64_t a = (d.is_extended_reg && d.rn == 31) ? cpu.sp : read_reg(d.rn);
            const uint64_t b = d.is_extended_reg
                                   ? apply_extend(read_reg64(d.rm), d.extend_option, d.shift, d.is_64bit)
                                   : apply_shift(read_reg(d.rm), d.shift_kind, d.shift, d.is_64bit);
            const uint64_t res = a - b;
            if (d.set_flags) update_sub_flags(a, b, res);
            if (!(d.set_flags && d.rd == 31)) {
                if (d.is_extended_reg && d.rd == 31) cpu.sp = res;
                else write_reg(d.rd, res);
            }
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
                if (env.read_mem(addr, elem_sz, v1) && env.read_mem(addr + elem_sz, elem_sz, v2)) {
                    write_reg(d.rd, v1);
                    write_reg(d.rt2, v2);
                }
            } else {
                const uint64_t v1 = read_reg(d.rd);
                const uint64_t v2 = read_reg(d.rt2);
                (void)env.write_mem(addr, elem_sz, v1);
                (void)env.write_mem(addr + elem_sz, elem_sz, v2);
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
                if (env.read_mem(addr, sz, v)) write_reg(d.rd, v);
            } else {
                (void)env.write_mem(addr, sz, read_reg(d.rd));
            }
            if (d.pair_mode != PairAddrMode::SignedOffset) {
                const uint64_t wb = static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
                if (d.rn == 31) cpu.sp = wb;
                else if (d.rn < 31) cpu.x[d.rn] = wb;
            }
            break;
        }
        case Arm64InsnKind::SimdOrFp: {
            if (d.fp_op == Arm64FpOp::FmovFromGpr) {
                cpu.v[d.rd] = read_reg(d.rn);
            } else if (d.fp_op == Arm64FpOp::FmovToGpr) {
                write_reg(d.rd, cpu.v[d.rn]);
            } else if (d.fp_op == Arm64FpOp::FpLoad) {
                const uint64_t base = d.rn == 31 ? cpu.sp : read_reg64(d.rn);
                const uint64_t addr = static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
                uint64_t v = 0;
                if (env.read_mem(addr, d.mem_bytes, v)) cpu.v[d.rd] = v;
            } else if (d.fp_op == Arm64FpOp::FpStore) {
                const uint64_t base = d.rn == 31 ? cpu.sp : read_reg64(d.rn);
                const uint64_t addr = static_cast<uint64_t>(static_cast<int64_t>(base) + d.imm);
                (void)env.write_mem(addr, d.mem_bytes, cpu.v[d.rd]);
            }
            break;
        }
        case Arm64InsnKind::Branch: {
            const int64_t target = static_cast<int64_t>(cpu.pc) + d.imm;
            if (target < static_cast<int64_t>(env.base_va)) {
                cpu.steps_executed = static_cast<uint32_t>(steps);
                return cpu.x[0];
            }
            next_pc = static_cast<uint64_t>(target);
            break;
        }
        case Arm64InsnKind::BranchLink: {
            const int64_t target = static_cast<int64_t>(cpu.pc) + d.imm;
            const uint64_t u_target = static_cast<uint64_t>(target);
            if (target >= 0 && valid_pc(u_target)) {
                cpu.x[30] = next_pc;
                next_pc = u_target;
            }
            break;
        }
        case Arm64InsnKind::BranchCond: {
            const bool taken = d.is_cbz_variant
                                   ? ((read_reg(d.rd) == 0) ^ d.is_cbnz)
                                   : eval_cond(d.cond, cpu);
            if (taken) {
                const int64_t target = static_cast<int64_t>(cpu.pc) + d.imm;
                if (target >= static_cast<int64_t>(env.base_va)) next_pc = static_cast<uint64_t>(target);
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
        d.is_extended_reg = ((w >> 21) & 1) != 0;
        if (d.is_extended_reg) {
            d.extend_option = static_cast<uint8_t>((w >> 13) & 0x7);
            d.shift = static_cast<uint8_t>((w >> 10) & 0x7);
        } else {
            d.shift_kind = static_cast<ShiftKind>((w >> 22) & 0x3);
            d.shift = static_cast<uint8_t>((w >> 10) & 0x3F);
        }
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
        const uint32_t size = (w >> 30) & 0x3;
        const bool is_fp = ((w >> 26) & 1) != 0;
        d.is_load = ((w >> 22) & 1) != 0;
        d.mem_bytes = static_cast<uint8_t>(1u << size);
        d.imm = static_cast<int64_t>(((w >> 10) & 0xFFF) << size);
        if (is_fp) {
            d.kind = Arm64InsnKind::SimdOrFp;
            if (size == 2 || size == 3) {
                d.fp_op = d.is_load ? Arm64FpOp::FpLoad : Arm64FpOp::FpStore;
            }
            return d;
        }
        d.kind = Arm64InsnKind::LoadStoreImm;
        d.is_64bit = (size == 3);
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

    // FMOV GPR <-> scalar S/D
    if ((w & 0x7FFFFC00) == 0x1E260000 || (w & 0x7FFFFC00) == 0x1E270000) {
        d.kind = Arm64InsnKind::SimdOrFp;
        const uint32_t rmode = (w >> 19) & 0x3;
        const uint32_t opcode = (w >> 16) & 0x7;
        d.is_64bit = ((w >> 22) & 0x3) == 1;
        if (rmode == 0 && opcode == 7) d.fp_op = Arm64FpOp::FmovFromGpr;
        else if (rmode == 0 && opcode == 6) d.fp_op = Arm64FpOp::FmovToGpr;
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
    std::vector<uint8_t> code_buf(count * 4);
    std::memcpy(code_buf.data(), words, count * 4);
    Arm64GuestEnv env(code_buf.data(), code_buf.size(), 0x100000ULL);
    if (cpu.pc < 0x100000ULL) cpu.pc += 0x100000ULL;
    return exec_env(env, cpu, max_steps);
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

    const uint64_t base_va = na::arm64::kImageBaseVa;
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
    uint64_t jmprel_va = 0, pltrel_sz = 0;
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
            case DynTag::JmpRel: jmprel_va = dyn[i].d_val; break;
            case DynTag::PltRelSz: pltrel_sz = dyn[i].d_val; break;
            default: break;
            }
        }
    }

    na::arm64::Arm64GuestEnv env(image.data(), image.size(), base_va);
    for (uint16_t i = 0; i < eh->e_phnum; ++i) {
        const auto* ph = reinterpret_cast<const Elf64Phdr*>(
            data + eh->e_phoff + static_cast<size_t>(i) * eh->e_phentsize);
        if (ph->p_type == static_cast<uint32_t>(SegmentType::Load) && (ph->p_flags & 1U)) {
            env.executable_ranges.emplace_back(base_va + (ph->p_vaddr - min_vaddr),
                base_va + (ph->p_vaddr - min_vaddr) + ph->p_memsz);
        }
    }

    auto sym_name_at = [&](uint32_t sym_idx) -> std::string_view {
        if (symtab_va < min_vaddr || strtab_va < min_vaddr || syment < sizeof(Elf64Sym)) return {};
        const size_t sym_max = (strtab_va > symtab_va) ? ((strtab_va - symtab_va) / syment) : 0;
        if (sym_idx >= sym_max) return {};
        const auto* s = reinterpret_cast<const Elf64Sym*>(
            image.data() + (symtab_va - min_vaddr) + static_cast<size_t>(sym_idx) * syment);
        if (s->st_name >= strtab_sz) return {};
        const auto* strtab = reinterpret_cast<const char*>(image.data() + (strtab_va - min_vaddr));
        return std::string_view(strtab + s->st_name);
    };

    auto apply_rela_table = [&](uint64_t tab_va, uint64_t tab_sz) {
        if (tab_va < min_vaddr || tab_va + tab_sz > max_vaddr || rela_ent < sizeof(Elf64Rela)) return;
        const size_t rcnt = tab_sz / rela_ent;
        for (size_t i = 0; i < rcnt; ++i) {
            const auto* r = reinterpret_cast<const Elf64Rela*>(
                image.data() + (tab_va - min_vaddr) + i * rela_ent);
            if (r->r_offset < min_vaddr || r->r_offset + 8 > max_vaddr) continue;
            const uint32_t rtype = elf64_r_type(r->r_info);
            const auto kind = classify_reloc(ElfMachine::Aarch64, rtype);
            if (kind == UnifiedRelocKind::Relative) {
                const uint64_t val = base_va + static_cast<uint64_t>(r->r_addend);
                std::memcpy(image.data() + (r->r_offset - min_vaddr), &val, 8);
            } else if (kind == UnifiedRelocKind::SymbolSlot || kind == UnifiedRelocKind::SymbolAbs64) {
                const uint32_t sidx = elf64_r_sym(r->r_info);
                const std::string_view sname = sym_name_at(sidx);
                if (!sname.empty()) {
                    const uint64_t tramp_va =
                        na::arm64::kTrampolineBaseVa +
                        static_cast<uint64_t>(env.trampolines.size()) * 8ULL;
                    env.trampolines.emplace_back(sname);
                    std::memcpy(image.data() + (r->r_offset - min_vaddr), &tramp_va, 8);
                }
            }
        }
    };

    apply_rela_table(rela_va, rela_sz);
    apply_rela_table(jmprel_va, pltrel_sz);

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
#ifdef NA_HAS_DYNARMIC
    out.return_value = na::arm64::exec_dynarmic(env, cpu);
#else
    out.return_value = na::arm64::exec_env(env, cpu, 32768);
#endif
    out.steps_executed = cpu.steps_executed;
    out.extern_calls = cpu.extern_calls;
    out.end_pc = cpu.pc;
    return out;
}

namespace {
struct Arm64GroupModule {
    std::string name;
    uint64_t min_vaddr = UINT64_MAX, max_vaddr = 0, guest_base = 0, load_bias = 0;
    uint64_t dynamic_vaddr = 0, dynamic_size = 0, symtab = 0, strtab = 0, strsz = 0;
    uint64_t syment = sizeof(na::elf::Elf64Sym), rela = 0, relasz = 0, jmprel = 0, pltrelsz = 0;
    uint64_t relr = 0, relrsz = 0, init = 0, init_array = 0, init_array_sz = 0;
    uint32_t symbol_count = 0;
    std::vector<uint64_t> needed_offsets;
    std::vector<std::string> needed;
    const uint8_t* input = nullptr;
    size_t input_len = 0;
};
struct Arm64GroupRuntime {
    std::vector<uint8_t> memory;
    na::arm64::Arm64GuestEnv env;
    std::vector<Arm64GroupModule> modules;
    NaArm64GroupLoadReport report{};
    Arm64GroupRuntime(size_t bytes, uint64_t base)
        : memory(bytes, 0), env(memory.data(), memory.size(), base) {
        env.return_va = 0x7FFE'FFF0ULL;
    }
};
std::mutex g_arm64_runtime_mutex;
std::unique_ptr<Arm64GroupRuntime> g_arm64_runtime;
}

extern "C" NaArm64GroupLoadReport na_native_load_arm64_group(
    const NaArm64LibraryInput* libraries, size_t library_count,
    const char* initial_library_path) {
    using namespace na::elf;
    using namespace na::arm64;
    NaArm64GroupLoadReport out{};
    out.status = NA_ELF_INVALID_BOUNDS;
    if (!libraries || !initial_library_path || library_count == 0 || library_count > 256) return out;

    using Module = Arm64GroupModule;
    using Runtime = Arm64GroupRuntime;
    std::lock_guard lock(g_arm64_runtime_mutex);
    if (g_arm64_runtime) return g_arm64_runtime->report;

    constexpr uint64_t kGuestBase = 0x1'0000'0000ULL;
    constexpr uint64_t kModuleAlign = 0x10000ULL;
    std::vector<Module> modules;
    modules.reserve(library_count);
    uint64_t total_size = 0;
    for (size_t i = 0; i < library_count; ++i) {
        const auto& in = libraries[i];
        if (!in.name || !in.data || in.len < sizeof(Elf64Ehdr)) {
            out.status = NA_ELF_INVALID_BOUNDS;
            return out;
        }
        const auto* eh = reinterpret_cast<const Elf64Ehdr*>(in.data);
        if (eh->e_ident[0] != 0x7F || eh->e_ident[1] != 'E' || eh->e_ident[2] != 'L' ||
            eh->e_ident[3] != 'F') {
            out.status = NA_ELF_INVALID_MAGIC;
            return out;
        }
        if (eh->e_ident[4] != static_cast<uint8_t>(ElfClass::Elf64) ||
            static_cast<ElfMachine>(eh->e_machine) != ElfMachine::Aarch64) {
            out.status = NA_ELF_UNSUPPORTED_ARCH;
            return out;
        }
        if (eh->e_phentsize < sizeof(Elf64Phdr) ||
            eh->e_phoff > in.len ||
            static_cast<uint64_t>(eh->e_phnum) * eh->e_phentsize > in.len - eh->e_phoff) {
            out.status = NA_ELF_INVALID_BOUNDS;
            return out;
        }
        Module m{};
        m.name = in.name;
        m.input = in.data;
        m.input_len = in.len;
        for (uint16_t p = 0; p < eh->e_phnum; ++p) {
            const auto* ph = reinterpret_cast<const Elf64Phdr*>(
                in.data + eh->e_phoff + static_cast<size_t>(p) * eh->e_phentsize);
            if (ph->p_type == static_cast<uint32_t>(SegmentType::Load)) {
                if (ph->p_vaddr > UINT64_MAX - ph->p_memsz ||
                    ph->p_offset > in.len || ph->p_filesz > in.len - ph->p_offset ||
                    ph->p_filesz > ph->p_memsz) {
                    out.status = NA_ELF_INVALID_BOUNDS;
                    return out;
                }
                m.min_vaddr = std::min(m.min_vaddr, ph->p_vaddr);
                m.max_vaddr = std::max(m.max_vaddr, ph->p_vaddr + ph->p_memsz);
            } else if (ph->p_type == static_cast<uint32_t>(SegmentType::Dynamic)) {
                m.dynamic_vaddr = ph->p_vaddr;
                m.dynamic_size = ph->p_memsz;
            }
        }
        if (m.min_vaddr >= m.max_vaddr || m.max_vaddr - m.min_vaddr > 1024ULL * 1024 * 1024) {
            out.status = NA_ELF_INVALID_BOUNDS;
            return out;
        }
        total_size = (total_size + kModuleAlign - 1) & ~(kModuleAlign - 1);
        const uint64_t span = m.max_vaddr - m.min_vaddr;
        if (span > 2ULL * 1024 * 1024 * 1024 - total_size) {
            out.status = NA_ELF_MEMORY_ERROR;
            return out;
        }
        m.guest_base = kGuestBase + total_size;
        if (m.guest_base < m.min_vaddr) {
            out.status = NA_ELF_INVALID_BOUNDS;
            return out;
        }
        m.load_bias = m.guest_base - m.min_vaddr;
        total_size += span;
        modules.emplace_back(std::move(m));
    }

    auto state = std::make_unique<Runtime>(static_cast<size_t>(total_size), kGuestBase);
    state->modules = std::move(modules);
    auto image_offset = [&](const Module& m, uint64_t va, size_t size) -> size_t {
        if (va < m.min_vaddr || size > m.max_vaddr - m.min_vaddr ||
            va - m.min_vaddr > m.max_vaddr - m.min_vaddr - size) return SIZE_MAX;
        return static_cast<size_t>((m.guest_base - kGuestBase) + (va - m.min_vaddr));
    };
    auto* mem = state->memory.data();
    for (auto& m : state->modules) {
        const auto* eh = reinterpret_cast<const Elf64Ehdr*>(m.input);
        for (uint16_t p = 0; p < eh->e_phnum; ++p) {
            const auto* ph = reinterpret_cast<const Elf64Phdr*>(
                m.input + eh->e_phoff + static_cast<size_t>(p) * eh->e_phentsize);
            if (ph->p_type != static_cast<uint32_t>(SegmentType::Load) || ph->p_filesz == 0) continue;
            const size_t off = image_offset(m, ph->p_vaddr, static_cast<size_t>(ph->p_filesz));
            if (off == SIZE_MAX) { out.status = NA_ELF_INVALID_BOUNDS; return out; }
            std::memcpy(mem + off, m.input + ph->p_offset, static_cast<size_t>(ph->p_filesz));
            if (ph->p_flags & 1U)
                state->env.executable_ranges.emplace_back(m.load_bias + ph->p_vaddr,
                    m.load_bias + ph->p_vaddr + ph->p_memsz);
        }
        if (m.dynamic_vaddr && m.dynamic_size) {
            const size_t off = image_offset(m, m.dynamic_vaddr, static_cast<size_t>(m.dynamic_size));
            if (off == SIZE_MAX) { out.status = NA_ELF_INVALID_BOUNDS; return out; }
            const auto* dyn = reinterpret_cast<const Elf64Dyn*>(mem + off);
            const size_t count = static_cast<size_t>(m.dynamic_size / sizeof(Elf64Dyn));
            for (size_t d = 0; d < count && dyn[d].d_tag != 0; ++d) {
                switch (static_cast<DynTag>(dyn[d].d_tag)) {
                case DynTag::SymTab: m.symtab = dyn[d].d_val; break;
                case DynTag::StrTab: m.strtab = dyn[d].d_val; break;
                case DynTag::StrSz: m.strsz = dyn[d].d_val; break;
                case DynTag::SymEnt: m.syment = dyn[d].d_val; break;
                case DynTag::Rela: m.rela = dyn[d].d_val; break;
                case DynTag::RelaSz: m.relasz = dyn[d].d_val; break;
                case DynTag::JmpRel: m.jmprel = dyn[d].d_val; break;
                case DynTag::PltRelSz: m.pltrelsz = dyn[d].d_val; break;
                case DynTag::Init: m.init = dyn[d].d_val; break;
                case DynTag::InitArray: m.init_array = dyn[d].d_val; break;
                case DynTag::InitArraySz: m.init_array_sz = dyn[d].d_val; break;
                case DynTag::Needed: m.needed_offsets.emplace_back(dyn[d].d_val); break;
                default:
                    if (dyn[d].d_tag == 36) m.relr = dyn[d].d_val;
                    else if (dyn[d].d_tag == 35) m.relrsz = dyn[d].d_val;
                    break;
                }
            }
        }
        if (m.symtab && m.strtab && m.syment >= sizeof(Elf64Sym) && m.strtab > m.symtab) {
            m.symbol_count = static_cast<uint32_t>(std::min<uint64_t>(
                (m.strtab - m.symtab) / m.syment, 2'000'000));
            const size_t hash_off = image_offset(m, m.symtab, 0);
            (void)hash_off;
        }
    }

    auto bounded_name = [&](const Module& m, uint32_t off) -> std::string_view {
        if (off >= m.strsz) return {};
        const size_t pos = image_offset(m, m.strtab + off, 1);
        const size_t str_pos = image_offset(m, m.strtab, static_cast<size_t>(m.strsz));
        if (pos == SIZE_MAX || str_pos == SIZE_MAX) return {};
        const size_t remaining = static_cast<size_t>(m.strsz) - off;
        const char* start = reinterpret_cast<const char*>(mem + pos);
        const void* end = std::memchr(start, '\0', remaining);
        return end ? std::string_view(start, static_cast<const char*>(end) - start) : std::string_view{};
    };
    std::unordered_map<std::string, size_t> module_by_name;
    for (size_t i = 0; i < state->modules.size(); ++i) {
        auto& m = state->modules[i];
        module_by_name.emplace(m.name, i);
        for (const uint64_t offset : m.needed_offsets) {
            if (offset <= UINT32_MAX) {
                const auto dep = bounded_name(m, static_cast<uint32_t>(offset));
                if (!dep.empty()) m.needed.emplace_back(dep);
            }
        }
    }
    std::vector<size_t> load_order;
    std::vector<uint8_t> visit_state(state->modules.size(), 0);
    std::function<void(size_t)> visit_module = [&](size_t index) {
        if (visit_state[index] == 2) return;
        if (visit_state[index] == 1) return;
        visit_state[index] = 1;
        for (const auto& dep : state->modules[index].needed) {
            const auto found = module_by_name.find(dep);
            if (found != module_by_name.end()) visit_module(found->second);
        }
        visit_state[index] = 2;
        load_order.emplace_back(index);
    };
    for (size_t i = 0; i < state->modules.size(); ++i) visit_module(i);
    std::unordered_map<std::string, uint64_t> exports;
    std::unordered_map<std::string, uint32_t> trampoline_slots;
    auto add_guest_trampoline = [&](const std::string& name) -> uint64_t {
        auto [it, inserted] = trampoline_slots.try_emplace(name,
            static_cast<uint32_t>(state->env.trampolines.size()));
        if (inserted) state->env.trampolines.emplace_back(name);
        return kTrampolineBaseVa + static_cast<uint64_t>(it->second) * 8ULL;
    };
    constexpr size_t kJniFunctionCount = 234;
    const uint64_t jni_table = state->env.guest_alloc(kJniFunctionCount * sizeof(uint64_t));
    const uint64_t jni_object = state->env.guest_alloc(sizeof(uint64_t));
    const uint64_t vm_table = state->env.guest_alloc(8 * sizeof(uint64_t));
    const uint64_t vm_object = state->env.guest_alloc(sizeof(uint64_t));
    if (!jni_table || !jni_object || !vm_table || !vm_object) {
        out.status = NA_ELF_MEMORY_ERROR;
        return out;
    }
    state->env.guest_jni_env = jni_object;
    state->env.guest_java_vm = vm_object;
    if (void* table = state->env.translate_ptr(jni_table, kJniFunctionCount * sizeof(uint64_t))) {
        auto* entries = static_cast<uint64_t*>(table);
        for (size_t i = 0; i < kJniFunctionCount; ++i)
            entries[i] = add_guest_trampoline("__jni_Unimplemented_" + std::to_string(i));
        std::fill(entries, entries + 4, 0);
    }
    if (!state->env.write_mem(jni_object, sizeof(uint64_t), jni_table) ||
        !state->env.write_mem(vm_object, sizeof(uint64_t), vm_table)) {
        out.status = NA_ELF_MEMORY_ERROR;
        return out;
    }
    auto set_jni_slot = [&](size_t index, const char* name) {
        if (index >= kJniFunctionCount) return;
        state->env.write_mem(jni_table + index * sizeof(uint64_t), sizeof(uint64_t),
                             add_guest_trampoline(name));
    };
    set_jni_slot(4, "__jni_GetVersion");
    set_jni_slot(6, "__jni_FindClass");
    set_jni_slot(15, "__jni_ExceptionOccurred");
    set_jni_slot(17, "__jni_ExceptionClear");
    set_jni_slot(19, "__jni_PushLocalFrame");
    set_jni_slot(20, "__jni_PopLocalFrame");
    set_jni_slot(21, "__jni_NewGlobalRef");
    set_jni_slot(22, "__jni_DeleteGlobalRef");
    set_jni_slot(23, "__jni_DeleteLocalRef");
    set_jni_slot(25, "__jni_NewLocalRef");
    set_jni_slot(33, "__jni_GetMethodID");
    set_jni_slot(29, "__jni_NewObjectV");
    set_jni_slot(31, "__jni_GetObjectClass");
    set_jni_slot(35, "__jni_CallObjectMethodV");
    set_jni_slot(142, "__jni_CallStaticVoidMethodV");
    set_jni_slot(113, "__jni_GetStaticMethodID");
    set_jni_slot(144, "__jni_GetStaticFieldID");
    set_jni_slot(145, "__jni_GetStaticObjectField");
    set_jni_slot(167, "__jni_NewStringUTF");
    set_jni_slot(169, "__jni_GetStringUTFChars");
    set_jni_slot(168, "__jni_GetStringUTFLength");
    set_jni_slot(170, "__jni_ReleaseStringUTFChars");
    set_jni_slot(215, "__jni_RegisterNatives");
    set_jni_slot(216, "__jni_UnregisterNatives");
    set_jni_slot(219, "__jni_GetJavaVM");
    set_jni_slot(228, "__jni_ExceptionCheck");
    const uint64_t default_vm = add_guest_trampoline("__vm_Unimplemented");
    if (void* table = state->env.translate_ptr(vm_table, 8 * sizeof(uint64_t))) {
        auto* entries = static_cast<uint64_t*>(table);
        std::fill(entries, entries + 8, default_vm);
        std::fill(entries, entries + 3, 0);
    }
    state->env.write_mem(vm_table + 4 * sizeof(uint64_t), sizeof(uint64_t),
                         add_guest_trampoline("__vm_AttachCurrentThread"));
    state->env.write_mem(vm_table + 5 * sizeof(uint64_t), sizeof(uint64_t),
                         add_guest_trampoline("__vm_DetachCurrentThread"));
    state->env.write_mem(vm_table + 6 * sizeof(uint64_t), sizeof(uint64_t),
                         add_guest_trampoline("__vm_GetEnv"));
    state->env.write_mem(vm_table + 7 * sizeof(uint64_t), sizeof(uint64_t),
                         add_guest_trampoline("__vm_AttachCurrentThreadAsDaemon"));

    for (const auto& m : state->modules) {
        if (!m.symtab || !m.strtab || m.symbol_count == 0) continue;
        const size_t symoff = image_offset(m, m.symtab,
                                           static_cast<size_t>(m.symbol_count) * m.syment);
        if (symoff == SIZE_MAX) continue;
        for (uint32_t s = 0; s < m.symbol_count; ++s) {
            const auto& sym = *reinterpret_cast<const Elf64Sym*>(mem + symoff +
                static_cast<size_t>(s) * static_cast<size_t>(m.syment));
            if (sym.st_shndx == 0 || sym.st_value == 0) continue;
            const uint8_t bind = sym.st_info >> 4;
            if (bind != 1 && bind != 2) continue;
            const auto name = bounded_name(m, sym.st_name);
            if (!name.empty()) exports.try_emplace(std::string(name), m.load_bias + sym.st_value);
        }
    }
    state->env.guest_exports = exports;
    for (const auto& m : state->modules)
        state->env.guest_library_handles.emplace(m.name, m.guest_base);

    for (const auto& m : state->modules) {
        if (!m.symtab || !m.strtab) continue;
        auto apply_rela = [&](uint64_t table_va, uint64_t table_size) {
            if (!table_va || !table_size || table_size % sizeof(Elf64Rela) != 0) return;
            const size_t taboff = image_offset(m, table_va, static_cast<size_t>(table_size));
            if (taboff == SIZE_MAX) { ++state->report.unsupported_relocations; return; }
            const auto* relas = reinterpret_cast<const Elf64Rela*>(mem + taboff);
            const size_t count = static_cast<size_t>(table_size / sizeof(Elf64Rela));
            for (size_t r = 0; r < count; ++r) {
                const size_t slot_off = image_offset(m, relas[r].r_offset, sizeof(uint64_t));
                if (slot_off == SIZE_MAX) { ++state->report.unsupported_relocations; continue; }
                const auto kind = classify_reloc(ElfMachine::Aarch64, elf64_r_type(relas[r].r_info));
                uint64_t value = 0;
                if (kind == UnifiedRelocKind::Relative) {
                    value = m.load_bias + static_cast<uint64_t>(relas[r].r_addend);
                } else if (kind == UnifiedRelocKind::SymbolAbs64 || kind == UnifiedRelocKind::SymbolSlot) {
                    const uint32_t sym_idx = elf64_r_sym(relas[r].r_info);
                    const size_t symoff = image_offset(m, m.symtab + static_cast<uint64_t>(sym_idx) * m.syment,
                                                       sizeof(Elf64Sym));
                    if (symoff == SIZE_MAX) { ++state->report.unsupported_relocations; continue; }
                    const auto& sym = *reinterpret_cast<const Elf64Sym*>(mem + symoff);
                    if (sym.st_shndx != 0) {
                        value = m.load_bias + sym.st_value;
                    } else {
                        const auto name = bounded_name(m, sym.st_name);
                        if (!name.empty()) {
                            const auto found = exports.find(std::string(name));
                            if (found != exports.end()) {
                                value = found->second;
                            } else {
                                auto [it, inserted] = trampoline_slots.try_emplace(std::string(name),
                                    static_cast<uint32_t>(state->env.trampolines.size()));
                                if (inserted) state->env.trampolines.emplace_back(name);
                                value = kTrampolineBaseVa + static_cast<uint64_t>(it->second) * 8ULL;
                                ++state->report.unresolved_imports;
                            }
                        }
                    }
                    if (kind == UnifiedRelocKind::SymbolAbs64)
                        value += static_cast<uint64_t>(relas[r].r_addend);
                } else if (kind == UnifiedRelocKind::None) {
                    continue;
                } else {
                    ++state->report.unsupported_relocations;
                    continue;
                }
                std::memcpy(mem + slot_off, &value, sizeof(value));
                ++state->report.relocations_applied;
            }
        };
        apply_rela(m.rela, m.relasz);
        apply_rela(m.jmprel, m.pltrelsz);

        if (m.relr && m.relrsz && m.relrsz % sizeof(uint64_t) == 0) {
            const size_t relr_off = image_offset(m, m.relr, static_cast<size_t>(m.relrsz));
            if (relr_off == SIZE_MAX) {
                ++state->report.unsupported_relocations;
            } else {
                const auto* entries = reinterpret_cast<const uint64_t*>(mem + relr_off);
                uint64_t cursor = 0;
                for (size_t i = 0; i < m.relrsz / sizeof(uint64_t); ++i) {
                    const uint64_t entry = entries[i];
                    if ((entry & 1) == 0) {
                        cursor = entry;
                        const size_t where = image_offset(m, cursor, sizeof(uint64_t));
                        if (where == SIZE_MAX) { ++state->report.unsupported_relocations; continue; }
                        uint64_t old = 0;
                        std::memcpy(&old, mem + where, sizeof(old));
                        const uint64_t value = m.load_bias + old;
                        std::memcpy(mem + where, &value, sizeof(value));
                        ++state->report.relocations_applied;
                        cursor += sizeof(uint64_t);
                    } else {
                        const uint64_t bitmap = entry >> 1;
                        for (unsigned bit = 0; bit < 63; ++bit) {
                            if ((bitmap & (1ULL << bit)) == 0) continue;
                            const uint64_t target = cursor + bit * sizeof(uint64_t);
                            const size_t where = image_offset(m, target, sizeof(uint64_t));
                            if (where == SIZE_MAX) { ++state->report.unsupported_relocations; continue; }
                            uint64_t old = 0;
                            std::memcpy(&old, mem + where, sizeof(old));
                            const uint64_t value = m.load_bias + old;
                            std::memcpy(mem + where, &value, sizeof(value));
                            ++state->report.relocations_applied;
                        }
                        cursor += 63 * sizeof(uint64_t);
                    }
                }
            }
        }
    }

    for (const size_t module_index : load_order) {
        const auto& m = state->modules[module_index];
        auto run_guest_function = [&](uint64_t address, const char* kind) {
            Arm64CpuState cpu{};
            cpu.pc = address;
            state->env.current_module = m.name;
#ifdef NA_HAS_DYNARMIC
            constexpr uint64_t kConstructorBudget = 5'000'000;
            exec_dynarmic(state->env, cpu, kConstructorBudget);
            state->report.constructor_instructions += cpu.steps_executed;
            if (cpu.steps_executed >= kConstructorBudget) {
                ++state->report.constructors_timed_out;
                if (std::getenv("NA_TRACE_NATIVE"))
                    std::fprintf(stderr, "[na-arm64-linker] constructor timeout %s %s entry=0x%llx end=0x%llx steps=%u\n",
                                 m.name.c_str(), kind, static_cast<unsigned long long>(address),
                                 static_cast<unsigned long long>(cpu.pc), cpu.steps_executed);
            }
#else
            exec_env(state->env, cpu, 32768);
            state->report.constructor_instructions += cpu.steps_executed;
#endif
        };
        if (m.init) {
            run_guest_function(m.load_bias + m.init, "DT_INIT");
            ++state->report.constructors_run;
        }
        if (!m.init_array || !m.init_array_sz || m.init_array_sz % sizeof(uint64_t) != 0) continue;
        const size_t off = image_offset(m, m.init_array, static_cast<size_t>(m.init_array_sz));
        if (off == SIZE_MAX) { ++state->report.unsupported_relocations; continue; }
        const auto* inits = reinterpret_cast<const uint64_t*>(mem + off);
        for (size_t i = 0; i < m.init_array_sz / sizeof(uint64_t); ++i) {
            if (inits[i] == 0 || inits[i] == UINT64_MAX) continue;
            run_guest_function(inits[i], "DT_INIT_ARRAY");
            ++state->report.constructors_run;
        }
    }

    for (const size_t module_index : load_order) {
        const auto& m = state->modules[module_index];
        if (!m.symtab || !m.strtab || !m.symbol_count) continue;
        const size_t symoff = image_offset(m, m.symtab,
                                           static_cast<size_t>(m.symbol_count) * m.syment);
        if (symoff == SIZE_MAX) continue;
        for (uint32_t i = 0; i < m.symbol_count; ++i) {
            const auto& sym = *reinterpret_cast<const Elf64Sym*>(mem + symoff +
                static_cast<size_t>(i) * static_cast<size_t>(m.syment));
            if (sym.st_shndx == 0 || bounded_name(m, sym.st_name) != "JNI_OnLoad") continue;
            ++state->report.jni_onload_called;
            Arm64CpuState cpu{};
            cpu.pc = m.load_bias + sym.st_value;
            const uint64_t jni_onload_entry = cpu.pc;
            cpu.x[0] = state->env.guest_java_vm;
            state->env.current_module = m.name;
#ifdef NA_HAS_DYNARMIC
            constexpr uint64_t kJniOnLoadBudget = 10'000'000;
            exec_dynarmic(state->env, cpu, kJniOnLoadBudget);
            state->report.jni_onload_instructions += cpu.steps_executed;
            if (cpu.steps_executed >= kJniOnLoadBudget) ++state->report.jni_onload_timed_out;
#else
            exec_env(state->env, cpu, 32768);
            state->report.jni_onload_instructions += cpu.steps_executed;
#endif
            if (cpu.x[0] >= 0x00010001 && cpu.x[0] <= 0x00010006) {
                ++state->report.jni_onload_succeeded;
            } else {
                ++state->report.jni_onload_failed;
            }
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-arm64-linker] JNI_OnLoad %s entry=0x%llx bias=0x%llx return=0x%llx steps=%u pc=0x%llx\n",
                             m.name.c_str(), static_cast<unsigned long long>(jni_onload_entry),
                             static_cast<unsigned long long>(m.load_bias),
                             static_cast<unsigned long long>(cpu.x[0]), cpu.steps_executed,
                             static_cast<unsigned long long>(cpu.pc));
            break;
        }
    }
    state->report.native_methods_registered =
        static_cast<uint32_t>(state->env.registered_natives.size());
    const auto native_loader = state->env.registered_natives.find(
        "com/unity3d/player/NativeLoader->load(Ljava/lang/String;)Z");
    if (native_loader != state->env.registered_natives.end()) {
        uint64_t class_handle = 0;
        for (const auto& [handle, name] : state->env.jni_classes) {
            if (name == "com/unity3d/player/NativeLoader") { class_handle = handle; break; }
        }
        if (!class_handle) {
            const std::string class_name = "com/unity3d/player/NativeLoader";
            class_handle = state->env.guest_alloc(class_name.size() + 1);
            if (class_handle) {
                if (void* dst = state->env.translate_ptr(class_handle, class_name.size() + 1))
                    std::memcpy(dst, class_name.c_str(), class_name.size() + 1);
                state->env.jni_classes[class_handle] = class_name;
            }
        }
        const size_t path_len = std::strlen(initial_library_path);
        const uint64_t path_handle = state->env.guest_alloc(path_len + 1);
        if (class_handle && path_handle) {
            if (void* dst = state->env.translate_ptr(path_handle, path_len + 1))
                std::memcpy(dst, initial_library_path, path_len + 1);
            Arm64CpuState cpu{};
            cpu.pc = native_loader->second;
            cpu.x[0] = state->env.guest_jni_env;
            cpu.x[1] = class_handle;
            cpu.x[2] = path_handle;
            state->env.current_module = "libmain.so:NativeLoader.load";
            ++state->report.native_loader_called;
#ifdef NA_HAS_DYNARMIC
            exec_dynarmic(state->env, cpu, 5'000'000);
#else
            exec_env(state->env, cpu, 32768);
#endif
            state->report.native_loader_instructions = cpu.steps_executed;
            state->report.native_loader_succeeded = cpu.x[0] != 0;
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-arm64-linker] NativeLoader.load(%s)=%llu steps=%u pc=0x%llx\n",
                    initial_library_path, static_cast<unsigned long long>(cpu.x[0]), cpu.steps_executed,
                    static_cast<unsigned long long>(cpu.pc));
        }
    }
    if (std::getenv("NA_TRACE_NATIVE")) {
        for (const auto& [key, address] : state->env.registered_natives)
            std::fprintf(stderr, "[na-arm64-jni] %s @0x%llx\n", key.c_str(),
                         static_cast<unsigned long long>(address));
    }

    state->report.status = NA_ELF_OK;
    state->report.libraries_loaded = static_cast<uint32_t>(state->modules.size());
    out = state->report;
    g_arm64_runtime = std::move(state);
    return out;
}

extern "C" int64_t na_native_call_arm64_jni(const char* class_name, const char* method_name,
                                               uint64_t receiver, const uint64_t* args,
                                               size_t arg_count, uint64_t* steps_out,
                                               uint64_t* end_pc_out) {
    if (!class_name || !method_name || arg_count > 16 || (arg_count && !args)) return 0;
    std::lock_guard lock(g_arm64_runtime_mutex);
    if (!g_arm64_runtime) return 0;
    auto& env = g_arm64_runtime->env;
    const std::string prefix = std::string(class_name) + "->" + method_name + "(";
    auto native = std::find_if(env.registered_natives.begin(), env.registered_natives.end(),
        [&](const auto& entry) { return entry.first.rfind(prefix, 0) == 0; });
    if (native == env.registered_natives.end() &&
        std::string_view(class_name).rfind("com/unity3d/player/", 0) == 0) {
        const std::string method_token = "->" + std::string(method_name) + "(";
        native = std::find_if(env.registered_natives.begin(), env.registered_natives.end(),
            [&](const auto& entry) {
                if (entry.first.find(method_token) == std::string::npos) return false;
                const auto owner_end = entry.first.find("->");
                return owner_end == std::string::npos || owner_end == 0 ||
                       entry.first.compare(0, owner_end, "com/unity3d/player/") == 0;
            });
    }
    uint64_t address = 0;
    if (native != env.registered_natives.end()) {
        address = native->second;
    } else {
        std::string mangled = "Java_";
        for (const char* p = class_name; *p; ++p) mangled += (*p == '/' ? '_' : *p);
        mangled += "_";
        for (const char* p = method_name; *p; ++p) {
            if (*p == '_') mangled += "_1";
            else mangled += *p;
        }
        auto exported = env.guest_exports.find(mangled);
        if (exported == env.guest_exports.end()) return 0;
        address = exported->second;
    }
    na::arm64::Arm64CpuState cpu{};
    cpu.pc = address;
    cpu.x[0] = env.guest_jni_env;
    cpu.x[1] = env.jni_ref_for_object(receiver, class_name);
    for (size_t i = 0; i < arg_count && i + 2 < 8; ++i) cpu.x[i + 2] = args[i];
    env.current_module = "Dalvik->ARM64 JNI";
    const uint64_t receiver_in = receiver;
#ifdef NA_HAS_DYNARMIC
    na::arm64::exec_dynarmic(env, cpu, 2'000'000);
#else
    na::arm64::exec_env(env, cpu, 32768);
#endif
    if (steps_out) *steps_out = cpu.steps_executed;
    if (end_pc_out) *end_pc_out = cpu.pc;
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-arm64-jni-call] %s->%s receiver=0x%llx entry=0x%llx return=0x%llx steps=%u end=0x%llx x19=0x%llx x20=0x%llx x21=0x%llx x22=0x%llx\n",
                     class_name, method_name, static_cast<unsigned long long>(receiver_in),
                     static_cast<unsigned long long>(address),
                     static_cast<unsigned long long>(cpu.x[0]), cpu.steps_executed,
                     static_cast<unsigned long long>(cpu.pc),
                     static_cast<unsigned long long>(cpu.x[19]),
                     static_cast<unsigned long long>(cpu.x[20]),
                     static_cast<unsigned long long>(cpu.x[21]),
                     static_cast<unsigned long long>(cpu.x[22]));
    return static_cast<int64_t>(cpu.x[0]);
}
