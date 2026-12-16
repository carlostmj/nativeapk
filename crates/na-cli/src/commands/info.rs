use std::env;

use na_runtime::{probe_audio_backend, probe_gpu_opengl, query_native_core};

pub fn execute() {
    let native = query_native_core();
    let gpu = probe_gpu_opengl();
    let audio = probe_audio_backend();
    println!("=== NativeAPK System Check ===");
    println!("OS alvo: {}", env::consts::OS);
    println!("Arch alvo: {}", env::consts::ARCH);
    println!("APK module: {}", na_apk::module_status());
    println!("DEX module: {}", na_dex::module_status());
    println!("Runtime module: {}", na_runtime::module_status());
    println!("Packager module: {}", na_packager::module_status());
    println!(
        "Native C++20 Core: ABI v{} | OS={} | ARCH={} | ELF={} | GLES={} | ARM64={}",
        native.abi_version,
        native.host_os,
        native.host_arch,
        native.elf_loader_state,
        native.graphics_bridge_state,
        native.arm64_translator_state
    );
    println!(
        "GPU / OpenGL Bridge: backend={} | context={} | vendor={} | renderer={} | version={}",
        gpu.backend, gpu.context_created, gpu.vendor, gpu.renderer, gpu.version
    );
    println!(
        "Audio / Input Bridge: backend={} | ready={} | devices={} | active_streams={}",
        audio.backend, audio.ready, audio.device_count, audio.active_streams
    );
}
