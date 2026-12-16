use std::path::PathBuf;
use std::process::Command;

use na_runtime::{
    clear_native_assets, exec_arm64_export, inspect_arm64_elf_bytes, inspect_elf_bytes,
    load_elf_x86_64_bytes, register_native_asset, run_native_activity, ElfArch, ElfStatus,
    NativeActivityStatus,
};

fn find_clang() -> Option<PathBuf> {
    if let Ok(out) = Command::new("clang").arg("--version").output() {
        if out.status.success() {
            return Some(PathBuf::from("clang"));
        }
    }
    let scoop_clang = PathBuf::from(r"V:\Dev\scoop\apps\llvm\current\bin\clang.exe");
    if scoop_clang.exists() {
        return Some(scoop_clang);
    }
    None
}

#[test]
fn loads_and_executes_real_clang_ndk_anativeactivity_elf64() {
    let Some(clang) = find_clang() else {
        eprintln!("clang não encontrado; pulando compilação dinâmica de ELF64 NDK.");
        return;
    };

    let tmp_dir = std::env::temp_dir().join("nativeapk_ndk_it");
    std::fs::create_dir_all(&tmp_dir).expect("criar dir temporário");
    let c_path = tmp_dir.join("test_ndk_activity.c");
    let so_path = tmp_dir.join("libtestndk.so");

    let c_src = r#"
typedef unsigned long size_t;
typedef struct ANativeActivityCallbacks {
    void (*onStart)(void*);
    void (*onResume)(void*);
    void* (*onSaveInstanceState)(void*, size_t*);
    void (*onPause)(void*);
    void (*onStop)(void*);
    void (*onDestroy)(void*);
    void (*onWindowFocusChanged)(void*, int);
    void (*onNativeWindowCreated)(void*, void*);
    void (*onNativeWindowResized)(void*, void*);
    void (*onNativeWindowRedrawNeeded)(void*, void*);
    void (*onNativeWindowDestroyed)(void*, void*);
    void (*onInputQueueCreated)(void*, void*);
    void (*onInputQueueDestroyed)(void*, void*);
    void (*onContentRectChanged)(void*, const void*);
    void (*onConfigurationChanged)(void*);
    void (*onLowMemory)(void*);
} ANativeActivityCallbacks;

typedef struct ANativeActivity {
    ANativeActivityCallbacks* callbacks;
    void* vm;
    void* env;
    void* clazz;
    const char* internalDataPath;
    const char* externalDataPath;
    int sdkVersion;
    int pad;
    void* instance;
    void* assetManager;
    const char* obbPath;
} ANativeActivity;

extern void* AAssetManager_open(void*, const char*, int);
extern int AAsset_read(void*, void*, size_t);
extern void AAsset_close(void*);
extern void glClearColor(float, float, float, float);
extern void glClear(unsigned int);
extern unsigned int glGetError(void);

static unsigned long g_magic = 0;

static void on_start(void* act) {
    ANativeActivity* a = (ANativeActivity*)act;
    void* asset = AAssetManager_open(a->assetManager, "level.txt", 0);
    if (asset) {
        char buf[16];
        int n = AAsset_read(asset, buf, sizeof(buf));
        AAsset_close(asset);
        if (n >= 4 && buf[0] == 'N' && buf[1] == 'A' && buf[2] == 'T' && buf[3] == 'V') {
            g_magic += 100;
        }
    }
}

static void on_resume(void* act) {
    (void)act;
    g_magic += 20;
}

static void on_win_created(void* act, void* win) {
    (void)act;
    (void)win;
    glClearColor(0.1f, 0.2f, 0.3f, 1.0f);
    glClear(0x4000u);
    (void)glGetError();
    g_magic += 3;
}

static void on_win_destroyed(void* act, void* win) {
    (void)act;
    (void)win;
    g_magic += 1000;
}

static void on_destroy(void* act) {
    ANativeActivity* a = (ANativeActivity*)act;
    a->instance = (void*)g_magic;
}

__attribute__((visibility("default")))
void ANativeActivity_onCreate(ANativeActivity* activity, void* savedState, size_t savedStateSize) {
    (void)savedState;
    (void)savedStateSize;
    g_magic = 0;
    activity->callbacks->onStart = on_start;
    activity->callbacks->onResume = on_resume;
    activity->callbacks->onNativeWindowCreated = on_win_created;
    activity->callbacks->onNativeWindowDestroyed = on_win_destroyed;
    activity->callbacks->onDestroy = on_destroy;
    activity->instance = (void*)0x1234;
}
"#;

    std::fs::write(&c_path, c_src).expect("escrever fonte C NDK");

    let status = Command::new(&clang)
        .args([
            "--target=x86_64-linux-android24",
            "-fuse-ld=lld",
            "-shared",
            "-nostdlib",
            "-fPIC",
            "-O2",
        ])
        .arg(&c_path)
        .arg("-o")
        .arg(&so_path)
        .status()
        .expect("executar clang para gerar .so Android x86_64");
    assert!(status.success(), "clang falhou ao compilar libtestndk.so");

    let bytes = std::fs::read(&so_path).expect("ler libtestndk.so");
    let insp = inspect_elf_bytes(&bytes);
    assert_eq!(insp.status, ElfStatus::Ok);
    assert_eq!(insp.arch, ElfArch::X86_64);

    clear_native_assets();
    register_native_asset("level.txt", b"NATV-OK");

    let loaded = load_elf_x86_64_bytes(&bytes);
    assert_eq!(loaded.status, ElfStatus::Ok);
    assert_eq!(loaded.stubbed_symbols, 0, "todos os símbolos NDK/GLES deveriam ser resolvidos");
    assert!(loaded.bionic_symbols_resolved >= 6);

    let act = run_native_activity(loaded.module_id, true);
    assert_eq!(act.status, NativeActivityStatus::Ok);
    assert!(act.has_on_create);
    assert!(act.callbacks_registered);
    assert!(act.invoked_start);
    assert!(act.invoked_resume);
    assert!(act.invoked_window_created);
    assert!(act.invoked_window_destroyed);
    assert!(act.invoked_destroy);
    assert_eq!(
        act.instance_ptr, 1123,
        "esperava 100 (AAsset) + 20 (resume) + 3 (GLES windowCreated) + 1000 (windowDestroyed)"
    );
}

