#include "na_assets.hpp"
#include "na_bionic.hpp"
#include "na_no_exceptions.hpp"
#include "na_gles.hpp"
#include "na_input_audio.hpp"
#include "na_native.h"

#include <cerrno>
#include <csignal>
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdarg>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <new>
#include <memory>
#include <mutex>
#include <atomic>
#include <string>
#include <string_view>
#include <thread>
#include <unordered_map>
#include <vector>
#include <zlib.h>
#if defined(_WIN32)
#include <malloc.h>
#else
#include <unistd.h>
#if defined(__linux__)
#include <sys/syscall.h>
#endif
#endif

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <io.h>
#include <fcntl.h>
#endif

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_SYSV_ABI __attribute__((sysv_abi))
#else
#define NA_SYSV_ABI
#endif

namespace {

int g_dummy_errno = 0;
uint32_t g_android_page_size = 4096;
uintptr_t g_stack_chk_guard = static_cast<uintptr_t>(0x5a17c0deu);
std::atomic<uint32_t> g_next_pthread_key{1};
std::atomic<uintptr_t> g_last_guest_mutex{0};
std::atomic<uintptr_t> g_last_host_mutex{0};
std::atomic<uintptr_t> g_last_host_critical_section{0};
std::atomic<uintptr_t> g_last_mutex_caller{0};
std::atomic<uintptr_t> g_last_stack_low{0};
std::atomic<uintptr_t> g_last_stack_high{0};
void trace_guest_ebx(const char* name, const void* caller) noexcept {
    if (!std::getenv("NA_TRACE_NATIVE")) return;
#if defined(_WIN32) && defined(__i386__)
    uintptr_t ebx = 0;
    __asm__ volatile("movl %%ebx, %0" : "=r"(ebx));
    std::fprintf(stderr, "[na-abi] %s ebx=%08lx caller=%p\n", name,
                 static_cast<unsigned long>(ebx), caller);
#else
    (void)name; (void)caller;
#endif
}
thread_local std::unordered_map<uint32_t, void*> g_pthread_values;
using PthreadKeyDestructor = void(NA_SYSV_ABI*)(void*);
std::mutex g_pthread_key_destructors_mutex;
std::unordered_map<uint32_t, PthreadKeyDestructor> g_pthread_key_destructors;
std::mutex g_guest_thread_attrs_mutex;
std::unordered_map<const void*, std::pair<void*, size_t>> g_guest_thread_stacks;
std::mutex g_guest_once_mutex;
std::unordered_map<int*, std::shared_ptr<std::once_flag>> g_guest_once_flags;
struct GuestCxaGuard {
    std::condition_variable condition;
    std::thread::id owner;
    bool initializing = false;
};
std::mutex g_guest_cxa_guard_mutex;
std::unordered_map<uint64_t*, std::unique_ptr<GuestCxaGuard>> g_guest_cxa_guards;
std::mutex g_guest_threads_mutex;
std::unordered_map<DWORD, HANDLE> g_guest_thread_handles;
struct GuestFile { std::vector<uint8_t> bytes; size_t cursor = 0; std::string path; int flags = 0; };
std::mutex g_guest_files_mutex;
std::unordered_map<int, GuestFile> g_guest_files;
std::vector<int> g_free_guest_fds;
int g_next_guest_fd = 64;
constexpr int kGuestFdLimit = 1024;
struct AlignedAllocation { size_t alignment; size_t size; };
std::mutex g_aligned_allocations_mutex;
std::unordered_map<void*, AlignedAllocation> g_aligned_allocations;
struct GuestSemaphore { HANDLE handle = nullptr; volatile LONG count = 0; };
std::mutex g_guest_semaphores_mutex;
std::unordered_map<void*, std::unique_ptr<GuestSemaphore>> g_guest_semaphores;

GuestSemaphore* guest_semaphore(void* address, unsigned int initial_value = 0) {
    if (!address) return nullptr;
    std::lock_guard lock(g_guest_semaphores_mutex);
    auto it = g_guest_semaphores.find(address);
    if (it != g_guest_semaphores.end()) return it->second.get();
    auto value = std::make_unique<GuestSemaphore>();
    value->count = static_cast<LONG>(initial_value);
    value->handle = ::CreateSemaphoreW(nullptr, static_cast<LONG>(initial_value), 0x7fffffff, nullptr);
    if (!value->handle) return nullptr;
    auto* result = value.get();
    g_guest_semaphores.emplace(address, std::move(value));
    return result;
}

const std::array<unsigned char, 257>& android_ctype_table() {
    static const auto table = [] {
        std::array<unsigned char, 257> result{};
        for (int c = 0; c <= 255; ++c) {
            unsigned char flags = 0;
            if (c >= 'A' && c <= 'Z') flags |= 0x01;
            if (c >= 'a' && c <= 'z') flags |= 0x02;
            if (c >= '0' && c <= '9') flags |= 0x04;
            if (c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\f' || c == '\v') flags |= 0x08;
            if ((c >= '!' && c <= '/') || (c >= ':' && c <= '@') ||
                (c >= '[' && c <= '`') || (c >= '{' && c <= '~')) flags |= 0x10;
            if (c < 0x20 || c == 0x7f) flags |= 0x20;
            if (c == ' ' || c == '\t') flags |= 0x40;
            if (c >= 0x80) flags |= 0x80;
            result[static_cast<size_t>(c) + 1] = flags;
        }
        return result;
    }();
    return table;
}

const std::array<unsigned char, 257>& android_tolower_table() {
    static const auto table = [] {
        std::array<unsigned char, 257> result{};
        for (int c = 0; c <= 255; ++c)
            result[static_cast<size_t>(c) + 1] = static_cast<unsigned char>(c >= 'A' && c <= 'Z' ? c + ('a' - 'A') : c);
        return result;
    }();
    return table;
}

const unsigned char** android_ctype_pointer() {
    static const unsigned char* pointer = android_ctype_table().data();
    return &pointer;
}

const unsigned char** android_tolower_pointer() {
    static const unsigned char* pointer = android_tolower_table().data();
    return &pointer;
}

bool is_guest_absolute_path(const char* path) {
    return path && path[0] == '/';
}

bool is_android_obb_path(const char* path) {
    if (!path) return false;
    const std::string_view value(path);
    return (value.find("/Android/obb/") != std::string_view::npos ||
            value.starts_with("/obb/")) && value.ends_with(".obb");
}

bool copy_guest_file(const char* path, std::vector<uint8_t>& bytes) {
    if (!path) return false;
    const std::string_view name(path);
    static constexpr char cpuinfo[] =
        "processor : 0\n"
        "vendor_id : GenuineIntel\n"
        "model name : NativeAPK x86 host\n"
        "cpu family : 6\n"
        "model : 158\n"
        "stepping : 10\n"
        "cpu MHz : 3000.000\n"
        "flags : fpu vme de pse tsc msr pae mce cx8 apic sep mtrr pge mca cmov pat pse36 clflush mmx fxsr sse sse2 ss ht syscall nx lm constant_tsc rep_good nopl xtopology nonstop_tsc cpuid pni ssse3 cx16 sse4_1 sse4_2 popcnt aes xsave avx f16c rdrand avx2\n";
    if (name == "/proc/cpuinfo") {
        bytes.assign(cpuinfo, cpuinfo + sizeof(cpuinfo) - 1);
        return true;
    }
    if (name == "/proc/self/cmdline") {
        static constexpr char cmdline[] = "com.kiloo.subwaysurf";
        bytes.assign(cmdline, cmdline + sizeof(cmdline));
        return true;
    }
    if (name == "/proc/stat") {
        static constexpr char proc_stat[] =
            "cpu  120 0 80 98200 0 0 0 0 0 0\n"
            "cpu0 120 0 80 98200 0 0 0 0 0 0\n"
            "intr 0\nctxt 0\nbtime 1700000000\n"
            "processes 1\nprocs_running 1\nprocs_blocked 0\nsoftirq 0\n";
        bytes.assign(proc_stat, proc_stat + sizeof(proc_stat) - 1);
        return true;
    }
    if (name == "/proc/meminfo") {
        static constexpr char meminfo[] =
            "MemTotal:        8388608 kB\nMemFree:         6291456 kB\n"
            "MemAvailable:    7340032 kB\nBuffers:          131072 kB\n"
            "Cached:           524288 kB\nSwapCached:            0 kB\n"
            "Active:           262144 kB\nInactive:         393216 kB\n"
            "SwapTotal:             0 kB\nSwapFree:              0 kB\n";
        bytes.assign(meminfo, meminfo + sizeof(meminfo) - 1);
        return true;
    }
    if (name == "/proc/self/status") {
        static constexpr char status[] =
            "Name:\tSubwaySurf\nState:\tR (running)\nTgid:\t1000\nPid:\t1000\n"
            "PPid:\t1\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\n"
            "VmPeak:\t  524288 kB\nVmSize:\t  524288 kB\nVmRSS:\t   65536 kB\nThreads:\t8\n";
        bytes.assign(status, status + sizeof(status) - 1);
        return true;
    }
    if (name == "/proc/uptime") {
        static constexpr char uptime[] = "12345.67 98765.43\n";
        bytes.assign(uptime, uptime + sizeof(uptime) - 1);
        return true;
    }
    if (name == "/proc/loadavg") {
        static constexpr char loadavg[] = "0.00 0.01 0.05 1/128 1000\n";
        bytes.assign(loadavg, loadavg + sizeof(loadavg) - 1);
        return true;
    }
    if (name == "/proc/version") {
        static constexpr char version[] =
            "Linux version 5.10.0-nativeapk (NativeAPK) (gcc) #1 SMP\n";
        bytes.assign(version, version + sizeof(version) - 1);
        return true;
    }
    if (name == "/sys/devices/system/cpu/present"
        || name == "/sys/devices/system/cpu/possible"
        || name == "/sys/devices/system/cpu/online") {
        static constexpr char cpu_range[] = "0-7\n";
        bytes.assign(cpu_range, cpu_range + sizeof(cpu_range) - 1);
        return true;
    }
    if (name == "/sys/devices/system/cpu/kernel_max") {
        static constexpr char max_cpu[] = "7\n";
        bytes.assign(max_cpu, max_cpu + sizeof(max_cpu) - 1);
        return true;
    }
    return na::assets::copy_asset(path, bytes);
}

NA_SYSV_ABI int shim_open(const char* path, int flags, ...) {
    std::vector<uint8_t> bytes;
    if (copy_guest_file(path, bytes)) {
        try {
            std::lock_guard lock(g_guest_files_mutex);
            int fd = -1;
            if (!g_free_guest_fds.empty()) {
                fd = g_free_guest_fds.back();
                g_free_guest_fds.pop_back();
            } else if (g_next_guest_fd < kGuestFdLimit) {
                fd = g_next_guest_fd++;
            }
            if (fd < 0) { g_dummy_errno = 24; return -1; }
            g_guest_files.emplace(fd, GuestFile{std::move(bytes), 0, path ? path : "", flags});
            if (std::getenv("NA_TRACE_NATIVE"))
                std::fprintf(stderr, "[na-vfs] open asset %s -> fd=%d\n", path, fd);
            return fd;
        } catch (...) {
            g_dummy_errno = 12;
            return -1;
        }
    }
#if defined(_WIN32)
    if (std::getenv("NA_TRACE_NATIVE") && path)
        std::fprintf(stderr, "[na-vfs] open missing %s flags=0x%x\n", path, flags);
    if (path && !is_guest_absolute_path(path)) {
        const int host_flags = (flags & 3) | _O_BINARY;
        const int fd = ::_open(path, host_flags);
        if (fd < 0) g_dummy_errno = errno == ENOENT ? 2 : errno;
        return fd;
    }
    g_dummy_errno = 2;
    return -1;
#else
    (void)flags;
    return -1;
#endif
}

NA_SYSV_ABI int32_t shim_read(int fd, void* buffer, size_t count) {
    std::lock_guard lock(g_guest_files_mutex);
    auto it = g_guest_files.find(fd);
    if (it == g_guest_files.end()) {
#if defined(_WIN32)
        return ::_read(fd, buffer, static_cast<unsigned int>(count));
#else
        return -1;
#endif
    }
    if (!buffer) { g_dummy_errno = 14; return -1; }
    const size_t available = it->second.bytes.size() - std::min(it->second.cursor, it->second.bytes.size());
    const size_t n = std::min(available, count);
    const size_t old_cursor = it->second.cursor;
    if (n) std::memcpy(buffer, it->second.bytes.data() + it->second.cursor, n);
    it->second.cursor += n;
    if (std::getenv("NA_TRACE_NATIVE") && it->second.path.find("mscorlib.dll") != std::string::npos) {
        uLong crc = ::crc32(0, Z_NULL, 0);
        crc = ::crc32(crc, it->second.bytes.data(), static_cast<uInt>(it->second.bytes.size()));
        std::fprintf(stderr,
                     "[na-vfs] read mscorlib fd=%d offset=%zu requested=%zu -> %zu total=%zu crc32=%08lx\n",
                     fd, old_cursor, count, n, it->second.bytes.size(), static_cast<unsigned long>(crc));
    }
    if (std::getenv("NA_TRACE_NATIVE") && is_android_obb_path(it->second.path.c_str()))
        std::fprintf(stderr, "[na-vfs] read %s fd=%d offset=%zu requested=%zu -> %zu\n",
                     it->second.path.c_str(), fd, old_cursor, count, n);
    return static_cast<int32_t>(n);
}

NA_SYSV_ABI int32_t shim_close(int fd) {
    {
        std::lock_guard lock(g_guest_files_mutex);
        if (g_guest_files.erase(fd)) {
            g_free_guest_fds.push_back(fd);
            return 0;
        }
    }
#if defined(_WIN32)
    return ::_close(fd);
#else
    return -1;
#endif
}

NA_SYSV_ABI int shim_fcntl(int fd, int command, ...) {
    constexpr int kGetFd = 1;
    constexpr int kSetFd = 2;
    constexpr int kGetFl = 3;
    constexpr int kSetFl = 4;
    int access_mode = 0;
    bool valid = false;
    if (fd >= 0 && fd <= 2) {
        valid = true;
        access_mode = fd == 0 ? 0 : 1; // stdin is read-only; stdout/stderr are write-only.
    } else {
        std::lock_guard lock(g_guest_files_mutex);
        const auto it = g_guest_files.find(fd);
        if (it != g_guest_files.end()) {
            valid = true;
            access_mode = it->second.flags & 3; // Android O_ACCMODE.
        }
    }
    if (!valid) {
        g_dummy_errno = 9; // EBADF
        if (std::getenv("NA_TRACE_NATIVE"))
            std::fprintf(stderr, "[na-fcntl] fd=%d command=%d -> EBADF\n", fd, command);
        return -1;
    }
    if (std::getenv("NA_TRACE_NATIVE")) {
        static std::atomic<int> trace_count{0};
        if (trace_count.fetch_add(1) < 32)
            std::fprintf(stderr, "[na-fcntl] fd=%d command=%d access=%d\n", fd, command, access_mode);
    }
    switch (command) {
    case kGetFl: return access_mode;
    case kGetFd: return 0;
    case kSetFl:
    case kSetFd: return 0;
    default:
        g_dummy_errno = 22; // EINVAL
        return -1;
    }
}

NA_SYSV_ABI int64_t shim_lseek64(int fd, int64_t offset, int origin) {
    std::lock_guard lock(g_guest_files_mutex);
    auto it = g_guest_files.find(fd);
    if (it == g_guest_files.end()) {
#if defined(_WIN32)
        return ::_lseeki64(fd, offset, origin);
#else
        return -1;
#endif
    }
    int64_t base = origin == 0 ? 0 : origin == 1 ? static_cast<int64_t>(it->second.cursor)
        : origin == 2 ? static_cast<int64_t>(it->second.bytes.size()) : -1;
    const int64_t target = base + offset;
    if (base < 0 || target < 0 || static_cast<uint64_t>(target) > it->second.bytes.size()) return -1;
    it->second.cursor = static_cast<size_t>(target);
    if (std::getenv("NA_TRACE_NATIVE") && is_android_obb_path(it->second.path.c_str()))
        std::fprintf(stderr, "[na-vfs] seek %s fd=%d offset=%lld whence=%d -> %lld\n",
                     it->second.path.c_str(), fd, static_cast<long long>(offset), origin,
                     static_cast<long long>(target));
    return target;
}
NA_SYSV_ABI int32_t shim_lseek(int fd, int32_t offset, int origin) {
    return static_cast<int32_t>(shim_lseek64(fd, offset, origin));
}

bool guest_asset_exists(const char* path, size_t* size = nullptr) {
    std::vector<uint8_t> bytes;
    if (!copy_guest_file(path, bytes)) return false;
    if (size) *size = bytes.size();
    return true;
}
bool is_proc_path(const char* path) {
    if (!path) return false;
    const std::string_view value(path);
    return value == "/proc" || value == "/proc/" || value.starts_with("/proc/");
}
NA_SYSV_ABI int shim_access(const char* path, int mode) {
    if (guest_asset_exists(path) || is_proc_path(path)) return 0;
#if defined(_WIN32)
    if (is_guest_absolute_path(path)) { g_dummy_errno = 2; return -1; }
    return path ? ::_access(path, mode) : -1;
#else
    return -1;
#endif
}
NA_SYSV_ABI int32_t shim_readlink(const char* path, char* buffer, size_t capacity) {
    if (!path || !buffer || capacity == 0) { g_dummy_errno = 14; return -1; }
    std::string_view target;
    if (std::strcmp(path, "/proc/self/exe") == 0 || std::strcmp(path, "/proc/curproc/file") == 0)
        target = "/data/app/com.kiloo.subwaysurf/base.apk";
    else if (std::strncmp(path, "/proc/self/fd/", 14) == 0)
        target = "/data/app/com.kiloo.subwaysurf/base.apk";
    else { g_dummy_errno = 2; return -1; }
    const size_t count = std::min(capacity, target.size());
    std::memcpy(buffer, target.data(), count);
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-vfs] readlink %s -> %.*s\n", path,
                     static_cast<int>(count), buffer);
    return static_cast<int32_t>(count);
}
NA_SYSV_ABI char* shim_getcwd(char* buffer, size_t capacity) {
    static constexpr char cwd[] = "/data/user/0/com.kiloo.subwaysurf";
    constexpr size_t length = sizeof(cwd);
    if (!buffer) {
        if (capacity != 0 && capacity < length) { g_dummy_errno = 34; return nullptr; }
        buffer = static_cast<char*>(std::malloc(length));
        if (!buffer) { g_dummy_errno = 12; return nullptr; }
    } else if (capacity < length) {
        g_dummy_errno = 34;
        return nullptr;
    }
    std::memcpy(buffer, cwd, length);
    return buffer;
}
NA_SYSV_ABI int shim_stat(const char* path, void* out) {
    if (out && is_proc_path(path)) {
        auto* bytes = static_cast<uint8_t*>(out);
        std::memset(bytes, 0, 96);
        const uint32_t mode = (path && std::strcmp(path, "/proc") == 0) ? 0040555u : 0100444u;
        std::memcpy(bytes + 16, &mode, sizeof(mode));
        if (std::getenv("NA_TRACE_NATIVE"))
            std::fprintf(stderr, "[na-vfs] stat procfs %s\n", path);
        return 0;
    }
    size_t size = 0;
    if (!out || !guest_asset_exists(path, &size)) {
        if (is_guest_absolute_path(path)) g_dummy_errno = 2;
        return -1;
    }
    auto* bytes = static_cast<uint8_t*>(out);
    std::memset(bytes, 0, 96);
    const uint32_t mode = 0100444;
    const uint32_t length = static_cast<uint32_t>(std::min<size_t>(size, 0xffffffffu));
    std::memcpy(bytes + 16, &mode, sizeof(mode));
    std::memcpy(bytes + 44, &length, sizeof(length));
    return 0;
}
NA_SYSV_ABI int shim_statfs(const char* path, void* out) {
    if (!out || !is_proc_path(path)) return -1;
    // i386 Linux struct statfs starts with eight 32-bit counters, fsid[2],
    // namelen, frsize, flags and four spare words (64 bytes total).
    auto* fields = static_cast<uint32_t*>(out);
    std::memset(fields, 0, 64);
    fields[0] = 0x9fa0; // PROC_SUPER_MAGIC
    fields[1] = 4096;
    fields[9] = 255; // f_namelen
    fields[10] = 4096; // f_frsize
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-vfs] statfs %s -> procfs (0x9fa0)\n", path);
    return 0;
}
NA_SYSV_ABI int shim_fstat(int fd, void* out) {
    if (!out) return -1;
    std::lock_guard lock(g_guest_files_mutex);
    auto it = g_guest_files.find(fd);
    if (it == g_guest_files.end()) return -1;
    auto* bytes = static_cast<uint8_t*>(out);
    std::memset(bytes, 0, 96);
    const uint32_t mode = 0100444;
    const uint32_t length = static_cast<uint32_t>(std::min<size_t>(it->second.bytes.size(), 0xffffffffu));
    std::memcpy(bytes + 16, &mode, sizeof(mode));
    std::memcpy(bytes + 44, &length, sizeof(length));
    if (std::getenv("NA_TRACE_NATIVE") && it->second.path.find("mscorlib.dll") != std::string::npos)
        std::fprintf(stderr, "[na-vfs] fstat mscorlib fd=%d size=%u\n", fd, length);
    return 0;
}

