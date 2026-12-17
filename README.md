# NativeAPK

Projeto experimental de **execução direta e empacotamento nativo de aplicativos/jogos Android (`.apk`)** para **Windows** e **Linux**, sem interface de máquina virtual/emulador tradicional.

> **Objetivo:** adicionar um `.apk`, inspecionar suas dependências e executá-lo diretamente como um programa nativo do sistema operacional (ou gerar um bundle/executável `.exe`/ELF dedicado com o runtime embarcado).

---

## Arquitetura Híbrida (Rust + C++20)

| Camada | Linguagem | Responsabilidade |
| --- | --- | --- |
| `na-cli` | Rust | CLI principal (`info`, `inspect`, `run`, `pack`) |
| `na-apk` | Rust | Leitura de APK (ZIP), decodificação AXML (`AndroidManifest.xml`), extração de ABIs e ícones |
| `na-dex` | Rust | Parser de `classes.dex`, interpretador Dalvik e futuro compilador AOT/JIT (Cranelift) |
| `na-runtime` | Rust | Camada de compatibilidade Android (`Activity`, `Log`, `AssetManager`, bridge FFI) |
| `na-packager` | Rust | Empacotador APK → executável nativo (`.exe` stub no Windows / ELF no Linux) com trailer `NATVAPK1` |
| `na-stub` | Rust | Executável stub nativo (janela Win32 no Windows / fallback Linux) que carrega APK embutido ou direto |
| `native/` (`na_native`) | C++20 | Subsistema de baixo nível exposto via C ABI (`na_native.h`): futuro loader ELF `.so`, ponte Bionic/SysV, OpenGL ES/ANGLE e tradução ARM64 |

---

## Documentação do Projeto

- [01 — Arquitetura Geral e Fluxo APK → EXE](docs/01-arquitetura.md)
- [02 — Etapas e Roadmap de Desenvolvimento](docs/02-etapas-roadmap.md)
- [03 — Anatomia do APK, AXML e DEX](docs/03-formato-apk-axml-dex.md)
- [04 — ABI Linux/Windows, JNI, Gráficos e ARM64](docs/04-abi-graficos-arm64.md)

---

## Comandos Rápidos

### Rust (workspace)
```powershell
cargo test
cargo run -p na-cli -- info
```

### C++20 (`native/`)
```powershell
cmake -S native -B native/build -G Ninja
cmake --build native/build
ctest --test-dir native/build --output-on-failure
```
## Subway Surfers

- [Estado da execu??o e bloqueios atuais](docs/subway-surf-status.md)
