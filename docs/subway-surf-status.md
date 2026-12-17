# Subway Surfers 3.73.0: status

**Meta:** abrir o jogo standalone no Windows, chegar ao menu real e aceitar entrada do jogador. Nao concluir a meta com base apenas em `onCreate`, `NativeLoader.load`, `nativeRender` ou uma janela aberta. O projeto nao deve usar emulador Android.

## Build atual

- APKM de entrada: `samples/com.kiloo.subwaysurf_3.73.0-99100_2arch_b1dfeca6e5db362ecbd669c0ca84afc1_apkmirror.com.apkm` (3.73.0, splits ARM64 e ARMv7, IL2CPP).
- Executavel atual: `dist\Subway Surf.exe`.
- Identificador: `2026.12.17-stable-page-probe-37`, exibido no titulo como `Subway Surf (3.73.0) Build (...)`.
- Tamanho: 271,090,763 bytes. O pack substitui o EXE anterior; mantenha apenas a build mais recente em `dist`.
- Alvo do host: Windows x64 GNU com Dynarmic executando codigo ARM64 guest. O APKM local nao deve ser adicionado ao Git.

## O que funciona

- Leitura do nome, icone, versao, manifest, DEXes e assets do APKM.
- A VM Dalvik conclui `onCreate` e cria a janela de progresso com a identidade do jogo.
- O linker guest carrega 19 bibliotecas ARM64, aplica relocations, executa 508 constructors e conclui 10/10 `JNI_OnLoad`; `NativeLoader.load` retorna sucesso. O grupo registra 143 metodos JNI.
- A ponte JNI Dalvik/ARM64 invoca `initJni`, `initCamera2Jni`, `initHFPStatusJni`, `nativeResume` e chega a `UnityPlayer.nativeRender`.
- Foram adicionados tratamento de exclusivas ARM64, chaves TLS `pthread`, `TPIDR_EL0`, locale basica e referencias JNI indiretas persistentes.

## Bloqueio confirmado na build 20

- A janela permanece preta; o jogo nao chega ao menu nem pode ser jogado.
- `nativeRender` atinge a rotina de retencao de referencia no endereco guest `0x106a091d8`, mas o codigo tenta o par atomico em `0x8` com base nula. A tentativa termina no limite de 2,000,000 instrucoes.
- A instrumentacao localizou tambem leituras guest invalidas em `0x28` durante a inicializacao Unity. Elas indicam objetos/estado nativos ainda ausentes ou incorretos; nao devem ser mascaradas como sucesso.
- A chamada `newlocale` ocorre nesse caminho; um locale guest minimo foi incluido, mas nao mudou o ponto de falha.
- A build 26 registrou `dlopen("libc.so", RTLD_NOLOAD)` retornando nulo. A build 27 passou a fornecer um handle guest para `libc.so`, roteia `dlsym` desse handle para trampolins ARM64 e corrige a validacao do intervalo dos trampolins (stride de 8 bytes). Isso e progresso na infraestrutura do loader, mas nao fez o menu aparecer.
- A build 28 conectou `JNIEnv` slot 25 (`NewLocalRef`) ao handler existente; o erro de JNI ausente desapareceu. Tambem confirmou que `dlopen("libc.so", RTLD_NOLOAD)` e `dlsym("getauxval")` passam a retornar enderecos guest validos.
- A build 31 registrou a instrucao ARM64 e os registradores do primeiro acesso invalido. O Unity consulta seu mapa interno para o endereco sintetico `0x20000010`; o mapa retorna nulo e a rotina seguinte le `[x0+0x28]`. O endereco vem da heap guest do runtime, que ainda nao esta integrada ao alocador/pagemap esperado pelo Unity. O processo continua preto e chega ao limite de 2,000,000 instrucoes em `nativeRender`; nao ha menu jogavel.
- As builds 32 a 34 experimentaram registrar a regiao guest no pagemap. A build 33 mostrou que um hook amplo podia selecionar um objeto sintetico errado e encerrou antes da janela; foi imediatamente substituida. A build 34 restringiu a deteccao a objetos na imagem Unity sem alterar o resultado.
- A build 35 adiciona um probe no lookup virtual do pagemap, mas esse probe ainda nao disparou no caminho bloqueado; o estado observado continua com `page_root=0` e o mesmo acesso invalido. O menu nao apareceu.
- A build 36 terminou com violacao de acesso Windows (`0xC0000005`) durante a inicializacao Firebase depois de ampliar a probe. A alteracao foi revertida; a build 37 restaura o comportamento da build 35 e confirma o mesmo bloqueio no lookup de `0x20000010`.
- As execucoes de diagnostico foram encerradas depois de atingir cerca de 1.2 a 2.1 GB de memoria, para liberar recursos. A causa a resolver agora e descobrir por que o lookup virtual do alocador nao passa pelo hook e integrar a heap guest sem sobrescrever objetos sinteticos.
- O suporte de EGL/GLES existente ainda nao esta integrado completamente ao caminho ARM64 guest. O runtime tambem precisa fornecer os objetos Android reais que Unity espera para superficie/janela e as chamadas JNI correspondentes.
- A execucao de ARMv7 ainda nao existe; a build 3.73 usa o slice ARM64 disponivel, sem emulador.

## Proximas etapas

1. Identificar a origem da referencia nula no caminho ARM64 antes do loop, com trace da chamada indireta e dos argumentos JNI, e corrigir a traducao dos objetos Dalvik para referencias guest.
2. Implementar as chamadas JNI e os objetos de superficie que Unity 3.73 realmente usa; nao devolver valores sinteticos sem semantica.
3. Ligar o caminho ARM64 a janela Win32 e ao backend EGL/GLES existente, ou implementar o backend grafico requerido se o APK selecionar Vulkan.
4. Recompilar e empacotar em `dist\Subway Surf.exe`, substituindo o EXE anterior e atualizando o identificador em cada build.
5. Verificar visualmente o menu real e entrada de teclado/mouse. So entao concluir a meta.

## Execucao e verificacao

Build de release para Windows:

```powershell
$env:Boost_INCLUDE_DIR = "V:\Dev\dados\android\boost-headers-1.87\lib\native\include"
$env:NA_BUILD_VERSION = "<identificador-da-build>"
cargo build --workspace --release --target x86_64-pc-windows-gnu
```

Empacotamento da versao alvo:

```powershell
.\target\x86_64-pc-windows-gnu\release\na-cli.exe pack .\samples\com.kiloo.subwaysurf_3.73.0-99100_2arch_b1dfeca6e5db362ecbd669c0ca84afc1_apkmirror.com.apkm -o '.\dist\Subway Surf.exe'
```

Para rastrear chamadas nativas em uma execucao manual, defina `NA_TRACE_NATIVE=1` antes de abrir o EXE. Logs temporarios ficam em `target` e nao devem ser publicados como fonte de verdade.