NA_SYSV_ABI void* shim_malloc(size_t sz) { return std::malloc(sz); }
NA_SYSV_ABI void* shim_calloc(size_t n, size_t sz) { return std::calloc(n, sz); }
NA_SYSV_ABI void* shim_realloc(void* p, size_t sz) {
    if (!p) return std::realloc(nullptr, sz);
    std::lock_guard lock(g_aligned_allocations_mutex);
    const auto it = g_aligned_allocations.find(p);
    if (it == g_aligned_allocations.end()) return std::realloc(p, sz);
#if defined(_WIN32)
    void* resized = ::_aligned_realloc(p, sz ? sz : 1, it->second.alignment);
#else
    void* resized = nullptr;
    if (posix_memalign(&resized, it->second.alignment, sz ? sz : 1) != 0) return nullptr;
    std::memcpy(resized, p, std::min(sz, it->second.size));
    std::free(p);
#endif
    if (!resized) return nullptr;
    const auto allocation = AlignedAllocation{it->second.alignment, sz};
    g_aligned_allocations.erase(it);
    g_aligned_allocations.emplace(resized, allocation);
    return resized;
}
NA_SYSV_ABI void shim_free(void* p) {
    if (!p) return;
    {
        std::lock_guard lock(g_aligned_allocations_mutex);
        const auto it = g_aligned_allocations.find(p);
        if (it != g_aligned_allocations.end()) {
            g_aligned_allocations.erase(it);
#if defined(_WIN32)
            ::_aligned_free(p);
#else
            std::free(p);
#endif
            return;
        }
    }
    std::free(p);
}
NA_SYSV_ABI void* shim_memalign(size_t alignment, size_t size) {
    if (alignment < sizeof(void*) || (alignment & (alignment - 1)) != 0) return nullptr;
#if defined(_WIN32)
    void* result = ::_aligned_malloc(size ? size : 1, alignment);
#else
    void* result = nullptr;
    if (posix_memalign(&result, alignment, size ? size : 1) != 0) return nullptr;
#endif
    if (!result) return nullptr;
    try {
        std::lock_guard lock(g_aligned_allocations_mutex);
        g_aligned_allocations.emplace(result, AlignedAllocation{alignment, size});
    } catch (...) {
#if defined(_WIN32)
        ::_aligned_free(result);
#else
        std::free(result);
#endif
        return nullptr;
    }
    return result;
}
NA_SYSV_ABI void* shim_operator_new(size_t size) { return std::malloc(size ? size : 1); }
NA_SYSV_ABI void* shim_operator_new_array(size_t size) { return std::malloc(size ? size : 1); }
NA_SYSV_ABI void shim_operator_delete(void* ptr) { shim_free(ptr); }
NA_SYSV_ABI void shim_abort() { std::abort(); }
NA_SYSV_ABI int shim_raise(int signal) {
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-native] raise signal=%d caller=%p\n", signal, __builtin_return_address(0));
    // Diagnostic escape hatch used only to learn whether Mono can continue
    // after its stack-bound assertion; never enabled in normal builds.
    if (signal == 11 && std::getenv("NA_IGNORE_MONO_ASSERTIONS")) return 0;
    return std::raise(signal);
}
NA_SYSV_ABI int* shim_errno() { return &g_dummy_errno; }
NA_SYSV_ABI void shim_stack_chk_fail() { std::abort(); }
NA_SYSV_ABI const char* shim_getenv(const char* name) {
    return name ? std::getenv(name) : nullptr;
}
NA_SYSV_ABI void shim_qsort(
    void* base, size_t nmemb, size_t size, int (*compar)(const void*, const void*)) {
    if (base && compar) {
        std::qsort(base, nmemb, size, compar);
    }
}

