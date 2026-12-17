#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum NaHostOs {
    NA_HOST_OS_UNKNOWN = 0,
    NA_HOST_OS_WINDOWS = 1,
    NA_HOST_OS_LINUX = 2,
} NaHostOs;

typedef enum NaHostArch {
    NA_HOST_ARCH_UNKNOWN = 0,
    NA_HOST_ARCH_X86_64 = 1,
    NA_HOST_ARCH_AARCH64 = 2,
} NaHostArch;

typedef enum NaSubsystemState {
    NA_SUBSYSTEM_UNIMPLEMENTED = 0,
    NA_SUBSYSTEM_EXPERIMENTAL = 1,
    NA_SUBSYSTEM_READY = 2,
} NaSubsystemState;

typedef enum NaElfStatus {
    NA_ELF_OK = 0,
    NA_ELF_INVALID_MAGIC = 1,
    NA_ELF_UNSUPPORTED_CLASS = 2,
    NA_ELF_UNSUPPORTED_ARCH = 3,
    NA_ELF_INVALID_BOUNDS = 4,
    NA_ELF_MEMORY_ERROR = 5,
    NA_ELF_RELOC_ERROR = 6,
} NaElfStatus;

typedef enum NaElfArch {
    NA_ELF_ARCH_UNKNOWN = 0,
    NA_ELF_ARCH_X86_64 = 1,
    NA_ELF_ARCH_AARCH64 = 2,
    NA_ELF_ARCH_X86 = 3,
    NA_ELF_ARCH_ARM = 4,
} NaElfArch;

typedef enum NaGraphicsBackend {
    NA_GFX_NONE = 0,
    NA_GFX_WIN32_WGL = 1,
    NA_GFX_LINUX_GLX_EGL = 2,
} NaGraphicsBackend;

typedef struct NaGpuProbeReport {
    NaGraphicsBackend backend;
    uint8_t context_created;
    const char* vendor;
    const char* renderer;
    const char* version;
} NaGpuProbeReport;

typedef struct NaArm64AnalysisReport {
    NaElfStatus status;
    uint32_t total_insns;
    uint32_t known_insns;
    uint32_t branch_insns;
    uint32_t call_bl_insns;
    uint32_t ret_insns;
    uint32_t adrp_insns;
    uint32_t load_store_insns;
    uint32_t svc_insns;
} NaArm64AnalysisReport;

typedef struct NaArm64ExecReport {
    NaElfStatus status;
    uint8_t found_symbol;
    uint64_t return_value;
    uint32_t steps_executed;
    uint32_t extern_calls;
    uint64_t end_pc;
} NaArm64ExecReport;

typedef struct NaArm64LibraryInput {
    const char* name;
    const uint8_t* data;
    size_t len;
} NaArm64LibraryInput;

typedef struct NaArm64GroupLoadReport {
    uint32_t status;
    uint32_t libraries_loaded;
    uint32_t constructors_run;
    uint32_t relocations_applied;
    uint32_t unresolved_imports;
    uint32_t unsupported_relocations;
    uint64_t constructor_instructions;
    uint32_t constructors_timed_out;
    uint32_t jni_onload_called;
    uint32_t jni_onload_succeeded;
    uint32_t jni_onload_failed;
    uint32_t native_methods_registered;
    uint64_t jni_onload_instructions;
    uint32_t jni_onload_timed_out;
    uint32_t native_loader_called;
    uint32_t native_loader_succeeded;
    uint64_t native_loader_instructions;
} NaArm64GroupLoadReport;

typedef enum NaAudioBackend {
    NA_AUDIO_NONE = 0,
    NA_AUDIO_WIN32_WAVEOUT = 1,
    NA_AUDIO_LINUX_PULSE = 2,
} NaAudioBackend;

typedef struct NaAudioProbeReport {
    NaAudioBackend backend;
    uint8_t ready;
    uint32_t device_count;
    uint32_t active_streams;
} NaAudioProbeReport;