#[test]
fn loads_and_executes_real_clang_arm64_elf64_function() {
    let Some(clang) = find_clang() else {
        eprintln!("clang não encontrado; pulando compilação dinâmica de ELF64 ARM64.");
        return;
    };

    let tmp_dir = std::env::temp_dir().join("nativeapk_arm64_it");
    std::fs::create_dir_all(&tmp_dir).expect("criar dir temporário arm64");
    let c_path = tmp_dir.join("test_arm64.c");
    let so_path = tmp_dir.join("libtestarm64.so");

    let c_src = r#"
__attribute__((visibility("default")))
unsigned long na_arm64_compute(unsigned long a, unsigned long b) {
    unsigned long acc = (a * 3UL) + (b ^ 0x5UL);
    for (unsigned long i = 1; i <= 5; ++i) {
        acc += (i & 1UL) ? (i * 2UL) : i;
    }
    return acc;
}
"#;
    std::fs::write(&c_path, c_src).expect("escrever fonte C arm64");

    let status = Command::new(&clang)
        .args([
            "--target=aarch64-linux-android24",
            "-fuse-ld=lld",
            "-shared",
            "-nostdlib",
            "-fPIC",
            "-O2",
        ])
        .arg(&c_path)
        .arg("-o")
        .arg(&so_path)
        .status()
        .expect("executar clang para gerar .so Android arm64-v8a");
    assert!(status.success(), "clang falhou ao compilar libtestarm64.so");

    let bytes = std::fs::read(&so_path).expect("ler libtestarm64.so");
    let insp = inspect_elf_bytes(&bytes);
    assert_eq!(insp.status, ElfStatus::Ok);
    assert_eq!(insp.arch, ElfArch::Aarch64);

    let a64 = inspect_arm64_elf_bytes(&bytes);
    assert_eq!(a64.status, ElfStatus::Ok);
    assert!(a64.total_insns > 0);
    assert_eq!(
        a64.known_insns, a64.total_insns,
        "esperava 100% das instruções AArch64 decodificadas ({}/{})",
        a64.known_insns, a64.total_insns
    );

    // a=10 -> 30; b=7 -> 7^5=2; acc=32; loop i=1..5: +2 +2 +6 +4 +10 = +24 -> 56
    let exec = exec_arm64_export(&bytes, "na_arm64_compute", 10, 7);
    assert_eq!(exec.status, ElfStatus::Ok);
    assert!(exec.found_symbol);
    assert!(exec.steps_executed > 0);
    assert_eq!(exec.return_value, 56);
}

