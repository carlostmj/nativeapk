#include "na_arm64.hpp"
#include "na_assets.hpp"
#include "na_elf_types.hpp"
#include "na_gles.hpp"
#include "na_native.h"

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

#ifdef NA_HAS_DYNARMIC
#include <dynarmic/interface/A64/a64.h>
#include <dynarmic/interface/A64/config.h>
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
    uint8_t* image = nullptr;
    size_t image_size = 0;
    uint64_t base_va = kImageBaseVa;
    std::vector<uint8_t> heap;
    size_t heap_bump = 16;
    std::vector<uint8_t> stack;
    std::vector<std::string> trampolines;
    std::unordered_map<uint64_t, void*> host_handles;
    uint64_t next_host_handle = 0x5000'0000ULL;

    Arm64GuestEnv(uint8_t* img, size_t sz, uint64_t base)
        : image(img), image_size(sz), base_va(base), heap(kHeapSize, 0), stack(kStackSize, 0) {}

    void* translate_ptr(uint64_t va, size_t len = 1) noexcept {
        if (va >= base_va && va + len <= base_va + image_size) {
            return image + (va - base_va);
        }
        if (va >= kHeapBaseVa && va + len <= kHeapBaseVa + heap.size()) {
            return heap.data() + (va - kHeapBaseVa);
        }
        if (va >= kStackBaseVa && va + len <= kStackBaseVa + stack.size()) {
            return stack.data() + (va - kStackBaseVa);
        }
        return nullptr;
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
        const size_t aligned = (bytes + 15) & ~size_t(15);
        if (heap_bump + aligned > heap.size()) return 0;
        const uint64_t addr = kHeapBaseVa + heap_bump;
        heap_bump += aligned;
        return addr;
    }

    template <typename FnPtr>
    FnPtr sysv_proc(void* raw) noexcept {
        return reinterpret_cast<FnPtr>(reinterpret_cast<uintptr_t>(raw));
    }

    void dispatch_extern(const std::string& sym, Arm64CpuState& cpu) noexcept {
        ++cpu.extern_calls;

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
    uint32_t extern_calls = 0;
    static constexpr uint32_t kReturnSvc = 0xFFFF;
    static constexpr uint32_t kRetInsn = 0xD65F03C0;

    explicit DynarmicCallbacks(Arm64GuestEnv& e) : env(e) {}
    std::optional<uint32_t> MemoryReadCode(uint64_t va) override {
        if (va >= kTrampolineBaseVa && va < kTrampolineBaseVa + env.trampolines.size() * 8ULL) {
            const uint64_t offset = va - kTrampolineBaseVa;
            const uint32_t slot = static_cast<uint32_t>(offset / 8);
            if ((offset & 4) != 0) return kRetInsn;
            return 0xD4000001U | ((slot + 1) << 5); // SVC #id, followed by RET
        }
        if (va == env.base_va + env.image_size) return 0xD4000001U | (kReturnSvc << 5);
        uint64_t word = 0;
        if (!env.read_mem(va, 4, word)) return std::nullopt;
        return static_cast<uint32_t>(word);
    }
    uint8_t MemoryRead8(uint64_t a) override { uint64_t v=0; env.read_mem(a,1,v); return static_cast<uint8_t>(v); }
    uint16_t MemoryRead16(uint64_t a) override { uint64_t v=0; env.read_mem(a,2,v); return static_cast<uint16_t>(v); }
    uint32_t MemoryRead32(uint64_t a) override { uint64_t v=0; env.read_mem(a,4,v); return static_cast<uint32_t>(v); }
    uint64_t MemoryRead64(uint64_t a) override { uint64_t v=0; env.read_mem(a,8,v); return v; }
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
    void InterpreterFallback(uint64_t, size_t) override { if (jit) jit->HaltExecution(Dynarmic::HaltReason::MemoryAbort); }
    void CallSVC(uint32_t swi) override {
        if (!jit) return;
        if (swi == kReturnSvc) { jit->HaltExecution(); return; }
        if (swi == 0 || swi > env.trampolines.size()) { jit->HaltExecution(Dynarmic::HaltReason::MemoryAbort); return; }
        ++extern_calls;
        Arm64CpuState cpu{};
        const auto regs = jit->GetRegisters();
        std::copy(regs.begin(), regs.end(), cpu.x.begin());
        cpu.sp = jit->GetSP();
        env.dispatch_extern(env.trampolines[swi - 1], cpu);
        jit->SetRegisters(cpu.x);
    }
    void ExceptionRaised(uint64_t, Dynarmic::A64::Exception) override { if (jit) jit->HaltExecution(Dynarmic::HaltReason::MemoryAbort); }
    void AddTicks(uint64_t n) override { ticks += n; }
    uint64_t GetTicksRemaining() override { return 1000000000ULL - ticks; }
    uint64_t GetCNTPCT() override { return ticks; }
};

uint64_t exec_dynarmic(Arm64GuestEnv& env, Arm64CpuState& cpu) {
    DynarmicCallbacks callbacks(env);
    Dynarmic::A64::UserConfig config{&callbacks};
    config.enable_cycle_counting = false;
    Dynarmic::A64::Jit jit(config);
    callbacks.jit = &jit;
    jit.SetRegisters(cpu.x);
    jit.SetSP(cpu.sp ? cpu.sp : kStackBaseVa + kStackSize - 64);
    jit.SetPC(cpu.pc);
    jit.SetRegister(30, env.base_va + env.image_size);
    jit.Run();
    cpu.x = jit.GetRegisters();
    cpu.sp = jit.GetSP();
    cpu.pc = jit.GetPC();
    cpu.steps_executed = static_cast<uint32_t>(std::min<uint64_t>(callbacks.ticks, UINT32_MAX));
    cpu.extern_calls = callbacks.extern_calls;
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
    const uint64_t tramp_end = kTrampolineBaseVa + static_cast<uint64_t>(env.trampolines.size()) * 4ULL;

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