NA_SYSV_ABI void* shim_memcpy(void* dst, const void* src, size_t n) {
    return std::memcpy(dst, src, n);
}
NA_SYSV_ABI void* shim_memcpy_chk(void* dst, const void* src, size_t n, size_t) {
    return std::memcpy(dst, src, n);
}
NA_SYSV_ABI void* shim_memmove(void* dst, const void* src, size_t n) {
    return std::memmove(dst, src, n);
}
NA_SYSV_ABI void* shim_memset(void* dst, int ch, size_t n) {
    if (std::getenv("NA_TRACE_NATIVE") && n > 1024 * 1024) {
        const auto* ret = static_cast<const unsigned char*>(__builtin_return_address(0));
        const auto* frame = static_cast<const uintptr_t*>(__builtin_frame_address(0));
        std::fprintf(stderr, "[na-native] large memset dst=%p byte=0x%x size=0x%zx caller=%p\n",
                     dst, ch, n, __builtin_return_address(0));
        std::fprintf(stderr, "[na-native] allocator page parameter candidate=0x%zx\n",
                     static_cast<size_t>(frame[2 + 0xa8 / sizeof(uintptr_t)]));
#if defined(_WIN32)
        MEMORY_BASIC_INFORMATION mbi{};
        if (dst && ::VirtualQuery(dst, &mbi, sizeof(mbi)) == sizeof(mbi)) {
            std::fprintf(stderr, "[na-native] memset region base=%p allocation=%p size=0x%zx state=0x%lx protect=0x%lx\n",
                         mbi.BaseAddress, mbi.AllocationBase, static_cast<size_t>(mbi.RegionSize),
                         static_cast<unsigned long>(mbi.State), static_cast<unsigned long>(mbi.Protect));
        }
        void* frames[12]{};
        const USHORT frame_count = ::CaptureStackBackTrace(0, 12, frames, nullptr);
        std::fprintf(stderr, "[na-native] memset stack=");
        for (USHORT i = 0; i < frame_count; ++i) std::fprintf(stderr, "%s%p", i ? "," : "", frames[i]);
        std::fprintf(stderr, "\n");
#endif
        std::fprintf(stderr, "[na-native] caller bytes=");
        for (int i = -8; i < 8; ++i) std::fprintf(stderr, "%02x", ret[i]);
        std::fprintf(stderr, "\n");
    }
    return std::memset(dst, ch, n);
}
NA_SYSV_ABI int shim_memcmp(const void* a, const void* b, size_t n) {
    return std::memcmp(a, b, n);
}
NA_SYSV_ABI const void* shim_memchr(const void* s, int c, size_t n) {
    return std::memchr(s, c, n);
}
NA_SYSV_ABI int shim_vasprintf(char** output, const char* format, va_list args) {
    if (!output || !format) return -1;
    *output = nullptr;
    va_list measure_args;
    va_copy(measure_args, args);
    const int length = std::vsnprintf(nullptr, 0, format, measure_args);
    va_end(measure_args);
    if (length < 0) return -1;
    auto* buffer = static_cast<char*>(std::malloc(static_cast<size_t>(length) + 1));
    if (!buffer) return -1;
    va_list write_args;
    va_copy(write_args, args);
    const int written = std::vsnprintf(buffer, static_cast<size_t>(length) + 1, format, write_args);
    va_end(write_args);
    if (written < 0 || written > length) {
        std::free(buffer);
        return -1;
    }
    *output = buffer;
    return written;
}
NA_SYSV_ABI size_t shim_strlen(const char* s) { return std::strlen(s); }
unsigned char ascii_lower(unsigned char c) {
    return c >= 'A' && c <= 'Z' ? static_cast<unsigned char>(c + ('a' - 'A')) : c;
}
NA_SYSV_ABI int shim_strcasecmp(const char* a, const char* b) {
    if (!a || !b) return (a != nullptr) - (b != nullptr);
    while (*a && *b) {
        const int diff = static_cast<int>(ascii_lower(static_cast<unsigned char>(*a)))
            - static_cast<int>(ascii_lower(static_cast<unsigned char>(*b)));
        if (diff) return diff;
        ++a; ++b;
    }
    return static_cast<int>(ascii_lower(static_cast<unsigned char>(*a)))
        - static_cast<int>(ascii_lower(static_cast<unsigned char>(*b)));
}
NA_SYSV_ABI int shim_strncasecmp(const char* a, const char* b, size_t n) {
    if (n == 0) return 0;
    if (!a || !b) return (a != nullptr) - (b != nullptr);
    for (size_t i = 0; i < n; ++i) {
        const auto ca = ascii_lower(static_cast<unsigned char>(a[i]));
        const auto cb = ascii_lower(static_cast<unsigned char>(b[i]));
        if (ca != cb || ca == 0) return static_cast<int>(ca) - static_cast<int>(cb);
    }
    return 0;
}
NA_SYSV_ABI char* shim_strdup(const char* value) {
    if (!value) return nullptr;
    const size_t length = std::strlen(value) + 1;
    auto* copy = static_cast<char*>(std::malloc(length));
    if (copy) std::memcpy(copy, value, length);
    return copy;
}
NA_SYSV_ABI char* shim_strtok_r(char* text, const char* delimiters, char** save) {
    if (!delimiters || !save) return nullptr;
    char* cursor = text ? text : *save;
    if (!cursor) return nullptr;
    cursor += std::strspn(cursor, delimiters);
    if (*cursor == '\0') { *save = nullptr; return nullptr; }
    char* token = cursor;
    cursor += std::strcspn(cursor, delimiters);
    if (*cursor) { *cursor++ = '\0'; *save = cursor; }
    else *save = nullptr;
    return token;
}
NA_SYSV_ABI char* shim_strsep(char** text, const char* delimiters) {
    if (!text || !*text || !delimiters) return nullptr;
    char* token = *text;
    char* delimiter = std::strpbrk(token, delimiters);
    if (delimiter) { *delimiter = '\0'; *text = delimiter + 1; }
    else *text = nullptr;
    return token;
}
NA_SYSV_ABI int shim_strcmp(const char* a, const char* b) { return std::strcmp(a, b); }
NA_SYSV_ABI int shim_strncmp(const char* a, const char* b, size_t n) {
    return std::strncmp(a, b, n);
}
NA_SYSV_ABI char* shim_strcpy(char* d, const char* s) { return std::strcpy(d, s); }
NA_SYSV_ABI char* shim_strncpy(char* d, const char* s, size_t n) {
    return std::strncpy(d, s, n);
}
NA_SYSV_ABI char* shim_strcat(char* d, const char* s) { return std::strcat(d, s); }
NA_SYSV_ABI const char* shim_strchr(const char* s, int c) { return std::strchr(s, c); }
NA_SYSV_ABI const char* shim_strrchr(const char* s, int c) { return std::strrchr(s, c); }
NA_SYSV_ABI const char* shim_strstr(const char* a, const char* b) {
    return std::strstr(a, b);
}
NA_SYSV_ABI long shim_strtol(const char* nptr, char** endptr, int base) {
    return std::strtol(nptr, endptr, base);
}
NA_SYSV_ABI unsigned long long shim_strtoull(const char* nptr, char** endptr, int base) {
    return std::strtoull(nptr, endptr, base);
}

