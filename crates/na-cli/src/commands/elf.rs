use std::path::Path;

use na_apk::{read_apk_native_libs, AndroidAbi};
use na_runtime::{
    call_jni_onload, find_elf_export, inspect_arm64_elf_bytes, inspect_elf_bytes,
    load_elf_x86_64_bytes, run_native_activity, smoke_test_libgdx_buffer, ElfStatus,
    NativeActivityStatus,
};

pub fn execute(apk_path: &Path, load_x64: bool, analyze_arm64: bool) -> Result<(), String> {
    let load_abi = if cfg!(target_arch = "x86") {
        AndroidAbi::X86
    } else {
        AndroidAbi::X86_64
    };
    let filter = if load_x64 && !analyze_arm64 {
        Some(load_abi.clone())
    } else if analyze_arm64 && !load_x64 {
        Some(AndroidAbi::Arm64V8a)
    } else {
        None
    };
    let libs = read_apk_native_libs(apk_path, filter.as_ref()).map_err(|e| e.to_string())?;

    let bitness = if cfg!(target_arch = "x86") { 32 } else { 64 };
    println!("=== NativeAPK ELF{bitness} Analyzer & Loader ===");
    println!("Arquivo: {} ({} lib(s) encontradas)", apk_path.display(), libs.len());

    for (abi, name, bytes) in libs {
        let insp = inspect_elf_bytes(&bytes);
        println!(
            "  - lib/{abi}/{name} ({} bytes): status={} | arch={} | PT_LOAD={} | span=0x{:x} | syms={} | needed={} | JNI_OnLoad={} | Java_*={}",
            bytes.len(),
            insp.status,
            insp.arch,
            insp.load_segment_count,
            insp.virtual_span,
            insp.dynamic_symbol_count,
            insp.needed_lib_count,
            insp.has_jni_onload,
            insp.jni_export_count
        );

        if analyze_arm64 && abi == AndroidAbi::Arm64V8a && insp.status == ElfStatus::Ok {
            let a64 = inspect_arm64_elf_bytes(&bytes);
            let pct = if a64.total_insns > 0 {
                (a64.known_insns as f64 / a64.total_insns as f64) * 100.0
            } else {
                0.0
            };
            println!(
                "      [ARM64 Decode] status={} | insns={} | known={} ({pct:.1}%) | branches={} | bl={} | ret={} | adrp={} | ld/st={} | svc={}",
                a64.status,
                a64.total_insns,
                a64.known_insns,
                a64.branch_insns,
                a64.call_bl_insns,
                a64.ret_insns,
                a64.adrp_insns,
                a64.load_store_insns,
                a64.svc_insns
            );
        }

        if load_x64 && abi == load_abi && insp.status == ElfStatus::Ok
        {
            let loaded = load_elf_x86_64_bytes(&bytes);
            println!(
                "      [LOAD {abi}] id={} | status={} | base=0x{:x} | size=0x{:x} | relocs={} | bionic={} | stubs={} | fs_patch={} | JNI_OnLoad=0x{:x}",
                loaded.module_id,
                loaded.status,
                loaded.mapped_base,
                loaded.mapped_size,
                loaded.relocations_applied,
                loaded.bionic_symbols_resolved,
                loaded.stubbed_symbols,
                loaded.fs_canary_patches,
                loaded.jni_onload_addr
            );

            if loaded.status == ElfStatus::Ok && loaded.has_jni_onload {
                let jni = call_jni_onload(loaded.module_id);
                println!(
                    "      [JNI_OnLoad] ret=0x{:x} | classes={} | fields={} | methods={} | natives_registered={}",
                    jni.return_code,
                    jni.classes_found,
                    jni.fields_resolved,
                    jni.methods_resolved,
                    jni.natives_registered
                );
            }

            if abi == AndroidAbi::X86_64 && loaded.status == ElfStatus::Ok && name == "libgdx.so" {
                let buf_addr = smoke_test_libgdx_buffer(loaded.module_id, 256);
                println!(
                    "      [JNI libgdx BufferUtils(256B)] native_addr=0x{buf_addr:x}"
                );
            }

            if abi == AndroidAbi::X86_64
                && loaded.status == ElfStatus::Ok
                && find_elf_export(loaded.module_id, "ANativeActivity_onCreate").is_some()
            {
                let na_rep = run_native_activity(loaded.module_id, true);
                println!(
                    "      [ANativeActivity] status={} | callbacks={} | start={} | resume={} | win_created={} | destroy={}",
                    na_rep.status,
                    na_rep.callbacks_registered,
                    na_rep.invoked_start,
                    na_rep.invoked_resume,
                    na_rep.invoked_window_created,
                    na_rep.invoked_destroy
                );
                if na_rep.status != NativeActivityStatus::Ok {
                    return Err(format!("falha em ANativeActivity: {}", na_rep.status));
                }
            }
        }
    }

    Ok(())
}
