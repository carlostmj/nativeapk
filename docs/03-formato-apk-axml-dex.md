# 03 — Anatomia do APK, AXML e DEX

Referência técnica rápida para implementar os módulos `na-apk` e `na-dex`.

---

## 1. Estrutura de um `.apk`
Um arquivo `.apk` é um arquivo **ZIP padrão** contendo normalmente:
- `AndroidManifest.xml` — **não é texto!** Está em formato binário **AXML**.
- `classes.dex` (e `classes2.dex`, `classes3.dex` em apps MultiDex) — bytecode Dalvik.
- `resources.arsc` — tabela binária compilada de strings, cores, estilos e IDs (`R.*`).
- `res/` — ícones (`mipmap-*`, `drawable-*`), layouts binários, etc.
- `assets/` — arquivos brutos do jogo (texturas, shaders, dados Unity/Unreal).
- `lib/` — bibliotecas nativas em formato **ELF**:
  - `lib/arm64-v8a/*.so` (mais comum em jogos modernos)
  - `lib/armeabi-v7a/*.so` (ARM 32-bit legado)
  - `lib/x86_64/*.so` (excelente alvo inicial para a Etapa 3)

---

## 2. Formato AXML (`AndroidManifest.xml` binário)
Os chunks do AXML são sempre *little-endian* e começam com um cabeçalho de 8 bytes:
- `type` (`u16`)
- `header_size` (`u16`)
- `chunk_size` (`u32`)

Tipos de chunk principais:
- `0x0003` — `RES_XML_TYPE` (raiz do arquivo)
- `0x0001` — `RES_STRING_POOL_TYPE` (tabela com todas as strings do XML; os atributos apontam para índices aqui)
- `0x0180` — `RES_XML_RESOURCE_MAP_TYPE` (mapa de IDs de atributos do Android, como `android:name`, `android:icon`)
- `0x0102` — `RES_XML_START_ELEMENT_TYPE` (abertura de tag, ex: `<manifest>`, `<application>`, `<activity>`)
- `0x0103` — `RES_XML_END_ELEMENT_TYPE` (fechamento de tag)

---

## 3. Formato DEX (`classes.dex`)
Todo arquivo `.dex` começa com a assinatura de 8 bytes:
- `64 65 78 0A 30 33 35 00` (`"dex\n035\0"`, ou `037`/`038`/`039` em versões mais novas).

Seções principais no cabeçalho (112 bytes):
1. `checksum` (Adler32) e `signature` (SHA-1)
2. `file_size`
3. `string_ids_size` / `string_ids_off`
4. `type_ids_size` / `type_ids_off`
5. `proto_ids_size` / `proto_ids_off` (assinaturas de métodos)
6. `field_ids_size` / `field_ids_off`
7. `method_ids_size` / `method_ids_off`
8. `class_defs_size` / `class_defs_off` (definições das classes e ponteiros para `code_item` com os opcodes Dalvik)