NA_SYSV_ABI int shim_puts(const char* s) { return std::puts(s ? s : ""); }
NA_SYSV_ABI int shim_atoi(const char* s) { return s ? std::atoi(s) : 0; }
NA_SYSV_ABI long shim_sysconf(int name) {
    // Bionic's _SC_PAGESIZE is 40 (the value used by this APK's Unity
    // allocator). Returning zero here corrupts its page-alignment arithmetic.
    if (name == 40) {
        if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-native] sysconf(_SC_PAGESIZE) -> 4096\n");
        return 4096;
    }
    // Bionic assigns _SC_OPEN_MAX the value 11. Mono uses this query to size
    // its descriptor bookkeeping. POSIX uses -1 to mean "no fixed limit";
    // that is not a useful answer for an APK runtime and can produce an
    // unbounded descriptor table. Model Android's normal per-process limit.
    if (name == 11) {
        if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-native] sysconf(_SC_OPEN_MAX) -> 1024\n");
        return 1024;
    }
    return -1;
}
NA_SYSV_ABI int shim_getdtablesize() {
    // Android's normal per-process descriptor ceiling is enough for the
    // virtual APK file table and keeps Mono's Win32-handle reservation valid.
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-native] getdtablesize -> %d\n", kGuestFdLimit);
    return kGuestFdLimit;
}
struct GuestTimeval32 { int32_t seconds; int32_t microseconds; };
struct GuestTimespec32 { int32_t seconds; int32_t nanoseconds; };
NA_SYSV_ABI int shim_gettimeofday(GuestTimeval32* value, void*) {
    if (!value) return 0;
    const auto elapsed = std::chrono::system_clock::now().time_since_epoch();
    const auto micros = std::chrono::duration_cast<std::chrono::microseconds>(elapsed).count();
    value->seconds = static_cast<int32_t>(micros / 1000000);
    value->microseconds = static_cast<int32_t>(micros % 1000000);
    static std::atomic<int> trace_count{0};
    if (std::getenv("NA_TRACE_NATIVE") && trace_count.fetch_add(1) < 8)
        std::fprintf(stderr, "[na-time] gettimeofday -> %d.%06d\n", value->seconds, value->microseconds);
    return 0;
}
NA_SYSV_ABI int shim_clock_gettime(int clock_id, GuestTimespec32* value) {
    if (!value) { g_dummy_errno = 14; return -1; }
    int64_t nanos = 0;
    if (clock_id == 1 || clock_id == 4) {
        nanos = std::chrono::duration_cast<std::chrono::nanoseconds>(
            std::chrono::steady_clock::now().time_since_epoch()).count();
    } else if (clock_id == 0 || clock_id == 5) {
        nanos = std::chrono::duration_cast<std::chrono::nanoseconds>(
            std::chrono::system_clock::now().time_since_epoch()).count();
    } else {
        g_dummy_errno = 22;
        return -1;
    }
    value->seconds = static_cast<int32_t>(nanos / 1000000000);
    value->nanoseconds = static_cast<int32_t>(nanos % 1000000000);
    return 0;
}
NA_SYSV_ABI int32_t shim_time(int32_t* output) {
    const auto seconds = static_cast<int32_t>(std::chrono::duration_cast<std::chrono::seconds>(
        std::chrono::system_clock::now().time_since_epoch()).count());
    if (output) *output = seconds;
    return seconds;
}
NA_SYSV_ABI int32_t shim_getpid() {
#if defined(_WIN32)
    return static_cast<int32_t>(::GetCurrentProcessId());
#else
    return static_cast<int32_t>(::getpid());
#endif
}
NA_SYSV_ABI int32_t shim_gettid() {
#if defined(_WIN32)
    return static_cast<int32_t>(::GetCurrentThreadId());
#elif defined(__linux__)
    return static_cast<int32_t>(::syscall(SYS_gettid));
#else
    return static_cast<int32_t>(reinterpret_cast<uintptr_t>(std::this_thread::get_id()));
#endif
}
NA_SYSV_ABI int shim_sched_yield() {
    std::this_thread::yield();
    return 0;
}
NA_SYSV_ABI int shim_usleep(uint32_t microseconds) {
    std::this_thread::sleep_for(std::chrono::microseconds(microseconds));
    return 0;
}
NA_SYSV_ABI int shim_nanosleep(const GuestTimespec32* request, GuestTimespec32* remaining) {
    if (!request || request->seconds < 0 || request->nanoseconds < 0 || request->nanoseconds >= 1000000000) {
        g_dummy_errno = 22;
        return -1;
    }
    std::this_thread::sleep_for(std::chrono::seconds(request->seconds) +
                                std::chrono::nanoseconds(request->nanoseconds));
    if (remaining) *remaining = {0, 0};
    return 0;
}
#if defined(_WIN32)
void* shim_mmap_common(void* hint, size_t length, int prot, int flags, int fd, int64_t offset) {
    constexpr int kMapAnonymous = 0x20;
    if (length == 0 || offset < 0)
        return reinterpret_cast<void*>(static_cast<uintptr_t>(-1));
    std::vector<uint8_t> file_bytes;
    if ((flags & kMapAnonymous) == 0) {
        std::lock_guard lock(g_guest_files_mutex);
        const auto file = g_guest_files.find(fd);
        if (file == g_guest_files.end()) return reinterpret_cast<void*>(static_cast<uintptr_t>(-1));
        file_bytes = file->second.bytes;
    } else if (fd != -1) {
        return reinterpret_cast<void*>(static_cast<uintptr_t>(-1));
    }
    const size_t page = 4096;
    if (length > SIZE_MAX - (page - 1)) return reinterpret_cast<void*>(static_cast<uintptr_t>(-1));
    const size_t rounded = (length + page - 1) & ~(page - 1);
    void* requested = (flags & 0x10) ? hint : nullptr; // MAP_FIXED
    DWORD protection = PAGE_NOACCESS;
    const bool readable = (prot & 0x1) != 0;
    const bool writable = (prot & 0x2) != 0;
    const bool executable = (prot & 0x4) != 0;
    if (executable && writable) protection = PAGE_EXECUTE_READWRITE;
    else if (executable && readable) protection = PAGE_EXECUTE_READ;
    else if (executable) protection = PAGE_EXECUTE;
    else if (writable) protection = PAGE_READWRITE;
    else if (readable) protection = PAGE_READONLY;
    void* mapped = ::VirtualAlloc(requested, rounded, MEM_RESERVE | MEM_COMMIT, protection);
    if (!mapped) return reinterpret_cast<void*>(static_cast<uintptr_t>(-1)); // MAP_FAILED
    if (!(flags & kMapAnonymous) && static_cast<uint64_t>(offset) < file_bytes.size()) {
        const size_t start = static_cast<size_t>(offset);
        const size_t available = file_bytes.size() - start;
        const size_t copied = std::min(length, available);
        std::memcpy(mapped, file_bytes.data() + start, copied);
    }
    if (std::getenv("NA_TRACE_NATIVE") && !(flags & kMapAnonymous))
        std::fprintf(stderr, "[na-native] mmap guest fd=%d offset=0x%llx length=0x%zx -> %p\n",
                     fd, static_cast<unsigned long long>(offset), length, mapped);
    if (executable && std::getenv("NA_TRACE_NATIVE")) {
        std::fprintf(stderr, "[na-native] mmap executable length=0x%zx prot=0x%x -> %p\n",
                     length, prot, mapped);
    }
    if (std::getenv("NA_TRACE_NATIVE") && length >= 64 * 1024 * 1024) {
        std::fprintf(stderr, "[na-native] mmap length=0x%zx -> %p\n", length, mapped);
    }
    return mapped;
}
NA_SYSV_ABI void* shim_mmap(void* hint, size_t length, int prot, int flags, int fd, int32_t offset) {
    return shim_mmap_common(hint, length, prot, flags, fd, offset);
}
NA_SYSV_ABI void* shim_mmap64(void* hint, size_t length, int prot, int flags, int fd, int64_t offset) {
    return shim_mmap_common(hint, length, prot, flags, fd, offset);
}
NA_SYSV_ABI int shim_munmap(void* address, size_t) {
    if (!address || address == reinterpret_cast<void*>(static_cast<uintptr_t>(-1))) return -1;
    return ::VirtualFree(address, 0, MEM_RELEASE) ? 0 : -1;
}
NA_SYSV_ABI int shim_mprotect(void* address, size_t length, int prot) {
    DWORD protection = PAGE_NOACCESS;
    if (prot & 0x4) protection = (prot & 0x2) ? PAGE_EXECUTE_READWRITE : PAGE_EXECUTE_READ;
    else if (prot & 0x2) protection = PAGE_READWRITE;
    else if (prot & 0x1) protection = PAGE_READONLY;
    DWORD old_protection = 0;
    return ::VirtualProtect(address, length, protection, &old_protection) ? 0 : -1;
}
NA_SYSV_ABI void* shim_mremap(void* old_address, size_t old_size, size_t new_size, int flags) {
    constexpr int kMremapMayMove = 1;
    constexpr int kMremapFixed = 2;
    constexpr size_t page = 4096;
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-memory] mremap request %p %zu -> %zu flags=0x%x\n",
                     old_address, old_size, new_size, flags);
    if (!old_address || old_size == 0 || new_size == 0 || (flags & kMremapFixed) != 0) {
        g_dummy_errno = 22;
        return reinterpret_cast<void*>(static_cast<uintptr_t>(-1));
    }
    if ((flags & kMremapMayMove) == 0) {
        g_dummy_errno = 12;
        return reinterpret_cast<void*>(static_cast<uintptr_t>(-1));
    }
    MEMORY_BASIC_INFORMATION region{};
    if (::VirtualQuery(old_address, &region, sizeof(region)) != sizeof(region) ||
        new_size > SIZE_MAX - (page - 1)) {
        g_dummy_errno = 12;
        return reinterpret_cast<void*>(static_cast<uintptr_t>(-1));
    }
    const size_t rounded = (new_size + page - 1) & ~(page - 1);
    void* replacement = ::VirtualAlloc(nullptr, rounded, MEM_RESERVE | MEM_COMMIT, region.Protect);
    if (!replacement) {
        g_dummy_errno = 12;
        return reinterpret_cast<void*>(static_cast<uintptr_t>(-1));
    }
    std::memcpy(replacement, old_address, std::min(old_size, new_size));
    if (!::VirtualFree(old_address, 0, MEM_RELEASE)) {
        ::VirtualFree(replacement, 0, MEM_RELEASE);
        g_dummy_errno = 22;
        return reinterpret_cast<void*>(static_cast<uintptr_t>(-1));
    }
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-memory] mremap %p %zu -> %p %zu flags=0x%x\n",
                     old_address, old_size, replacement, new_size, flags);
    return replacement;
}
NA_SYSV_ABI int shim_madvise(void*, size_t, int) { return 0; }
#endif
NA_SYSV_ABI int shim_vsnprintf(char* buf, size_t sz, const char* fmt, va_list ap) {
    return std::vsnprintf(buf, sz, fmt ? fmt : "", ap);
}
NA_SYSV_ABI int shim_snprintf(char* buf, size_t sz, const char* fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    const int result = std::vsnprintf(buf, sz, fmt ? fmt : "", ap);
    va_end(ap);
    return result;
}
NA_SYSV_ABI int shim_vsprintf(char* buf, const char* fmt, va_list ap) {
    return std::vsprintf(buf, fmt ? fmt : "", ap);
}
NA_SYSV_ABI int shim_sprintf(char* buf, const char* fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    const int result = std::vsprintf(buf, fmt ? fmt : "", ap);
    va_end(ap);
    return result;
}
NA_SYSV_ABI void* shim_fopen(const char* path, const char* mode) {
    if (!path || !mode) return nullptr;
    std::vector<uint8_t> bytes;
    if (copy_guest_file(path, bytes)) {
        std::FILE* file = std::tmpfile();
        if (!file) return nullptr;
        if (!bytes.empty() && std::fwrite(bytes.data(), 1, bytes.size(), file) != bytes.size()) {
            std::fclose(file);
            return nullptr;
        }
        std::rewind(file);
        if (std::getenv("NA_TRACE_NATIVE"))
            std::fprintf(stderr, "[na-vfs] fopen asset %s mode=%s\n", path, mode);
        return file;
    }
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-vfs] fopen host %s mode=%s\n", path, mode);
    if (is_guest_absolute_path(path)) { g_dummy_errno = 2; return nullptr; }
    return std::fopen(path, mode);
}
NA_SYSV_ABI size_t shim_fread(void* ptr, size_t size, size_t nmemb, void* stream) {
    return stream ? std::fread(ptr, size, nmemb, static_cast<std::FILE*>(stream)) : 0;
}
NA_SYSV_ABI int shim_fclose(void* stream) {
    return stream ? std::fclose(static_cast<std::FILE*>(stream)) : -1;
}
NA_SYSV_ABI int shim_fflush(void* stream) {
    // Bionic FILE objects embedded in an ELF are not compatible with the
    // Windows CRT's FILE layout.  Native Android libraries often flush the
    // built-in stdout/stderr objects during startup; handing those pointers
    // to msvcrt makes it treat guest memory as a Windows critical section.
    if (!stream) return std::fflush(nullptr);
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-stdio] ignored guest fflush stream=%p\n", stream);
    return 0;
}
NA_SYSV_ABI int shim_inflate_init2(z_streamp stream, int window_bits,
                                   const char* version, int stream_size) {
    return ::inflateInit2_(stream, window_bits, version, stream_size);
}
NA_SYSV_ABI int shim_inflate(z_streamp stream, int flush) {
    return ::inflate(stream, flush);
}
NA_SYSV_ABI int shim_inflate_end(z_streamp stream) {
    return ::inflateEnd(stream);
}
NA_SYSV_ABI int shim_fseek(void* stream, long offset, int whence) {
    return stream ? std::fseek(static_cast<std::FILE*>(stream), offset, whence) : -1;
}
NA_SYSV_ABI long shim_ftell(void* stream) {
    return stream ? std::ftell(static_cast<std::FILE*>(stream)) : -1;
}

NA_SYSV_ABI int shim_system_property_get(const char* name, char* value) {
    if (name && std::strcmp(name, "ro.build.version.sdk") == 0 && value) {
        std::strcpy(value, "34");
        return 2;
    }
    if (value) value[0] = '\0';
    return 0;
}

