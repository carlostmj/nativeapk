# 02 — Etapas e Roadmap de Desenvolvimento

Este roadmap foi desenhado para entregar progresso visível em **todas as fases**, testando APKs reais desde o início sem tentar resolver tudo de uma vez.

---

## Etapa 1 — APK Inspector & Empacotador Stub (MVP Inicial)
**Foco:** entender e manipular o `.apk` de ponta a ponta.

- [x] **Leitor de APK (`na-apk`):** abrir `.apk` como arquivo ZIP e listar entradas (`AndroidManifest.xml`, `classes*.dex`, `lib/*`, `res/*`).
- [x] **Decodificador AXML:** ler `AndroidManifest.xml` binário e extrair:
  - `package` (ex: `com.exemplo.jogo`)
  - `versionName` e `versionCode`
  - `MainActivity` (`android.intent.action.MAIN` + `LAUNCHER`)
  - Permissões e ícone/label principal
- [x] **Detector de ABIs:** identificar se o APK tem `x86_64`, `arm64-v8a`, `armeabi-v7a` ou se é puramente Dalvik/Java.
- [x] **CLI `na-cli inspect <apk>`:** exibir relatório completo do APK no terminal.
- [x] **Packager v0 (`na-packager` + `na-stub`):** gerar executável standalone (`Jogo.exe` no Windows / binário no Linux) com trailer `NATVAPK1`, abrindo janela nativa com o título e metadados do app.

**Critério de pronto:** passar qualquer `.apk` real no `na-cli inspect` e gerar um stub `.exe` que abre janela nativa com o nome do app extraído do manifesto. *(Alcançado)*

---

## Etapa 2 — Leitor DEX + Mini VM Dalvik + UI Básica
**Foco:** executar apps Android simples (Java/Kotlin sem NDK).

- [x] **Parser DEX (`na-dex`):** validar cabeçalho (`dex\n035\0`..`041`), ler `string_ids`, `type_ids`, `proto_ids`, `field_ids`, `method_ids`, `class_defs`, `class_data` e `code_item`.
- [x] **Interpretador Dalvik v0:** decodificar e executar opcodes essenciais (`const*`, `move*`, `invoke-*`, `invoke-range`, `return*`, `if-*`, `iget/iput`, `sget/sput`, `aget/aput`, `new-instance/array`, `monitor-*`, aritmética inteira).
- [x] **Stubs iniciais do Android Framework (`na-runtime`):**
  - `android.util.Log` (redirecionado para o console e resumo da janela)
  - `android.app.Activity` / `AppCompatActivity` (`<init>`, `onCreate`, `setContentView`)
  - `android.widget.TextView` (`<init>`, `setText`) exibido na janela nativa Win32 do `na-stub`
- [ ] **Compilação AOT experimental:** traduzir métodos DEX simples para código nativo via Cranelift.

**Critério de pronto:** rodar um APK "Hello World" real compilado no Android Studio, exibindo logs no terminal e texto/desenho 2D numa janela nativa no Windows.

---

## Etapa 3 — Loader ELF (`.so`) + Bionic Mínima + OpenGL ES
**Foco:** rodar jogos/demos C++ (NDK) compilados para `x86_64`.

- [x] **Loader ELF64 (`native/`):** mapear segmentos `PT_LOAD`, resolver relocações (`RELA`) e tabelas de símbolos (`.dynsym` / `.dynstr`) de arquivos `lib/x86_64/*.so`.
- [x] **Ponte de ABI (`SysV` ↔ `Win64`):** trampolins iniciais via `__attribute__((sysv_abi))` para chamadas entre código ELF (SysV AMD64) e funções do host (Win64).
- [x] **Mini Bionic (`bionic_bridge.cpp`):**
  - Alocação de memória (`malloc`/`calloc`/`realloc`/`free`), strings (`memcpy`/`__memcpy_chk`/`strtol`/etc.), stdio (`fopen`/`fread`/`fclose`), `pthread_mutex`/`pthread_once`, `math` (`sin`/`cos`/`sqrt`/`pow`/`ldexp`), `dlopen`/`dlsym`, `__system_property_get` e `__android_log_print`.
- [x] **Ponte JNI (`JNIEnv`, `JavaVM`):** ligar chamadas C/C++ ↔ runtime em Rust (`JNI_OnLoad`, `FindClass`, `GetFieldID`, `RegisterNatives`, `NewDirectByteBuffer`/`GetDirectBufferAddress`), além de reescrita `%fs:0x28` → `%gs:0x1480` no Windows.
- [x] **Gráficos (`gles_bridge.cpp` — base inicial WGL/OpenGL ES + EGL):** shims `sysv_abi` de `gl*`/`egl*`, `ANativeWindow_*`, contexto hardware WGL e renderização OpenGL 60 FPS no `na-stub --gl`.
- [x] **Runner `ANativeActivity` (`native_activity.cpp`):** execução de `ANativeActivity_onCreate`, ciclo de vida `ANativeActivityCallbacks` e teste integrado com `.so` ELF64 `x86_64` compilado via `clang` (`AAssetManager` + OpenGL ES).

**Critério de pronto:** rodar um sample oficial do Android NDK (`native-activity` ou `gles3jni` x86_64) abrindo direto em janela nativa com renderização 3D em hardware.

---

## Etapa 4 — Tradução ARM64 (`arm64-v8a`) + Packager "APK → EXE" Completo
**Foco:** compatibilidade com APKs que só distribuem binários ARM64.

- [x] **Decodificador e Executor ELF64 ARM64 (`arm64_decoder.cpp`):** decodificação >98% de instruções AArch64 em seções `SHF_EXECINSTR` (`Logical`, `Bitfield`, `CondSelect`, `MulDiv`, `BR/BLR`, `LDUR/STUR`, `SIMD/FP`, `ADRP`, etc.) e execução de funções ELF64 `arm64-v8a` (`na_native_exec_arm64_export`) validada com `.so` compilada pelo Clang.
- [ ] **CPU Translator ARM64 → x86_64:** integrar **Dynarmic** (ou JIT/recompilador completo) no módulo `native/` para executar `.so` de `arm64-v8a` inteiras com alta performance.
- [x] **Áudio e Input (`input_audio_bridge.cpp` — base inicial):** shims SysV AMD64 de `OpenSLES`/`AAudio` → `waveOut` (`winmm`), fila real `AInputQueue`/`AInputEvent` ligada a mouse e teclado no `na-stub`, e sondagem em `na-cli info`.
- [ ] **Packager Final (`na-cli pack`):** compilar/empacotar APK + código AOT + assets + micro-runtime em um executável standalone por jogo.
