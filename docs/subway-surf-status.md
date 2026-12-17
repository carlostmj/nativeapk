# Subway Surfers: runtime status

**Goal:** reach the real main menu and make the game playable. Keep this goal open until verified in a live run.

## Current build

- Working APK: `samples/com.kiloo.subwaysurf_1.100.0-1150_minAPI16(armeabi-v7a,x86)(nodpi)_apkmirror.com.apk` (Subway Surfers 1.100.0, x86/armeabi-v7a).
- Progress executable: `dist\Subway Surf.exe`.
- Build identifier: `2026.12.17-subway-1100-01` (also shown in the window title).
- The supplied 3.73 file is an APKM containing `base.apk` and ARM64/ARMv7 splits, with no x86 split. This runtime does not translate ARMv7 yet.

## Runtime progress

- Reads the manifest, icon, app name, version, DEX files, and APK assets.
- Executes `onCreate` and loads the x86 native libraries.
- Registers Unity JNI methods, initializes JNI, creates the surface, and calls `UnityPlayer.nativeRender`.
- Compatibility support has been added for `vasprintf`, Android clocks, asset reads and mappings, VFS paths, threads, and low file descriptors.

## Current blocker

Mono still fails while initializing or verifying `mscorlib.dll`. APK 1.100 supplies the complete assembly (1,719,808 bytes; one `Module` row and 1,167 `TypeDef` rows). The access violation occurs in Mono's verification path when it tries to query token `0x00000002` (row 2 of the `Module` table, which does not exist). The source of this token is not known yet; current evidence does not establish whether it comes from the parser, VFS, or a race. APK 1.99 fails at the same point. The summary window is not the game menu.

Attempts involving lower descriptor limits, clock compatibility, and experimental access-violation recovery did not fix the failure. Recovery code was removed. Next, trace where the invalid token originates, then implement any remaining Unity subsystems (JNI, EGL/GLES, audio, input, and storage) needed to reach the real menu.

## Verification requirement

Do not mark the goal complete based on `onCreate`, `nativeRender`, or an open window. Completion requires seeing the Subway Surfers main menu and interacting with the game.
