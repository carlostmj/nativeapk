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

### Windows x64 com tradução ARM64

O alvo `x86_64-pc-windows-gnu` compila Dynarmic para o caminho ARM64. Ele requer CMake, Ninja, MinGW x86_64 e cabeçalhos Boost instalados. Aponte `Boost_INCLUDE_DIR` para a pasta que contém `boost/` antes de compilar:

```powershell
$env:Boost_INCLUDE_DIR = "C:\dev\boost\include"
cargo build -p na-stub --release --target x86_64-pc-windows-gnu
```

O APKM 3.73.0 normalizado esta embutido na build atual `2026.12.17-arm64-jni-bridge-01` de `dist\Subway Surf.exe`. O runtime agora mapeia as 19 bibliotecas ARM64, aplica relocations e executa a chamada nativa `NativeLoader.load` dentro do guest Dynarmic. Ainda nao renderiza o jogo nem chega ao menu: faltam completar JNI_OnLoad/inicializacao de superfice e integrar o render Vulkan/GLES. A meta segue aberta; consulte [o status detalhado](docs/subway-surf-status.md).
