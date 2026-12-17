# Subway Surfers: estado de execução

**Meta:** abrir o jogo até o menu principal e permitir jogar. A meta permanece aberta até isso ser confirmado numa execução real.

## Build atual

- APK de trabalho: `samples/GameTeste.apk` (Subway Surfers 1.99.0, ABI x86/armeabi-v7a).
- Executável de progresso: `dist/Subway Surf.exe`.
- Identificador da build atual: `2026.12.17-progress-02` (também exibido no título da janela).

## O que já chega a executar

- Leitura do manifesto, ícone, nome, versão, DEX e assets do APK.
- Execução do `onCreate` e carregamento das bibliotecas nativas x86.
- Registro dos métodos JNI do Unity, inicialização JNI, criação da superfície e chamada de `UnityPlayer.nativeRender`.
- Foram adicionadas compatibilidades para `vasprintf`, relógios Android, leitura/mapeamento de assets, caminhos do VFS e suporte a threads/descritores baixos.

## Bloqueio atual

O Mono ainda falha ao inicializar/verificar `mscorlib.dll`. O APK entrega o assembly completo (1.719.808 bytes) e a tabela `TypeDef` está mapeada, mas o Mono tenta consultar uma linha através de uma entrada nula de metadados e o processo termina com acesso inválido. Por isso, a janela de resumo não é o menu do jogo e a execução não é jogável.

As tentativas com limites menores de descritores, relógio Android e recuperação experimental desse acesso não resolveram a falha. A recuperação foi removida da build atual. O próximo trabalho deve rastrear por que a verificação do Mono solicita o índice inválido e, depois, continuar com os subsistemas Unity que ainda faltarem (JNI, EGL/GLES, áudio, entrada e armazenamento) até o menu real.

## Validação

Não marcar a meta como concluída por `onCreate`, `nativeRender` ou janela aberta. A confirmação exige ver o menu principal do Subway Surfers e interagir com o jogo.
