# Subway Surfers: runtime status

**Goal:** reach the real main menu and make the game playable. Keep this goal open until verified in a live run.

## Current build

- Target APKM: `samples/com.kiloo.subwaysurf_3.73.0-99100_2arch_b1dfeca6e5db362ecbd669c0ca84afc1_apkmirror.com.apkm` (Subway Surfers 3.73.0, ARM64/ARMv7 splits only; IL2CPP).
- Earlier comparison APK: `samples/com.kiloo.subwaysurf_1.100.0-1150_minAPI16(armeabi-v7a,x86)(nodpi)_apkmirror.com.apk` (includes x86 and Mono; useful for isolating the native runtime).
- Progress executable: `dist\Subway Surf.exe`.
- Current build identifier: `2026.12.17-arm64-abi-01` (also shown in the window title).
- Current `dist\Subway Surf.exe`: x86_64 Windows build, 270,441,868 bytes with the normalized 3.73 APK embedded. It replaces the previous executable; `dist` contains only the current Subway executable.
- The 3.73 APKM is normalized by combining its base APK and native-library splits. On an x64 host, native-library selection now prefers x86_64 when present and selects ARM64 when that is the only 64-bit ABI available.
- The Android Emulator fallback was explicitly abandoned; the game must run in the standalone NativeAPK executable.

## Runtime progress

- Reads the manifest, icon, app name, version, DEX files, and APK assets.
- The 1.100 comparison APK reaches Unity native startup on x86, but Mono faults before the menu.
- The 3.73 APKM has eight DEX files and its Java startup reaches `System.load("0/libmain.so")`.
- App identity (icon, name, version) is available to the progress window and the current executable is labeled `Subway Surf (3.73.0) Build (2026.12.17-arm64-jit-01)`.
- Compatibility work includes APKM split normalization, `WindowMetrics`, Bionic file and thread shims, Android clocks, asset reads and mappings, and VFS paths.
- APKM analysis found 19 ARM64 libraries. `libil2cpp.so` has 11,420,885 executable 32-bit words and `libunity.so` has 3,716,733. The decoder's 98.1–99.8% “known” counts are classification results only; they do not mean those instructions execute correctly.
- Dynarmic 6.7.0 is pinned as a source dependency and the Windows x86_64 native target now compiles its ARM64 JIT. The single-export experiment has JIT callbacks for guest memory, SIMD/FP execution, return trapping, and imported-symbol trampolines. It has not yet been exercised against the game libraries through the app launcher.
- A safety guard now rejects AArch64 images in the host ELF loader. That loader calls ELF constructors and JNI functions as host pointers, which would be invalid for ARM64 code. The Java `System.load` path records an unsupported native load instead of silently claiming success.

## Latest run

- Build `2026.12.17-arm64-abi-01` compiled successfully with the Windows x64 GNU target and Dynarmic enabled. `dist\Subway Surf.exe --check` returned success.
- Running the normalized 3.73 APKM through the VM parsed all eight DEX files and executed `onCreate` plus lifecycle callbacks (968 instructions). Unity then reported `NativeLoader.load failure, Unity libraries were not loaded` and `Your hardware does not support this application.` No renderer or menu appeared.
- This confirms the immediate remaining work: execute the selected ARM64 shared libraries inside a persistent guest address space. The existing one-export JIT still does not load dependencies, resolve symbols across libraries, execute JNI_OnLoad with Android JNI services, or initialize Unity.

## Current blocker

The standalone app still does not route APK ARM64 libraries through the new JIT. The generic host loader now rejects AArch64 safely, so Unity reports its native loader failure. The JIT experiment maps one ELF at a time, has a 1 MiB heap, and only knows the existing small set of imported-symbol shims; it has no multi-library export resolver or Android syscall implementation. It cannot yet initialize the dependency-linked Unity/IL2CPP runtime. No Unity renderer or real game menu appears in `dist\Subway Surf.exe`; the launcher window remains a progress summary. ARMv7 execution is also absent.

The x86 comparison APK 1.100 still faults in Mono initialization after reading the complete `mscorlib.dll` (1,719,808 bytes; CRC32 `e62384f9`). Independent parsing confirms one `Module` row and 1,167 `TypeDef` rows, with no invalid direct metadata references or IL tokens. The faulting native helper receives lookup value `0x2` and dereferences a null table-map entry. The helper's exact data structure and the origin of that lookup value are not identified. A startup barrier held Mono's background verifier until `mono_jit_init_version` returned, but the main thread still faulted, so the race hypothesis is unsupported. APK 1.99 fails at the same point.

A public Unity Mono report describes a similar `mono_once` startup crash and attributes it to an unusually high file descriptor limit. The compatibility layer now reports Android `_SC_OPEN_MAX` (`0x0b`) as 1024 instead of POSIX's unlimited sentinel. Live build `2026.12.17-open-max-01` confirms this APK only requests `_SC_PAGESIZE`; it never asks for `_SC_OPEN_MAX`, and the fault remains at the same Mono address. This is useful compatibility behavior but not a fix for the current blocker.

Earlier Mono experiments with descriptor limits, `sysconf(_SC_OPEN_MAX)`, clock compatibility, startup synchronization, and experimental access-violation recovery did not fix the fault; the recovery logic was removed. Correct C++ static-initialization guard handling and Windows compatibility entries for `mremap`/`madvise` are present. For 3.73, the next runtime milestones are routing AArch64 ELF loading and calls through the JIT, multi-library relocation and symbol resolution, guest memory and syscall support, then Android/JNI/GLES services sufficient to initialize IL2CPP and Unity. The host process must be 64-bit to provide the address space and memory needed by the 80+ MB IL2CPP library and runtime allocations.

## Verification requirement

Do not mark the goal complete based on `onCreate`, `nativeRender`, or an open window. Completion requires seeing the Subway Surfers main menu and interacting with the game.
