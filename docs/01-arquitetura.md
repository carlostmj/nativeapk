# 01 — Arquitetura Geral do NativeAPK

## 1. O Problema Central
Um `.apk` não é um executável nativo do Windows (`.exe` / PE) nem do Linux Desktop (ELF glibc). Ele é um pacote ZIP contendo:
1. **Metadados binários:** `AndroidManifest.xml` codificado em **AXML** (Android Binary XML) e `resources.arsc`.
2. **Código gerenciado (Java/Kotlin):** `classes.dex`, `classes2.dex`... em bytecode **Dalvik/ART**.
3. **Bibliotecas nativas C/C++ (NDK):** `lib/<abi>/*.so` (geralmente `arm64-v8a`, `armeabi-v7a`, `x86_64`) compiladas para **Linux + Bionic libc**, usando **JNI**, **OpenGL ES / Vulkan** e **Binder**.

## 2. Como funciona "rodar direto" e "converter APK para EXE"?
Converter um `.apk` em `.exe` puro sem nenhum runtime é impossível porque o código do jogo chama APIs do Android (`Activity`, `SurfaceView`, `libGLESv2.so`, `libc.so`, `AAssetManager`).

Por isso, o NativeAPK adota o modelo **AOT/Runner + Micro-Runtime Embarcado**:

```text
                +----------------------+
                |     jogo.apk         |
                +----------+-----------+
                           |
          +----------------+----------------+
          v                                 v
  [ na-apk / AXML ]                 [ na-dex / ELF ]
  Manifest, ícone, ABIs             classes.dex + lib/*.so
          |                                 |
          +----------------+----------------+
                           v
           +-------------------------------+
           |  Modo 1: na-cli run jogo.apk  |  (Execução direta)
           |  Modo 2: na-cli pack jogo.apk |  (Gera Jogo.exe + runtime)
           +---------------+---------------+
                           v
      +--------------------+--------------------+
      |               na-runtime                |  (Rust: Framework stubs,
      |   Activity, Log, AssetManager, JNI      |   ciclo de vida, IPC interno)
      +--------------------+--------------------+
                           | FFI (na_native.h)
                           v
      +--------------------+--------------------+
      |            native/ (C++20)              |  (C++: Loader ELF, ponte SysV<->Win64,
      |   Bionic mínimo, EGL/GLES (ANGLE), CPU  |   Vulkan/ANGLE, futuro Dynarmic ARM64)
      +-----------------------------------------+
```

## 3. Por que Rust + C++20?
- **Rust (`crates/`):** excelente para parsing seguro de formatos binários complexos (ZIP, AXML, DEX, ELF), CLI/Launcher multiplataforma (Windows e Linux) e futuro backend AOT com **Cranelift** para compilar bytecode DEX para código nativo x86_64.
- **C++20 (`native/`):** facilita integrar bibliotecas nativas que nasceram em C/C++, como **ANGLE** (OpenGL ES → DirectX/Vulkan), **SDL3** (janela/áudio/input) e **Dynarmic** (recompilador ARM64 → x86_64).
- A fronteira entre os dois mundos é uma **ABI em C pura** definida em `native/include/na_native.h`.

## 4. Portabilidade Windows ↔ Linux
Todo código específico de sistema operacional deve ficar isolado atrás de abstrações explícitas:
- **Memória executável (`RWX`):** `VirtualAlloc` / `VirtualProtect` no Windows; `mmap` / `mprotect` no Linux.
- **Convenção de chamada (ABI):** no Windows x64, funções `.so` compiladas para Android usam **System V AMD64 ABI** (`rdi, rsi, rdx, rcx, r8, r9`), enquanto o Windows usa **Microsoft x64 ABI** (`rcx, rdx, r8, r9`). No Linux x86_64, a ABI já coincide nativamente!
- **Gráficos:** **ANGLE** ou **Vulkan** direto abstraem Direct3D 11/12 (Windows) e Vulkan/OpenGL (Linux).