NA_SYSV_ABI int shim_android_log_write(int prio, const char* tag, const char* text) {
    if (text && std::strstr(text, "Assertion at threads.c") && std::getenv("NA_TRACE_NATIVE")) {
        std::fprintf(stderr, "[na-thread] assertion caller=%p frame=%p last_stack=%p..%p\n",
                     __builtin_return_address(0), __builtin_frame_address(0),
                     reinterpret_cast<void*>(g_last_stack_low.load(std::memory_order_relaxed)),
                     reinterpret_cast<void*>(g_last_stack_high.load(std::memory_order_relaxed)));
    }
    std::fprintf(stderr, "[AndroidLog/%d][%s] %s\n", prio, tag ? tag : "?", text ? text : "");
    return 0;
}

NA_SYSV_ABI int shim_android_log_print(int prio, const char* tag, const char* fmt, ...) {
    char message[4096]{};
    va_list ap;
    va_start(ap, fmt);
    const int result = std::vsnprintf(message, sizeof(message), fmt ? fmt : "", ap);
    va_end(ap);
    shim_android_log_write(prio, tag, message);
    return result;
}

constexpr uintptr_t kEglLibraryHandle = 0xE610;
constexpr uintptr_t kGlesLibraryHandle = 0xE620;

NA_SYSV_ABI void* shim_dlopen(const char* name, int) {
    if (!name) return nullptr;
    const std::string_view library(name);
    if (library == "libEGL.so" || library.ends_with("/libEGL.so")) {
        if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-jni] dlopen libEGL.so -> native EGL bridge\n");
        return reinterpret_cast<void*>(kEglLibraryHandle);
    }
    if (library == "libGLESv2.so" || library.ends_with("/libGLESv2.so")) {
        if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-jni] dlopen libGLESv2.so -> native GLES bridge\n");
        return reinterpret_cast<void*>(kGlesLibraryHandle);
    }
    return na_native_dlopen(name);
}
NA_SYSV_ABI void* shim_dlsym(void* handle, const char* name) {
    if (!name) return nullptr;
    const auto handle_value = reinterpret_cast<uintptr_t>(handle);
    if (handle_value == kEglLibraryHandle || handle_value == kGlesLibraryHandle) {
        const auto resolved = na::bionic::resolve_symbol(name);
        if (resolved.category != na::bionic::SymbolCategory::FallbackStub)
            return resolved.address;
        return nullptr;
    }
    if (handle) {
        if (const auto address = na_native_dlsym(handle, name))
            return reinterpret_cast<void*>(address);
        return nullptr;
    }
    return na::bionic::resolve_symbol(name).address;
}
NA_SYSV_ABI int shim_dlclose(void*) { return 0; }
NA_SYSV_ABI const char* shim_dlerror() { return nullptr; }

#if defined(_WIN32)
struct GuestThreadStart {
    void* (NA_SYSV_ABI *entry)(void*);
    void* argument;
    HANDLE handle;
};

DWORD WINAPI run_guest_thread(void* opaque) {
    auto* start = static_cast<GuestThreadStart*>(opaque);
    auto entry = start->entry;
    void* argument = start->argument;
    const HANDLE handle = start->handle;
    const DWORD thread_id = ::GetCurrentThreadId();
    {
        std::lock_guard lock(g_guest_threads_mutex);
        g_guest_thread_handles[thread_id] = handle;
    }
    std::free(start);
    void* result = entry ? entry(argument) : nullptr;
    for (int pass = 0; pass < 4; ++pass) {
        std::vector<std::pair<PthreadKeyDestructor, void*>> pending;
        {
            std::lock_guard lock(g_pthread_key_destructors_mutex);
            for (auto it = g_pthread_values.begin(); it != g_pthread_values.end();) {
                const auto destructor = g_pthread_key_destructors.find(it->first);
                void* value = it->second;
                if (destructor != g_pthread_key_destructors.end() && destructor->second && value)
                    pending.emplace_back(destructor->second, value);
                it = g_pthread_values.erase(it);
            }
        }
        if (pending.empty()) break;
        for (const auto& [destructor, value] : pending) destructor(value);
    }
    g_pthread_values.clear();
    {
        std::lock_guard lock(g_guest_threads_mutex);
        g_guest_thread_handles.erase(thread_id);
    }
    return static_cast<DWORD>(reinterpret_cast<uintptr_t>(result));
}

NA_SYSV_ABI int shim_pthread_create(void** thread, const void* attr,
                                    void* (NA_SYSV_ABI *entry)(void*), void* argument) {
    (void)attr;
    if (!thread || !entry) return 22;
    auto* start = static_cast<GuestThreadStart*>(std::malloc(sizeof(GuestThreadStart)));
    if (!start) return 12;
    *start = {entry, argument, nullptr};
    HANDLE handle = ::CreateThread(nullptr, 0, run_guest_thread, start, CREATE_SUSPENDED, nullptr);
    if (!handle) {
        std::free(start);
        return static_cast<int>(::GetLastError());
    }
    start->handle = handle;
    *thread = handle;
    if (::ResumeThread(handle) == static_cast<DWORD>(-1)) {
        std::free(start);
        ::CloseHandle(handle);
        return static_cast<int>(::GetLastError());
    }
    if (std::getenv("NA_TRACE_NATIVE"))
    {
        const uintptr_t caller = reinterpret_cast<uintptr_t>(__builtin_return_address(0));
        const auto* code = reinterpret_cast<const uint8_t*>(entry);
        std::fprintf(stderr,
                     "[na-thread] pthread_create start=%p arg=%p caller=%p handle=%p code=%02x%02x%02x%02x%02x%02x%02x%02x\n",
                     reinterpret_cast<void*>(entry), argument, reinterpret_cast<void*>(caller),
                     static_cast<void*>(handle), code[0], code[1], code[2], code[3],
                     code[4], code[5], code[6], code[7]);
        na_native_trace_guest_address(caller);
    }
    return 0;
}

NA_SYSV_ABI int shim_pthread_join(void* thread, void** result) {
    HANDLE handle = static_cast<HANDLE>(thread);
    if (!handle || ::WaitForSingleObject(handle, INFINITE) != WAIT_OBJECT_0) return 22;
    DWORD code = 0;
    const BOOL ok = ::GetExitCodeThread(handle, &code);
    ::CloseHandle(handle);
    if (ok && result) *result = reinterpret_cast<void*>(static_cast<uintptr_t>(code));
    return ok ? 0 : 22;
}

NA_SYSV_ABI int shim_pthread_detach(void* thread) {
    return thread && ::CloseHandle(static_cast<HANDLE>(thread)) ? 0 : 22;
}
NA_SYSV_ABI int shim_pthread_equal(void* a, void* b) { return a == b; }
NA_SYSV_ABI void* shim_pthread_self() {
    trace_guest_ebx("self enter", __builtin_return_address(0));
    std::lock_guard lock(g_guest_threads_mutex);
    const auto it = g_guest_thread_handles.find(::GetCurrentThreadId());
    void* result = it == g_guest_thread_handles.end() ? ::GetCurrentThread() : it->second;
    trace_guest_ebx("self exit", __builtin_return_address(0));
    return result;
}
#else
NA_SYSV_ABI int shim_pthread_create(void**, const void*, void* (*)(void*), void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_join(void*, void**) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_detach(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_equal(void* a, void* b) { return a == b; }
NA_SYSV_ABI void* shim_pthread_self() { return nullptr; }
#endif

NA_SYSV_ABI int shim_pthread_attr_init(void* attr) {
    trace_guest_ebx("attr_init enter", __builtin_return_address(0));
    if (!attr) return 22;
    std::memset(attr, 0, 36);
    std::lock_guard lock(g_guest_thread_attrs_mutex);
    g_guest_thread_stacks.erase(attr);
    trace_guest_ebx("attr_init exit", __builtin_return_address(0));
    return 0;
}
NA_SYSV_ABI int shim_pthread_attr_destroy(void* attr) {
    trace_guest_ebx("attr_destroy enter", __builtin_return_address(0));
    if (attr) {
        std::lock_guard lock(g_guest_thread_attrs_mutex);
        g_guest_thread_stacks.erase(attr);
    }
    trace_guest_ebx("attr_destroy exit", __builtin_return_address(0));
    return 0;
}
NA_SYSV_ABI int shim_pthread_attr_setdetachstate(void*, int) { return 0; }
NA_SYSV_ABI int shim_pthread_attr_getdetachstate(const void*, int* state) { if (state) *state = 0; return state ? 0 : 22; }
NA_SYSV_ABI int shim_pthread_attr_setstacksize(void*, size_t) { return 0; }
NA_SYSV_ABI int shim_pthread_attr_setschedparam(void*, const void*) { return 0; }
NA_SYSV_ABI int shim_pthread_getattr_np(void* thread, void* attr) {
    trace_guest_ebx("getattr enter", __builtin_return_address(0));
    if (!attr) return 22;
#if defined(_WIN32)
    ULONG_PTR low = 0, high = 0;
    HANDLE target = static_cast<HANDLE>(thread);
    if (!target) return 22;
    if (target == ::GetCurrentThread() || ::GetThreadId(target) == ::GetCurrentThreadId()) {
        using GetStackLimitsFn = void(WINAPI*)(ULONG_PTR*, ULONG_PTR*);
        const auto get_stack_limits = reinterpret_cast<GetStackLimitsFn>(
            ::GetProcAddress(::GetModuleHandleW(L"kernel32.dll"), "GetCurrentThreadStackLimits"));
        if (!get_stack_limits) return 38;
        get_stack_limits(&low, &high);
    } else {
        struct ThreadBasicInformationLocal {
            LONG exit_status;
            void* teb_base;
            struct { ULONG_PTR process; ULONG_PTR thread; } client_id;
            ULONG_PTR affinity_mask;
            LONG priority;
            LONG base_priority;
        } info{};
        using NtQueryInformationThreadFn = LONG(NTAPI*)(HANDLE, ULONG, void*, ULONG, ULONG*);
        const auto query_thread = reinterpret_cast<NtQueryInformationThreadFn>(
            ::GetProcAddress(::GetModuleHandleW(L"ntdll.dll"), "NtQueryInformationThread"));
        ULONG returned = 0;
        if (!query_thread || query_thread(target, 0, &info, sizeof(info), &returned) < 0 || !info.teb_base)
            return 22;
        const auto* tib = static_cast<const ULONG_PTR*>(info.teb_base);
        high = tib[1]; // NT_TIB.StackBase
        low = tib[2];  // NT_TIB.StackLimit
    }
    if (low == 0 || high <= low) return 22;
    g_last_stack_low.store(low, std::memory_order_relaxed);
    g_last_stack_high.store(high, std::memory_order_relaxed);
    {
        std::lock_guard lock(g_guest_thread_attrs_mutex);
        g_guest_thread_stacks[attr] = {reinterpret_cast<void*>(low), static_cast<size_t>(high - low)};
    }
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-thread] pthread_getattr_np thread=%p stack=%p..%p attr=%p current=%p\n",
                     thread, reinterpret_cast<void*>(low), reinterpret_cast<void*>(high), attr,
                     __builtin_frame_address(0));
    trace_guest_ebx("getattr exit", __builtin_return_address(0));
    return 0;
#else
    return ENOSYS;
#endif
}

#if defined(_WIN32)
struct GuestMutex {
    CRITICAL_SECTION lock{};
    GuestMutex() { ::InitializeCriticalSection(&lock); }
    ~GuestMutex() { ::DeleteCriticalSection(&lock); }
};
struct GuestCondition { CONDITION_VARIABLE condition = CONDITION_VARIABLE_INIT; };