typedef enum NaNativeActivityStatus {
    NA_ACTIVITY_OK = 0,
    NA_ACTIVITY_NO_ENTRY_POINT = 1,
    NA_ACTIVITY_INVALID_MODULE = 2,
} NaNativeActivityStatus;

typedef struct NaNativeActivityReport {
    NaNativeActivityStatus status;
    uint8_t has_on_create;
    uint8_t callbacks_registered;
    uint8_t invoked_start;
    uint8_t invoked_resume;
    uint8_t invoked_window_created;
    uint8_t invoked_window_destroyed;
    uint8_t invoked_destroy;
    uint64_t instance_ptr;
} NaNativeActivityReport;

typedef struct NaNativeInfo {
    uint32_t abi_version;
    NaHostOs host_os;
    NaHostArch host_arch;
    NaSubsystemState elf_loader_state;
    NaSubsystemState graphics_bridge_state;
    NaSubsystemState arm64_translator_state;
} NaNativeInfo;

typedef struct NaElfInspectReport {
    NaElfStatus status;
    NaElfArch arch;
    uint16_t elf_type;
    uint32_t load_segment_count;
    uint64_t virtual_span;
    uint32_t dynamic_symbol_count;
    uint32_t needed_lib_count;
    uint32_t jni_export_count;
    uint8_t has_jni_onload;
} NaElfInspectReport;

typedef struct NaElfLoadReport {
    NaElfStatus status;
    uint32_t module_id;
    uint64_t mapped_base;
    uint64_t mapped_size;
    uint32_t relocations_applied;
    uint32_t bionic_symbols_resolved;
    uint32_t stubbed_symbols;
    uint32_t fs_canary_patches;
    uint8_t has_jni_onload;
    uint64_t jni_onload_addr;
} NaElfLoadReport;

typedef struct NaJniCallReport {
    int32_t return_code;
    uint32_t classes_found;
    uint32_t fields_resolved;
    uint32_t methods_resolved;
    uint32_t natives_registered;
    uint32_t direct_buffers_created;
} NaJniCallReport;

/** Retorna metadados e estado dos subsistemas nativos C++20. */
NaNativeInfo na_native_get_info(void);

/** Inspeciona um binário ELF64 em memória sem mapeá-lo como executável. */
NaElfInspectReport na_native_inspect_elf(const uint8_t* data, size_t len);

/** Mapeia segmentos PT_LOAD de um ELF64 x86_64 em memória, aplica relocações e resolve Bionic. */
NaElfLoadReport na_native_load_elf(const uint8_t* data, size_t len);

/** Localiza um símbolo exportado pelo nome dentro de um módulo ELF carregado. */
uint64_t na_native_find_export(uint32_t module_id, const char* symbol_name);
uint64_t na_native_find_registered_native(const char* class_name, const char* method_name);
void na_native_register_library(uint32_t module_id, const char* library_name);
/** Writes the loaded ELF module and relative offset containing an address to stderr. */
void na_native_trace_guest_address(uint64_t address);
/** Supplies the loaded APK's PackageInfo values to the JNI bridge. */
void na_native_set_android_app_info(int32_t version_code, int32_t target_sdk);
void* na_native_dlopen(const char* library_name);
uint64_t na_native_dlsym(void* handle, const char* symbol_name);

/** Invoca `JNI_OnLoad(JavaVM*, nullptr)` de um módulo ELF carregado com ponte JNI. */
NaJniCallReport na_native_call_jni_onload(uint32_t module_id);

/** Exercita os exports `BufferUtils` de `libgdx.so` sobre a ponte `JNIEnv`. */
uint64_t na_native_smoke_test_libgdx(uint32_t module_id, int32_t size_bytes);

/** Testa criação de contexto OpenGL/GLES hardware no host. */
NaGpuProbeReport na_native_probe_gpu(void);