#[test]
fn loads_and_executes_real_clang_arm64_with_bionic_assets_and_gles() {
    let Some(clang) = find_clang() else {
        eprintln!("clang não encontrado; pulando compilação dinâmica de ELF64 ARM64 NDK.");
        return;
    };

    let tmp_dir = std::env::temp_dir().join("nativeapk_arm64_ndk_it");
    std::fs::create_dir_all(&tmp_dir).expect("criar dir temporário arm64 ndk");
    let c_path = tmp_dir.join("test_arm64_ndk.c");
    let so_path = tmp_dir.join("libtestarm64ndk.so");

    let c_src = r#"
typedef unsigned long size_t;
extern void* malloc(size_t);
extern void free(void*);
extern void* AAssetManager_open(void*, const char*, int);
extern int AAsset_read(void*, void*, size_t);
extern void AAsset_close(void*);
extern void glClearColor(float, float, float, float);
extern void glClear(unsigned int);
extern unsigned int glGetError(void);

__attribute__((visibility("default")))
unsigned long na_arm64_run_ndk(unsigned long unused0, unsigned long unused1) {
    (void)unused0;
    (void)unused1;
    char* buf = (char*)malloc(32);
    if (!buf) return 0;

    void* asset = AAssetManager_open((void*)0xAA55, "stage4.txt", 0);
    if (!asset) {
        free(buf);
        return 1;
    }
    int n = AAsset_read(asset, buf, 16);
    AAsset_close(asset);

    glClearColor(0.25f, 0.5f, 0.75f, 1.0f);
    glClear(0x4000u);
    (void)glGetError();

    unsigned long sum = (n > 2) ? ((unsigned char)buf[0] + (unsigned char)buf[1] + (unsigned long)n) : 2;
    free(buf);
    return sum;
}
"#;
    std::fs::write(&c_path, c_src).expect("escrever fonte C arm64 ndk");

    let status = Command::new(&clang)
        .args([
            "--target=aarch64-linux-android24",
            "-fuse-ld=lld",
            "-shared",
            "-nostdlib",
            "-fPIC",
            "-O2",
        ])
        .arg(&c_path)
        .arg("-o")
        .arg(&so_path)
        .status()
        .expect("executar clang arm64 ndk");
    assert!(status.success(), "clang falhou ao compilar libtestarm64ndk.so");

    let bytes = std::fs::read(&so_path).expect("ler libtestarm64ndk.so");
    clear_native_assets();
    register_native_asset("stage4.txt", b"ARM64!");

    let exec = exec_arm64_export(&bytes, "na_arm64_run_ndk", 0, 0);
    assert_eq!(exec.status, ElfStatus::Ok);
    assert!(exec.found_symbol);
    assert!(exec.extern_calls >= 7, "esperava >=7 chamadas externas NDK/Bionic/GLES, obteve {}", exec.extern_calls);
    assert_eq!(exec.return_value, ('A' as u64) + ('R' as u64) + 6);
}
