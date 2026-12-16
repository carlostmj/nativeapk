use std::path::PathBuf;
use std::process::Command;

use na_runtime::{
    clear_native_assets, inspect_elf_bytes, load_elf_x86_64_bytes, register_native_asset,
    run_native_activity, ElfArch, ElfStatus, NativeActivityStatus,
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