/** Anexa contexto OpenGL hardware a uma janela nativa (`HWND` no Windows). */
uint8_t na_native_gl_attach_window(void* native_hwnd);

/** Renderiza um frame OpenGL hardware na superfície anexada. */
void na_native_gl_render_frame(int32_t width, int32_t height, float phase_rad);

/** Libera o contexto OpenGL anexado à janela. */
void na_native_gl_detach_window(void);

/** Registra um arquivo de `assets/` em memória para leitura via `AAssetManager_*`. */
void na_native_register_asset(const char* path, const uint8_t* data, size_t len);

/** Limpa os assets registrados em memória. */
void na_native_clear_assets(void);

/** Retorna o total de assets registrados em memória. */
uint32_t na_native_asset_count(void);

/** Invoca uma função JNI `Java_*` simples recebendo `(JNIEnv*, jclass, int64, int64)` em ABI SysV. */
int64_t na_native_invoke_java_i64(uint64_t fn_addr, int64_t arg0, int64_t arg1);
int64_t na_native_invoke_java_i64_args(uint64_t fn_addr, uint64_t receiver,
                                       const uint64_t* args, size_t count);
void na_native_register_primitive_array(uint64_t handle, void* data, size_t count, size_t element_size);
void na_native_unregister_primitive_array(uint64_t handle);

/** Decodifica segmentos executáveis de um ELF64 `arm64-v8a` e contabiliza instruções. */
NaArm64AnalysisReport na_native_inspect_arm64_elf(const uint8_t* data, size_t len);

/** Mapeia um ELF64 `arm64-v8a` e interpreta um símbolo exportado com `(arg0, arg1)` em CPU AArch64. */
NaArm64ExecReport na_native_exec_arm64_export(const uint8_t* data, size_t len,
                                                const char* symbol_name,
                                                uint64_t arg0, uint64_t arg1);
/** Loads ARM64 ELF libraries into one shared guest address space and runs their constructors. */
NaArm64GroupLoadReport na_native_load_arm64_group(const NaArm64LibraryInput* libraries,
                                                   size_t library_count,
                                                   const char* initial_library_path);
/** Calls a registered ARM64 guest JNI method using its shared guest runtime. */
int64_t na_native_call_arm64_jni(const char* class_name, const char* method_name,
                                 uint64_t receiver, const uint64_t* args,
                                 size_t arg_count, uint64_t* steps_out,
                                 uint64_t* end_pc_out);

/** Executa `ANativeActivity_onCreate` (e opcionalmente o ciclo de vida inicial) em um módulo ELF64 carregado. */
NaNativeActivityReport na_native_run_native_activity(uint32_t module_id, uint8_t run_full_lifecycle);

/** Comandos diretos OpenGL no contexto anexado pelo host (ponte Java/Dalvik GLES20/GL10). */
void na_native_gl_begin_frame(int32_t width, int32_t height);
void na_native_gl_end_frame(void);
void na_native_gl_release_context(void);
uint8_t na_native_gl_make_context_current(void);
void na_native_gl_clear_color(float r, float g, float b, float a);
void na_native_gl_clear(uint32_t mask);
void na_native_gl_viewport(int32_t x, int32_t y, int32_t w, int32_t h);
void na_native_gl_enable(uint32_t cap);
void na_native_gl_disable(uint32_t cap);
void na_native_gl_blend_func(uint32_t sfactor, uint32_t dfactor);

/** Sondagem do backend de áudio (`OpenSLES`/`AAudio` → `waveOut`/Pulse). */
NaAudioProbeReport na_native_probe_audio(void);

/** Enfileira eventos Win32/Linux como `AInputEvent` (`action`: 0=DOWN, 1=UP, 2=MOVE). */
void na_native_push_motion_event(int32_t action, float x, float y, int32_t pointer_id);
void na_native_push_key_event(int32_t action, int32_t key_code);
uint32_t na_native_input_queue_count(void);
void na_native_clear_input_events(void);

#ifdef __cplusplus
}
#endif
