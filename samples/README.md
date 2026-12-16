# Samples (APKs de Teste)

Coloque aqui os APKs usados para testes incrementais (não são versionados no Git).

## Sugestão de progressão de testes
1. **Etapa 1 (Inspector & Packager):** qualquer `.apk` pequeno (ex: app simples ou build `debug` do Android Studio).
2. **Etapa 2 (DEX VM):** APK "Hello World" puro em Java/Kotlin sem dependências de Google Play Services.
3. **Etapa 3 (ELF + OpenGL ES):** APK de exemplo do Android NDK (`native-activity` ou `gles3jni`) compilado com ABI `x86_64`.
4. **Etapa 4 (ARM64):** o mesmo sample NDK compilado apenas em `arm64-v8a`.