template <typename T>
T* guest_sync_object(void* storage) {
    if (!storage) return nullptr;
    static std::mutex map_mutex;
    static std::unordered_map<void*, std::unique_ptr<T>> objects;
    std::lock_guard lock(map_mutex);
    auto it = objects.find(storage);
    if (it != objects.end()) return it->second.get();
    try {
        auto [inserted, _] = objects.emplace(storage, std::make_unique<T>());
        return inserted->second.get();
    } catch (...) {
        return nullptr;
    }
}

NA_SYSV_ABI int shim_pthread_mutex_init(void* mutex, const void*) {
    return guest_sync_object<GuestMutex>(mutex) ? 0 : 12;
}
NA_SYSV_ABI int shim_pthread_mutex_lock(void* mutex) {
    auto* value = guest_sync_object<GuestMutex>(mutex);
    if (!value) return 22;
    if (std::getenv("NA_TRACE_NATIVE")) {
        g_last_guest_mutex.store(reinterpret_cast<uintptr_t>(mutex), std::memory_order_relaxed);
        g_last_host_mutex.store(reinterpret_cast<uintptr_t>(value), std::memory_order_relaxed);
        g_last_host_critical_section.store(reinterpret_cast<uintptr_t>(&value->lock), std::memory_order_relaxed);
        g_last_mutex_caller.store(reinterpret_cast<uintptr_t>(__builtin_return_address(0)), std::memory_order_relaxed);
    }
    ::EnterCriticalSection(&value->lock);
    return 0;
}
NA_SYSV_ABI int shim_pthread_mutex_trylock(void* mutex) {
    auto* value = guest_sync_object<GuestMutex>(mutex);
    if (!value) return 22;
    return ::TryEnterCriticalSection(&value->lock) ? 0 : 16;
}
NA_SYSV_ABI int shim_pthread_mutex_unlock(void* mutex) {
    auto* value = guest_sync_object<GuestMutex>(mutex);
    if (!value) return 22;
    ::LeaveCriticalSection(&value->lock);
    return 0;
}
NA_SYSV_ABI int shim_pthread_mutex_destroy(void*) { return 0; }
NA_SYSV_ABI int shim_pthread_cond_init(void* cond, const void*) {
    return guest_sync_object<GuestCondition>(cond) ? 0 : 12;
}
NA_SYSV_ABI int shim_pthread_cond_destroy(void*) { return 0; }
NA_SYSV_ABI int shim_pthread_cond_signal(void* cond) {
    if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-sync] cond_signal %p\n", cond);
    auto* value = guest_sync_object<GuestCondition>(cond);
    if (!value) return 22;
    ::WakeConditionVariable(&value->condition);
    return 0;
}
NA_SYSV_ABI int shim_pthread_cond_broadcast(void* cond) {
    if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-sync] cond_broadcast %p\n", cond);
    auto* value = guest_sync_object<GuestCondition>(cond);
    if (!value) return 22;
    ::WakeAllConditionVariable(&value->condition);
    return 0;
}
NA_SYSV_ABI int shim_pthread_cond_wait(void* cond, void* mutex) {
    if (std::getenv("NA_TRACE_NATIVE")) std::fprintf(stderr, "[na-sync] cond_wait %p mutex=%p\n", cond, mutex);
    auto* c = guest_sync_object<GuestCondition>(cond);
    auto* m = guest_sync_object<GuestMutex>(mutex);
    if (!c || !m) return 22;
    return ::SleepConditionVariableCS(&c->condition, &m->lock, INFINITE) ? 0 : 22;
}
NA_SYSV_ABI int shim_pthread_cond_timedwait(void* cond, void* mutex, const int32_t* deadline) {
    auto* c = guest_sync_object<GuestCondition>(cond);
    auto* m = guest_sync_object<GuestMutex>(mutex);
    if (!c || !m) return 22;
    DWORD timeout = INFINITE;
    if (deadline) {
        const int64_t now = [] { FILETIME ft{}; ::GetSystemTimeAsFileTime(&ft); ULARGE_INTEGER u{}; u.LowPart=ft.dwLowDateTime; u.HighPart=ft.dwHighDateTime; return static_cast<int64_t>(u.QuadPart / 10000000ULL) - 11644473600LL; }();
        const int64_t seconds = static_cast<int64_t>(deadline[0]) - now;
        const int64_t millis = seconds * 1000 + deadline[1] / 1000000;
        timeout = millis <= 0 ? 0 : static_cast<DWORD>(std::min<int64_t>(millis, MAXDWORD - 1));
    }
    const BOOL woke = ::SleepConditionVariableCS(&c->condition, &m->lock, timeout);
    const DWORD error = woke ? ERROR_SUCCESS : ::GetLastError();
    static std::atomic<int> trace_count{0};
    if (std::getenv("NA_TRACE_NATIVE") && trace_count.fetch_add(1) < 16)
        std::fprintf(stderr, "[na-time] cond_timedwait deadline=%d.%09d timeout=%lu result=%s error=%lu\n",
                     deadline ? deadline[0] : -1, deadline ? deadline[1] : -1,
                     static_cast<unsigned long>(timeout), woke ? "wake" : "timeout",
                     static_cast<unsigned long>(error));
    if (woke) return 0;
    return error == ERROR_TIMEOUT ? 110 : 22;
}
NA_SYSV_ABI int shim_pthread_mutexattr_init(void* attr) { return attr ? 0 : 22; }
NA_SYSV_ABI int shim_pthread_mutexattr_destroy(void*) { return 0; }
NA_SYSV_ABI int shim_pthread_mutexattr_settype(void*, int) { return 0; }
NA_SYSV_ABI int shim_pthread_exit(void* result) { ::ExitThread(static_cast<DWORD>(reinterpret_cast<uintptr_t>(result))); return 0; }
NA_SYSV_ABI int shim_pthread_attr_getstack(const void* attr, void** address, size_t* size) {
    trace_guest_ebx("getstack enter", __builtin_return_address(0));
    if (!attr || !address || !size) return 22;
    if (std::getenv("NA_UNKNOWN_STACK_BOUNDS")) {
        *address = nullptr;
        *size = 0;
        if (std::getenv("NA_TRACE_NATIVE"))
            std::fprintf(stderr, "[na-thread] pthread_attr_getstack reporting unknown bounds attr=%p\n", attr);
        trace_guest_ebx("getstack exit", __builtin_return_address(0));
        return 0;
    }
    std::lock_guard lock(g_guest_thread_attrs_mutex);
    const auto it = g_guest_thread_stacks.find(attr);
    if (it == g_guest_thread_stacks.end()) return 22;
    *address = it->second.first;
    *size = it->second.second;
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-thread] pthread_attr_getstack attr=%p out_addr=%p out_size=%p stack=%p size=0x%zx current=%p\n",
                     attr, address, size, *address, *size, __builtin_frame_address(0));
    trace_guest_ebx("getstack exit", __builtin_return_address(0));
    return 0;
}
NA_SYSV_ABI int shim_pthread_kill(void*, int) { return 0; }
NA_SYSV_ABI int shim_sem_init(void* sem, int, unsigned int value) {
    if (!guest_semaphore(sem, value)) return 12;
    return 0;
}
NA_SYSV_ABI int shim_sem_destroy(void* sem) {
    std::lock_guard lock(g_guest_semaphores_mutex);
    auto it = g_guest_semaphores.find(sem);
    if (it == g_guest_semaphores.end()) return 22;
    ::CloseHandle(it->second->handle);
    g_guest_semaphores.erase(it);
    return 0;
}
NA_SYSV_ABI int shim_sem_post(void* sem) {
    auto* value = guest_semaphore(sem);
    if (!value || !::ReleaseSemaphore(value->handle, 1, nullptr)) return 75;
    ::InterlockedIncrement(&value->count);
    return 0;
}
NA_SYSV_ABI int shim_sem_wait(void* sem) {
    auto* value = guest_semaphore(sem);
    if (!value || ::WaitForSingleObject(value->handle, INFINITE) != WAIT_OBJECT_0) return 22;
    ::InterlockedDecrement(&value->count);
    return 0;
}
NA_SYSV_ABI int shim_sem_trywait(void* sem) {
    auto* value = guest_semaphore(sem);
    if (!value) return 22;
    const DWORD result = ::WaitForSingleObject(value->handle, 0);
    if (result == WAIT_OBJECT_0) { ::InterlockedDecrement(&value->count); return 0; }
    return result == WAIT_TIMEOUT ? 11 : 22;
}
NA_SYSV_ABI int shim_sem_timedwait(void* sem, const int32_t* deadline) {
    auto* value = guest_semaphore(sem);
    if (!value) return 22;
    DWORD timeout = INFINITE;
    if (deadline) {
        FILETIME ft{}; ::GetSystemTimeAsFileTime(&ft);
        ULARGE_INTEGER ticks{}; ticks.LowPart = ft.dwLowDateTime; ticks.HighPart = ft.dwHighDateTime;
        const int64_t now = static_cast<int64_t>(ticks.QuadPart / 10000000ULL) - 11644473600LL;
        const int64_t ms = (static_cast<int64_t>(deadline[0]) - now) * 1000 + deadline[1] / 1000000;
        timeout = ms <= 0 ? 0 : static_cast<DWORD>(std::min<int64_t>(ms, MAXDWORD - 1));
    }
    const DWORD result = ::WaitForSingleObject(value->handle, timeout);
    if (result == WAIT_OBJECT_0) { ::InterlockedDecrement(&value->count); return 0; }
    return result == WAIT_TIMEOUT ? 110 : 22;
}
NA_SYSV_ABI int shim_sem_getvalue(void* sem, int* out) {
    auto* value = guest_semaphore(sem);
    if (!value || !out) return 22;
    *out = ::InterlockedCompareExchange(&value->count, 0, 0);
    return 0;
}
#else
NA_SYSV_ABI int shim_pthread_mutex_init(void*, const void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_mutex_lock(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_mutex_unlock(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_mutex_destroy(void*) { return 0; }
NA_SYSV_ABI int shim_pthread_mutex_trylock(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_cond_init(void*, const void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_cond_destroy(void*) { return 0; }
NA_SYSV_ABI int shim_pthread_cond_signal(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_cond_broadcast(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_cond_wait(void*, void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_cond_timedwait(void*, void*, const int32_t*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_mutexattr_init(void*) { return 0; }
NA_SYSV_ABI int shim_pthread_mutexattr_destroy(void*) { return 0; }
NA_SYSV_ABI int shim_pthread_mutexattr_settype(void*, int) { return 0; }
NA_SYSV_ABI int shim_pthread_exit(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_attr_getstack(const void*, void**, size_t*) { return ENOSYS; }
NA_SYSV_ABI int shim_pthread_kill(void*, int) { return ENOSYS; }
NA_SYSV_ABI int shim_sem_init(void*, int, unsigned int) { return ENOSYS; }
NA_SYSV_ABI int shim_sem_destroy(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_sem_post(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_sem_wait(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_sem_trywait(void*) { return ENOSYS; }
NA_SYSV_ABI int shim_sem_timedwait(void*, const int32_t*) { return ENOSYS; }
NA_SYSV_ABI int shim_sem_getvalue(void*, int*) { return ENOSYS; }
#endif

NA_SYSV_ABI int shim_pthread_key_create(uint32_t* key, PthreadKeyDestructor destructor) {
    if (!key) return 22;
    const uint32_t created = g_next_pthread_key.fetch_add(1, std::memory_order_relaxed);
    {
        std::lock_guard lock(g_pthread_key_destructors_mutex);
        g_pthread_key_destructors[created] = destructor;
    }
    *key = created;
    static std::atomic<int> trace_count{0};
    if (std::getenv("NA_TRACE_NATIVE") && trace_count.fetch_add(1) < 16)
        std::fprintf(stderr, "[na-thread] pthread_key_create key=%u destructor=%p\n",
                     created, reinterpret_cast<void*>(destructor));
    return 0;
}
NA_SYSV_ABI int shim_pthread_key_delete(uint32_t key) {
    std::lock_guard lock(g_pthread_key_destructors_mutex);
    g_pthread_key_destructors.erase(key);
    g_pthread_values.erase(key);
    return 0;
}
NA_SYSV_ABI void* shim_pthread_getspecific(uint32_t key) {
    const auto it = g_pthread_values.find(key);
    return it == g_pthread_values.end() ? nullptr : it->second;
}
NA_SYSV_ABI int shim_pthread_setspecific(uint32_t key, const void* value) {
    try {
        g_pthread_values[key] = const_cast<void*>(value);
        return 0;
    } catch (...) {
        return 12;
    }
}
NA_SYSV_ABI int shim_pthread_once(int* ctrl, void(NA_SYSV_ABI *init_fn)()) {
    if (!ctrl) return 22;
    static std::atomic<int> trace_count{0};
    const bool trace = std::getenv("NA_TRACE_NATIVE") && trace_count.fetch_add(1) < 128;
    const uintptr_t caller = trace ? reinterpret_cast<uintptr_t>(__builtin_return_address(0)) : 0;
    if (trace) {
        std::fprintf(stderr, "[na-thread] pthread_once ctrl=%p state=%d init=%p caller=%p\n",
                     static_cast<void*>(ctrl), *ctrl, reinterpret_cast<void*>(init_fn),
                     reinterpret_cast<void*>(caller));
        na_native_trace_guest_address(caller);
    }
    std::shared_ptr<std::once_flag> once;
    {
        std::lock_guard lock(g_guest_once_mutex);
        auto& slot = g_guest_once_flags[ctrl];
        if (!slot) slot = std::make_shared<std::once_flag>();
        once = slot;
    }
    try {
        std::call_once(*once, [ctrl, init_fn] {
            if (init_fn) init_fn();
            *ctrl = 1;
        });
        if (trace) std::fprintf(stderr, "[na-thread] pthread_once done ctrl=%p state=%d\n",
                                static_cast<void*>(ctrl), *ctrl);
        return 0;
    } catch (...) {
        return 22;
    }
}

NA_SYSV_ABI double shim_sin(double x) { return std::sin(x); }
NA_SYSV_ABI float shim_sinf(float x) { return std::sin(x); }
NA_SYSV_ABI double shim_cos(double x) { return std::cos(x); }
NA_SYSV_ABI float shim_cosf(float x) { return std::cos(x); }
NA_SYSV_ABI double shim_sqrt(double x) { return std::sqrt(x); }
NA_SYSV_ABI float shim_sqrtf(float x) { return std::sqrt(x); }
NA_SYSV_ABI double shim_pow(double a, double b) { return std::pow(a, b); }
NA_SYSV_ABI float shim_powf(float a, float b) { return std::pow(a, b); }
NA_SYSV_ABI double shim_ldexp(double x, int exp) { return std::ldexp(x, exp); }
NA_SYSV_ABI double shim_floor(double x) { return std::floor(x); }
NA_SYSV_ABI double shim_ceil(double x) { return std::ceil(x); }

NA_SYSV_ABI int shim_cxa_atexit(void (*)(void*), void*, void*) { return 0; }
NA_SYSV_ABI void shim_cxa_finalize(void*) {}
NA_SYSV_ABI int shim_cxa_guard_acquire(uint64_t* g) {
    if (!g) return 0;
    static std::atomic<int> trace_count{0};
    const bool trace = std::getenv("NA_TRACE_NATIVE") && trace_count.fetch_add(1) < 16;
    std::unique_lock lock(g_guest_cxa_guard_mutex);
    auto& slot = g_guest_cxa_guards[g];
    if (!slot) slot = std::make_unique<GuestCxaGuard>();
    GuestCxaGuard& state = *slot;
    if ((*g & 0xffu) != 0) {
        if (trace) std::fprintf(stderr, "[na-cxx] guard_acquire %p initialized\n", static_cast<void*>(g));
        return 0;
    }
    while (state.initializing) {
        if (state.owner == std::this_thread::get_id()) {
            if (trace) std::fprintf(stderr, "[na-cxx] guard_acquire %p recursive\n", static_cast<void*>(g));
            return 0;
        }
        state.condition.wait(lock);
        if ((*g & 0xffu) != 0) return 0;
    }
    state.initializing = true;
    state.owner = std::this_thread::get_id();
    *g = (*g & ~uint64_t{0xff00}) | uint64_t{0x100};
    if (trace) std::fprintf(stderr, "[na-cxx] guard_acquire %p initialize\n", static_cast<void*>(g));
    return 1;
}
NA_SYSV_ABI void shim_cxa_guard_release(uint64_t* g) {
    if (!g) return;
    static std::atomic<int> trace_count{0};
    const bool trace = std::getenv("NA_TRACE_NATIVE") && trace_count.fetch_add(1) < 16;
    std::lock_guard lock(g_guest_cxa_guard_mutex);
    const auto it = g_guest_cxa_guards.find(g);
    if (it == g_guest_cxa_guards.end()) {
        *g = (*g & ~uint64_t{0xff00}) | uint64_t{1};
        return;
    }
    it->second->initializing = false;
    it->second->owner = {};
    *g = (*g & ~uint64_t{0xff00}) | uint64_t{1};
    if (trace) std::fprintf(stderr, "[na-cxx] guard_release %p\n", static_cast<void*>(g));
    it->second->condition.notify_all();
}
NA_SYSV_ABI void shim_cxa_guard_abort(uint64_t* g) {
    if (!g) return;
    std::lock_guard lock(g_guest_cxa_guard_mutex);
    const auto it = g_guest_cxa_guards.find(g);
    if (it == g_guest_cxa_guards.end()) return;
    it->second->initializing = false;
    it->second->owner = {};
    *g &= ~uint64_t{0xff00};
    it->second->condition.notify_all();
}

NA_SYSV_ABI int32_t shim_native_window_width(void*) { return 820; }
NA_SYSV_ABI int32_t shim_native_window_height(void*) { return 540; }
struct NativeWindowHandle { uint32_t magic = 0x4e41574e; };
NativeWindowHandle g_native_window;
NA_SYSV_ABI void* shim_native_window_from_surface(void*, void*) {
    if (std::getenv("NA_TRACE_NATIVE"))
        std::fprintf(stderr, "[na-native] ANativeWindow_fromSurface -> %p\n", static_cast<void*>(&g_native_window));
    return &g_native_window;
}
NA_SYSV_ABI void shim_native_window_acquire(void*) {}
NA_SYSV_ABI int32_t shim_native_window_set_geom(void*, int32_t, int32_t, int32_t) { return 0; }
NA_SYSV_ABI void shim_native_window_release(void*) {}

NA_SYSV_ABI void* shim_looper_prepare(int) { return reinterpret_cast<void*>(0x4001); }
NA_SYSV_ABI int32_t shim_looper_poll_all(int, int*, int*, void**) { return -1; }
NA_SYSV_ABI void* shim_config_new() { return reinterpret_cast<void*>(0x4002); }
NA_SYSV_ABI void shim_config_from_asset_manager(void*, void*) {}
NA_SYSV_ABI void shim_config_delete(void*) {}

NA_SYSV_ABI intptr_t shim_fallback_stub() { return 0; }

struct SymbolEntry {
    const char* name;
    void* addr;
    na::bionic::SymbolCategory cat;
};

#define SYM_ENTRY(fn, ptr, category) \
    SymbolEntry { fn, reinterpret_cast<void*>(ptr), na::bionic::SymbolCategory::category }

const SymbolEntry kBuiltinSymbols[] = {
    SYM_ENTRY("malloc", &shim_malloc, Memory),
    SYM_ENTRY("calloc", &shim_calloc, Memory),
    SYM_ENTRY("realloc", &shim_realloc, Memory),
    SYM_ENTRY("free", &shim_free, Memory),
    SYM_ENTRY("memalign", &shim_memalign, Memory),
    SYM_ENTRY("_Znwj", &shim_operator_new, CxxAbi),
    SYM_ENTRY("_Znaj", &shim_operator_new_array, CxxAbi),
    SYM_ENTRY("_ZdlPv", &shim_operator_delete, CxxAbi),
    SYM_ENTRY("_ZdaPv", &shim_operator_delete, CxxAbi),
    SYM_ENTRY("abort", &shim_abort, Memory),
    SYM_ENTRY("raise", &shim_raise, Memory),
    SYM_ENTRY("__errno", &shim_errno, Memory),
    SYM_ENTRY("__page_size", &g_android_page_size, Memory),
    SYM_ENTRY("__stack_chk_guard", &g_stack_chk_guard, Memory),
    SYM_ENTRY("__stack_chk_fail", &shim_stack_chk_fail, Memory),
    SYM_ENTRY("getenv", &shim_getenv, Memory),
    SYM_ENTRY("qsort", &shim_qsort, Memory),

    SYM_ENTRY("memcpy", &shim_memcpy, String),
    SYM_ENTRY("__memcpy_chk", &shim_memcpy_chk, String),
    SYM_ENTRY("memmove", &shim_memmove, String),
    SYM_ENTRY("memset", &shim_memset, String),
    SYM_ENTRY("memcmp", &shim_memcmp, String),
    SYM_ENTRY("memchr", &shim_memchr, String),
    SYM_ENTRY("vasprintf", &shim_vasprintf, String),
    SYM_ENTRY("strlen", &shim_strlen, String),
    SYM_ENTRY("strdup", &shim_strdup, String),
    SYM_ENTRY("strcasecmp", &shim_strcasecmp, String),
    SYM_ENTRY("strncasecmp", &shim_strncasecmp, String),
    SYM_ENTRY("strcmp", &shim_strcmp, String),
    SYM_ENTRY("strncmp", &shim_strncmp, String),
    SYM_ENTRY("strcpy", &shim_strcpy, String),
    SYM_ENTRY("strncpy", &shim_strncpy, String),
    SYM_ENTRY("strcat", &shim_strcat, String),
    SYM_ENTRY("strchr", &shim_strchr, String),
    SYM_ENTRY("strrchr", &shim_strrchr, String),
    SYM_ENTRY("strstr", &shim_strstr, String),
    SYM_ENTRY("strtok_r", &shim_strtok_r, String),
    SYM_ENTRY("strsep", &shim_strsep, String),
    SYM_ENTRY("strtol", &shim_strtol, String),
    SYM_ENTRY("strtoull", &shim_strtoull, String),

    SYM_ENTRY("puts", &shim_puts, Io),
    SYM_ENTRY("atoi", &shim_atoi, Io),
    SYM_ENTRY("sysconf", &shim_sysconf, Io),
    SYM_ENTRY("getdtablesize", &shim_getdtablesize, Io),
    SYM_ENTRY("gettimeofday", &shim_gettimeofday, Io),
    SYM_ENTRY("clock_gettime", &shim_clock_gettime, Io),
    SYM_ENTRY("time", &shim_time, Io),
    SYM_ENTRY("getpid", &shim_getpid, Threading),
    SYM_ENTRY("gettid", &shim_gettid, Threading),
    SYM_ENTRY("sched_yield", &shim_sched_yield, Threading),
    SYM_ENTRY("usleep", &shim_usleep, Threading),
    SYM_ENTRY("nanosleep", &shim_nanosleep, Threading),
    SYM_ENTRY("open", &shim_open, Io),
    SYM_ENTRY("open64", &shim_open, Io),
    SYM_ENTRY("__open_2", &shim_open, Io),
    SYM_ENTRY("fcntl", &shim_fcntl, Io),
    SYM_ENTRY("read", &shim_read, Io),
    SYM_ENTRY("close", &shim_close, Io),
    SYM_ENTRY("lseek", &shim_lseek, Io),
    SYM_ENTRY("lseek64", &shim_lseek64, Io),
    SYM_ENTRY("access", &shim_access, Io),
    SYM_ENTRY("readlink", &shim_readlink, Io),
    SYM_ENTRY("getcwd", &shim_getcwd, Io),
    SYM_ENTRY("stat", &shim_stat, Io),
    SYM_ENTRY("stat64", &shim_stat, Io),
    SYM_ENTRY("statfs", &shim_statfs, Io),
    SYM_ENTRY("fstat", &shim_fstat, Io),
    SYM_ENTRY("fstat64", &shim_fstat, Io),
#if defined(_WIN32)
    SYM_ENTRY("mmap", &shim_mmap, Memory),
    SYM_ENTRY("mmap64", &shim_mmap64, Memory),
    SYM_ENTRY("munmap", &shim_munmap, Memory),
    SYM_ENTRY("mprotect", &shim_mprotect, Memory),
    SYM_ENTRY("mremap", &shim_mremap, Memory),
    SYM_ENTRY("madvise", &shim_madvise, Memory),
#endif
    SYM_ENTRY("vsnprintf", &shim_vsnprintf, Io),
    SYM_ENTRY("snprintf", &shim_snprintf, Io),
    SYM_ENTRY("vsprintf", &shim_vsprintf, Io),
    SYM_ENTRY("sprintf", &shim_sprintf, Io),
    SYM_ENTRY("fopen", &shim_fopen, Io),
    SYM_ENTRY("fread", &shim_fread, Io),
    SYM_ENTRY("fclose", &shim_fclose, Io),
    SYM_ENTRY("fflush", &shim_fflush, Io),
    SYM_ENTRY("fseek", &shim_fseek, Io),
    SYM_ENTRY("ftell", &shim_ftell, Io),
    SYM_ENTRY("inflateInit2_", &shim_inflate_init2, Io),
    SYM_ENTRY("inflate", &shim_inflate, Io),
    SYM_ENTRY("inflateEnd", &shim_inflate_end, Io),
    SYM_ENTRY("__system_property_get", &shim_system_property_get, AndroidLog),
    SYM_ENTRY("__android_log_write", &shim_android_log_write, AndroidLog),
    SYM_ENTRY("__android_log_print", &shim_android_log_print, AndroidLog),

    SYM_ENTRY("dlopen", &shim_dlopen, DynamicLinker),
    SYM_ENTRY("dlsym", &shim_dlsym, DynamicLinker),
    SYM_ENTRY("dlclose", &shim_dlclose, DynamicLinker),
    SYM_ENTRY("dlerror", &shim_dlerror, DynamicLinker),

    SYM_ENTRY("pthread_create", &shim_pthread_create, Threading),
    SYM_ENTRY("pthread_join", &shim_pthread_join, Threading),
    SYM_ENTRY("pthread_detach", &shim_pthread_detach, Threading),
    SYM_ENTRY("pthread_equal", &shim_pthread_equal, Threading),
    SYM_ENTRY("pthread_self", &shim_pthread_self, Threading),
    SYM_ENTRY("pthread_attr_init", &shim_pthread_attr_init, Threading),
    SYM_ENTRY("pthread_attr_destroy", &shim_pthread_attr_destroy, Threading),
    SYM_ENTRY("pthread_attr_setdetachstate", &shim_pthread_attr_setdetachstate, Threading),
    SYM_ENTRY("pthread_attr_getdetachstate", &shim_pthread_attr_getdetachstate, Threading),
    SYM_ENTRY("pthread_attr_setstacksize", &shim_pthread_attr_setstacksize, Threading),
    SYM_ENTRY("pthread_attr_setschedparam", &shim_pthread_attr_setschedparam, Threading),
    SYM_ENTRY("pthread_getattr_np", &shim_pthread_getattr_np, Threading),
    SYM_ENTRY("pthread_attr_getstack", &shim_pthread_attr_getstack, Threading),
    SYM_ENTRY("pthread_mutexattr_init", &shim_pthread_mutexattr_init, Threading),
    SYM_ENTRY("pthread_mutexattr_destroy", &shim_pthread_mutexattr_destroy, Threading),
    SYM_ENTRY("pthread_mutexattr_settype", &shim_pthread_mutexattr_settype, Threading),
    SYM_ENTRY("pthread_mutex_trylock", &shim_pthread_mutex_trylock, Threading),
    SYM_ENTRY("pthread_cond_init", &shim_pthread_cond_init, Threading),
    SYM_ENTRY("pthread_cond_destroy", &shim_pthread_cond_destroy, Threading),
    SYM_ENTRY("pthread_cond_signal", &shim_pthread_cond_signal, Threading),
    SYM_ENTRY("pthread_cond_broadcast", &shim_pthread_cond_broadcast, Threading),
    SYM_ENTRY("pthread_cond_wait", &shim_pthread_cond_wait, Threading),
    SYM_ENTRY("pthread_cond_timedwait", &shim_pthread_cond_timedwait, Threading),
    SYM_ENTRY("pthread_cond_timedwait_relative_np", &shim_pthread_cond_timedwait, Threading),
    SYM_ENTRY("pthread_exit", &shim_pthread_exit, Threading),
    SYM_ENTRY("pthread_kill", &shim_pthread_kill, Threading),
    SYM_ENTRY("pthread_mutex_init", &shim_pthread_mutex_init, Threading),
    SYM_ENTRY("pthread_mutex_lock", &shim_pthread_mutex_lock, Threading),
    SYM_ENTRY("pthread_mutex_unlock", &shim_pthread_mutex_unlock, Threading),
    SYM_ENTRY("pthread_mutex_destroy", &shim_pthread_mutex_destroy, Threading),
    SYM_ENTRY("pthread_key_create", &shim_pthread_key_create, Threading),
    SYM_ENTRY("pthread_key_delete", &shim_pthread_key_delete, Threading),
    SYM_ENTRY("pthread_getspecific", &shim_pthread_getspecific, Threading),
    SYM_ENTRY("pthread_setspecific", &shim_pthread_setspecific, Threading),
    SYM_ENTRY("pthread_once", &shim_pthread_once, Threading),
    SYM_ENTRY("sem_init", &shim_sem_init, Threading),
    SYM_ENTRY("sem_destroy", &shim_sem_destroy, Threading),
    SYM_ENTRY("sem_post", &shim_sem_post, Threading),
    SYM_ENTRY("sem_wait", &shim_sem_wait, Threading),
    SYM_ENTRY("sem_trywait", &shim_sem_trywait, Threading),
    SYM_ENTRY("sem_timedwait", &shim_sem_timedwait, Threading),
    SYM_ENTRY("sem_getvalue", &shim_sem_getvalue, Threading),

    SYM_ENTRY("sin", &shim_sin, Math),
    SYM_ENTRY("sinf", &shim_sinf, Math),
    SYM_ENTRY("cos", &shim_cos, Math),
    SYM_ENTRY("cosf", &shim_cosf, Math),
    SYM_ENTRY("sqrt", &shim_sqrt, Math),
    SYM_ENTRY("sqrtf", &shim_sqrtf, Math),
    SYM_ENTRY("pow", &shim_pow, Math),
    SYM_ENTRY("powf", &shim_powf, Math),
    SYM_ENTRY("ldexp", &shim_ldexp, Math),
    SYM_ENTRY("floor", &shim_floor, Math),
    SYM_ENTRY("ceil", &shim_ceil, Math),

    SYM_ENTRY("__cxa_atexit", &shim_cxa_atexit, CxxAbi),
    SYM_ENTRY("__cxa_finalize", &shim_cxa_finalize, CxxAbi),
    SYM_ENTRY("__cxa_guard_acquire", &shim_cxa_guard_acquire, CxxAbi),
    SYM_ENTRY("__cxa_guard_release", &shim_cxa_guard_release, CxxAbi),
    SYM_ENTRY("__cxa_guard_abort", &shim_cxa_guard_abort, CxxAbi),

    SYM_ENTRY("ANativeWindow_getWidth", &shim_native_window_width, GraphicsStub),
    SYM_ENTRY("ANativeWindow_getHeight", &shim_native_window_height, GraphicsStub),
    SYM_ENTRY("ANativeWindow_fromSurface", &shim_native_window_from_surface, GraphicsStub),
    SYM_ENTRY("ANativeWindow_acquire", &shim_native_window_acquire, GraphicsStub),
    SYM_ENTRY("ANativeWindow_setBuffersGeometry", &shim_native_window_set_geom, GraphicsStub),
    SYM_ENTRY("ANativeWindow_release", &shim_native_window_release, GraphicsStub),
    SYM_ENTRY("ALooper_prepare", &shim_looper_prepare, Threading),
    SYM_ENTRY("ALooper_pollAll", &shim_looper_poll_all, Threading),
    SYM_ENTRY("AConfiguration_new", &shim_config_new, GraphicsStub),
    SYM_ENTRY("AConfiguration_fromAssetManager", &shim_config_from_asset_manager, GraphicsStub),
    SYM_ENTRY("AConfiguration_delete", &shim_config_delete, GraphicsStub),
};

#undef SYM_ENTRY

} // namespace

extern "C" void na_native_trace_last_sync_lock() noexcept {
    if (!std::getenv("NA_TRACE_NATIVE")) return;
    std::fprintf(stderr,
                 "[na-sync] last lock guest=%p host=%p critical_section=%p caller=%p\n",
                 reinterpret_cast<void*>(g_last_guest_mutex.load(std::memory_order_relaxed)),
                 reinterpret_cast<void*>(g_last_host_mutex.load(std::memory_order_relaxed)),
                 reinterpret_cast<void*>(g_last_host_critical_section.load(std::memory_order_relaxed)),
                 reinterpret_cast<void*>(g_last_mutex_caller.load(std::memory_order_relaxed)));
}

namespace na::bionic {

ResolvedSymbol resolve_symbol(const char* name) noexcept {
    if (name != nullptr) {
        const std::string_view sv(name);
        if (sv == "_ctype_")
            return ResolvedSymbol{const_cast<unsigned char**>(android_ctype_pointer()), SymbolCategory::Io};
        if (sv == "_tolower_tab_")
            return ResolvedSymbol{const_cast<unsigned char**>(android_tolower_pointer()), SymbolCategory::Io};
        for (const auto& entry : kBuiltinSymbols) {
            if (sv == entry.name) {
                return ResolvedSymbol{entry.addr, entry.cat};
            }
        }
        if (void* asset_addr = na::assets::resolve_asset_symbol(name)) {
            return ResolvedSymbol{asset_addr, SymbolCategory::Io};
        }
        if (void* gles_addr = na::gles::resolve_gles_symbol(name)) {
            return ResolvedSymbol{gles_addr, SymbolCategory::GraphicsStub};
        }
        if (void* input_addr = na::input::resolve_input_symbol(name)) {
            return ResolvedSymbol{input_addr, SymbolCategory::GraphicsStub};
        }
        if (void* audio_addr = na::audio::resolve_audio_symbol(name)) {
            return ResolvedSymbol{audio_addr, SymbolCategory::Io};
        }
#if defined(_WIN32) && defined(__i386__)
        // Android's C runtime exports many ISO C entry points under the same
        // names as the Windows CRT. Reuse those where the ABI matches (i686
        // cdecl) instead of routing an otherwise valid import to a no-op.
        if (HMODULE crt = ::GetModuleHandleW(L"msvcrt.dll")) {
            if (FARPROC proc = ::GetProcAddress(crt, name)) {
                return ResolvedSymbol{reinterpret_cast<void*>(proc), SymbolCategory::Io};
            }
        }
#endif
    }
    return ResolvedSymbol{
        reinterpret_cast<void*>(&shim_fallback_stub),
        SymbolCategory::FallbackStub,
    };
}

} // namespace na::bionic
