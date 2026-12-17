# Subway Surfers: runtime status

**Goal:** reach the real main menu and make the game playable. Keep this goal open until verified in a live run.

## Current build

- Target APKM: `samples/com.kiloo.subwaysurf_3.73.0-99100_2arch_b1dfeca6e5db362ecbd669c0ca84afc1_apkmirror.com.apkm` (Subway Surfers 3.73.0, ARM64/ARMv7 splits only; IL2CPP).
- Earlier comparison APK: `samples/com.kiloo.subwaysurf_1.100.0-1150_minAPI16(armeabi-v7a,x86)(nodpi)_apkmirror.com.apk` (includes x86 and Mono; useful for isolating the native runtime).
- Progress executable: `dist\Subway Surf.exe`.
- Current build identifier: `2026.12.17-arm64-jni-bridge-01` (shown in the window title).
- Current `dist\Subway Surf.exe`: x86_64 Windows build, 271,053,475 bytes with the normalized 3.73 APKM embedded. It replaces the previous executable; `dist` contains only the current Subway executable.
- The 3.73 APKM is normalized by combining its base APK and native-library splits. On an x64 host, native-library selection now prefers x86_64 when present and selects ARM64 when that is the only 64-bit ABI available.
- The Android Emulator fallback was explicitly abandoned; the game must run in the standalone NativeAPK executable.

## Runtime progress

- Reads the manifest, icon, app name, version, DEX files, and APK assets.
- The 1.100 comparison APK reaches Unity native startup on x86, but Mono faults before the menu.
- The 3.73 APKM has eight DEX files and its Java startup reaches `System.load("0/libmain.so")`.
- App identity (icon, name, version) is available to the progress window and the current executable is labeled `Subway Surf (3.73.0) Build (2026.12.17-arm64-jni-bridge-01)`.
- Compatibility work includes APKM split normalization, `WindowMetrics`, Bionic file and thread shims, Android clocks, asset reads and mappings, and VFS paths.
- APKM analysis found 19 ARM64 libraries. `libil2cpp.so` has 11,420,885 executable 32-bit words and `libunity.so` has 3,716,733. The decoder's 98.1–99.8% “known” counts are classification results only; they do not mean those instructions execute correctly.
- Dynarmic 6.7.0 runs the 19 ARM64 libraries in a shared guest address space. Current metrics: 611,695 relocations, 508 constructors, 101 registered JNI methods and successful `NativeLoader.load` callback. Three constructors and one `JNI_OnLoad` still hit instruction budgets; two `JNI_OnLoad` calls fail.
- A Dalvik-to-ARM64 JNI bridge now persists access to the guest runtime and can invoke methods registered by `JNI_OnLoad` or exported with JNI names. This build has not shown that Unity's rendering callbacks are registered or callable; no `nativeRender` invocation was observed.

## Latest run

- Build `2026.12.17-arm64-jni-bridge-01` compiled for Windows x64 GNU with Dynarmic; the new executable replaced the previous one and `--check` returned success.
- Running the exact 3.73.0 APKM completed Dalvik `onCreate`, `onStart`/`onResume` and 226 surface lifecycle calls. The ARM64 group reported 19 libraries, 611,695 relocations, 508 constructors, and `NativeLoader.load=true`. The Unity renderer remained `false`; there is no game menu yet.
- The bridge did not resolve `Camera2Wrapper.initCamera2Jni` or `HFPStatus.initHFPStatusJni` in this run. No Unity render JNI callback was observed. The constructor timeouts, failed/timed-out `JNI_OnLoad` handlers, incomplete JNI/environment imports and Vulkan/GLES surface integration remain concrete blockers.

## Current blocker

The native libraries load in the guest, but the Unity render pipeline still does not start. The registered JNI set lacks the camera/audio initialization methods, JNI_OnLoad has failures/timeouts, and guest JNI imports are still incomplete. Vulkan is selected by the APK while a usable Android Vulkan surface/device bridge is not implemented; GLES window attachment also has not been connected to Unity's renderer. No real game menu appears. ARMv7 execution remains absent.

The x86 comparison APK 1.100 still faults in Mono initialization after reading the complete `mscorlib.dll` (1,719,808 bytes; CRC32 `e62384f9`). Independent parsing confirms one `Module` row and 1,167 `TypeDef` rows, with no invalid direct metadata references or IL tokens. The faulting native helper receives lookup value `0x2` and dereferences a null table-map entry. The helper's exact data structure and the origin of that lookup value are not identified. A startup barrier held Mono's background verifier until `mono_jit_init_version` returned, but the main thread still faulted, so the race hypothesis is unsupported. APK 1.99 fails at the same point.

A public Unity Mono report describes a similar `mono_once` startup crash and attributes it to an unusually high file descriptor limit. The compatibility layer now reports Android `_SC_OPEN_MAX` (`0x0b`) as 1024 instead of POSIX's unlimited sentinel. Live build `2026.12.17-open-max-01` confirms this APK only requests `_SC_PAGESIZE`; it never asks for `_SC_OPEN_MAX`, and the fault remains at the same Mono address. This is useful compatibility behavior but not a fix for the current blocker.

Earlier Mono experiments with descriptor limits, `sysconf(_SC_OPEN_MAX)`, clock compatibility, startup synchronization, and experimental access-violation recovery did not fix the fault; the recovery logic was removed. Correct C++ static-initialization guard handling and Windows compatibility entries for `mremap`/`madvise` are present. For 3.73, next resolve the remaining JNI_OnLoad and constructor stalls, implement the JNI methods Unity needs during surface creation, then provide the graphics API and native surface expected by this APK (including Vulkan if its force-vulkan path remains selected). Continue until the executable visibly enters the menu and accepts input. The host process is 64-bit to provide the address space and memory needed by IL2CPP and runtime allocations.

## Verification requirement

Do not mark the goal complete based on `onCreate`, `nativeRender`, or an open window. Completion requires seeing the Subway Surfers main menu and interacting with the game.
