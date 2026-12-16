# 04 — ABI (Linux vs Windows), Bionic, JNI, Gráficos e ARM64

Notas técnicas de arquitetura para as **Etapas 3 e 4** (núcleo `native/` em C++20).

---

## 1. Diferença de ABI em x86_64 (Windows vs Linux)
Quando carregamos uma `.so` compilada para `x86_64` do Android no **Linux**, ela já usa a mesma convenção de chamada de registradores do kernel Linux (**System V AMD64 ABI**).

No **Windows**, há duas diferenças críticas:
1. **Registradores de argumentos:**
   - **Linux / Android x86_64 (SysV):** `RDI`, `RSI`, `RDX`, `RCX`, `R8`, `R9`
   - **Windows x64 (MS ABI):** `RCX`, `RDX`, `R8`, `R9` (+ *shadow space* de 32 bytes na stack)
   - **Solução:** no C++/Clang/GCC com MinGW ou clang, é possível marcar funções da ponte Bionic/JNI com `__attribute__((sysv_abi))` para que o compilador gere a conversão de ABI automaticamente!
2. **Thread Local Storage (`FS` / `GS`):**
   - Bionic no Linux x86_64 espera ponteiros de TLS/stack-canary em `%fs:0x28` (enquanto Windows usa `%gs` para TEB). Um stub de TLS ou patching leve resolve o stack protector (`__stack_chk_guard`).

---

## 2. Substituição da Bionic (`libc.so`)
Não precisamos emular o kernel inteiro do Android para rodar bibliotecas de jogos — grande parte das funções da Bionic pode ser redirecionada diretamente para o host:
- **Memória / Strings:** `malloc`, `free`, `memcpy`, `strlen`, `snprintf` → runtime C nativo.
- **Threads / Sincronização:** `pthread_create`, `pthread_mutex_*` → `std::thread` / Win32 threads / pthreads.
- **Log:** `__android_log_print` → stdout / logger do NativeAPK.
- **Arquivos / Assets:** `AAssetManager_*` → leitor direto do ZIP do `.apk` em memória ou disco.
- **Carregamento dinâmico:** `dlopen`, `dlsym` → nosso próprio ELF Loader para resolver `.so` internas do APK e retornar ponteiros das funções simuladas para bibliotecas de sistema (`libGLESv2.so`, `libEGL.so`, `libandroid.so`).

---

## 3. Gráficos (`EGL` + `OpenGL ES` + `Vulkan`)
Jogos Android usam **EGL** + **OpenGL ES 2.0/3.x** (ou **Vulkan**).
- No Windows e Linux, o projeto **ANGLE** (desenvolvido pelo Google) implementa `libEGL` e `libGLESv2` completos traduzindo chamadas OpenGL ES para **Direct3D 11/12** no Windows e **Vulkan** no Linux.
- Ligando o `ANativeWindow` do Android a uma janela **SDL3** (ou `HWND` / Wayland surface), o jogo desenha diretamente na GPU do PC sem passar por framebuffer virtual de emulador.

---

## 4. Suporte a `arm64-v8a` (Etapa 4)
A maioria dos jogos comerciais só inclui `.so` em **ARM64** (`arm64-v8a`).
Para rodar isso em PCs x86_64:
- O ELF Loader lê o ELF `EM_AARCH64` em memória.
- Um recompilador dinâmico (como **Dynarmic**) traduz blocos de instruções ARM64 para x86_64 nativo em tempo de execução.
- Quando o código ARM64 chama uma função importada (ex: `glDrawArrays` ou `malloc`), um *SVC/HLE trampoline* intercepta o endereço e executa a função nativa x86_64 do host, devolvendo o resultado nos registradores virtuais `X0..X7`.
