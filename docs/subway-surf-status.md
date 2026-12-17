# Subway Surfers: runtime status

**Goal:** reach the real main menu and make the game playable. Keep this goal open until verified in a live run.

## Current build

- Target APKM: `samples/com.kiloo.subwaysurf_3.73.0-99100_2arch_b1dfeca6e5db362ecbd669c0ca84afc1_apkmirror.com.apkm` (Subway Surfers 3.73.0, ARM64/ARMv7 splits only; IL2CPP).
- Earlier comparison APK: `samples/com.kiloo.subwaysurf_1.100.0-1150_minAPI16(armeabi-v7a,x86)(nodpi)_apkmirror.com.apk` (includes x86 and Mono; useful for isolating the native runtime).
- Progress executable: `dist\Subway Surf.exe`.
- Build identifier: `2026.12.17-apkm-windowmetrics-01` (also shown in the window title).
- The 3.73 APKM is normalized by combining its base APK and native-library splits. The resulting app metadata and DEX are read, and its Java `onCreate` now advances past the `WindowMetrics` query.
- A separate Android Emulator 37.3.10 setup is installed for runtime comparison: Android 11 / API 30, Google APIs, x86_64 image, with ARM ABIs listed by the image. WHPX has been enabled in Windows; a reboot is still pending before hardware-accelerated boot can be checked.
- `dist\Iniciar Subway Surf 3.73 (Android 11).bat` starts that AVD, extracts `base.apk` plus the ARM64 split from the APKM, installs them, and launches the game. This is a validation harness, not proof that the NativeAPK executable has started the game.

## Runtime progress

- Reads the manifest, icon, app name, version, DEX files, and APK assets.
- The 1.100 comparison APK reaches Unity native startup on x86, but Mono faults before the menu.
- The 3.73 APKM has eight DEX files and its Java startup reaches `System.load("0/libmain.so")`.
- App identity (icon, name, version) is available to the progress window and the current executable is labeled `Subway Surf (3.73.0) Build (2026.12.17-apkm-windowmetrics-01)`.
- Compatibility work includes APKM split normalization, `WindowMetrics`, Bionic file and thread shims, Android clocks, asset reads and mappings, and VFS paths.

## Current blocker

For the current 3.73 target, `NativeLoader.load` returns false because its available native libraries are ARM64/ARMv7, while the Windows runtime only loads x86/x86_64 machine code. There is no x86 split in this APKM. The current ARM64 interpreter is a bounded single-export experiment; it does not load and execute a dependency-linked Unity/IL2CPP process, and ARMv7 translation is also absent. Therefore no Unity renderer or real game menu appears in `dist\Subway Surf.exe`; the launcher window is only a progress summary. Before the AVD test, the emulator refused to boot because Windows hardware virtualization was not enabled. WHPX is enabled now; its behavior after reboot and the game's menu remain unverified.

The x86 comparison APK 1.100 still faults in Mono initialization after reading the complete `mscorlib.dll` (1,719,808 bytes; CRC32 `e62384f9`). Independent parsing confirms one `Module` row and 1,167 `TypeDef` rows, with no invalid direct metadata references or IL tokens. The faulting native helper receives lookup value `0x2` and dereferences a null table-map entry. The helper's exact data structure and the origin of that lookup value are not identified. A startup barrier held Mono's background verifier until `mono_jit_init_version` returned, but the main thread still faulted, so the race hypothesis is unsupported. APK 1.99 fails at the same point.

A public Unity Mono report describes a similar `mono_once` startup crash and attributes it to an unusually high file descriptor limit. The compatibility layer now reports Android `_SC_OPEN_MAX` (`0x0b`) as 1024 instead of POSIX's unlimited sentinel. Live build `2026.12.17-open-max-01` confirms this APK only requests `_SC_PAGESIZE`; it never asks for `_SC_OPEN_MAX`, and the fault remains at the same Mono address. This is useful compatibility behavior but not a fix for the current blocker.

Earlier Mono experiments with descriptor limits, `sysconf(_SC_OPEN_MAX)`, clock compatibility, startup synchronization, and experimental access-violation recovery did not fix the fault; the recovery logic was removed. Correct C++ static-initialization guard handling and Windows compatibility entries for `mremap`/`madvise` are present. For 3.73, the next runtime milestone is a general ARM64 ELF loader/interpreter with dependency resolution and Android/JNI/GLES services sufficient to initialize IL2CPP and Unity. This is substantially larger than adding an x86 helper because the newest supplied APK has no x86 code.

## Verification requirement

Do not mark the goal complete based on `onCreate`, `nativeRender`, or an open window. Completion requires seeing the Subway Surfers main menu and interacting with the game.
