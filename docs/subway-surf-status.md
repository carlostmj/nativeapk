# Subway Surfers: runtime status

**Goal:** reach the real main menu and make the game playable. Keep this goal open until verified in a live run.

## Current build

- Working APK: `samples/com.kiloo.subwaysurf_1.100.0-1150_minAPI16(armeabi-v7a,x86)(nodpi)_apkmirror.com.apk` (Subway Surfers 1.100.0, x86/armeabi-v7a).
- Progress executable: `dist\Subway Surf.exe`.
- Build identifier: `2026.12.17-open-max-01` (also shown in the window title).
- The supplied 3.73 file is an APKM containing `base.apk` and ARM64/ARMv7 splits, with no x86 split. This runtime does not translate ARMv7 yet.

## Runtime progress

- Reads the manifest, icon, app name, version, DEX files, and APK assets.
- Executes `onCreate` and loads the x86 native libraries.
- Registers Unity JNI methods, initializes JNI, creates the surface, and calls `UnityPlayer.nativeRender`.
- Compatibility support has been added for `vasprintf`, Android clocks, asset reads and mappings, VFS paths, threads, and low file descriptors.

## Current blocker

Mono still faults during runtime initialization after reading the complete `mscorlib.dll` from the APK (1,719,808 bytes; CRC32 `e62384f9`). Independent parsing confirms one `Module` row and 1,167 `TypeDef` rows, with no invalid direct metadata references or IL tokens. The faulting native helper receives lookup value `0x2` and dereferences a null table-map entry. The helper's exact data structure and the origin of that lookup value are not yet identified; the earlier interpretation as a `Module` metadata row was an assumption and is not confirmed. A startup barrier held Mono's background verifier until `mono_jit_init_version` returned, but the main thread still faulted, so the race hypothesis is unsupported. APK 1.99 fails at the same point. The summary window is not the game menu.

A public Unity Mono report describes a similar `mono_once` startup crash and attributes it to an unusually high file descriptor limit. The compatibility layer now reports Android `_SC_OPEN_MAX` (`0x0b`) as 1024 instead of POSIX's unlimited sentinel. Live build `2026.12.17-open-max-01` confirms this APK only requests `_SC_PAGESIZE`; it never asks for `_SC_OPEN_MAX`, and the fault remains at the same Mono address. This is useful compatibility behavior but not a fix for the current blocker.

Attempts involving lower descriptor limits, `sysconf(_SC_OPEN_MAX)`, clock compatibility, startup synchronization, and experimental access-violation recovery did not fix the failure; all recovery logic has been removed. Correct C++ static-initialization guard handling and Windows compatibility entries for `mremap`/`madvise` are present; neither memory API is called before the current fault. Next, identify the null table-map's owner and trace why runtime initialization queries value `0x2`, then implement remaining Unity subsystems (JNI, EGL/GLES, audio, input, and storage) needed to reach the real menu.

## Verification requirement

Do not mark the goal complete based on `onCreate`, `nativeRender`, or an open window. Completion requires seeing the Subway Surfers main menu and interacting with the game.
