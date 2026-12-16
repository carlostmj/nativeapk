use std::path::Path;

use na_apk::{read_apk_native_libs, AndroidAbi};
use na_runtime::{inspect_elf_bytes, load_elf_x86_64_bytes, ElfStatus};

pub fn execute(apk_path: &Path, load_x64: bool) -> Result<(), String> {
    let filter = if load_x64 {
        Some(AndroidAbi::X86_64)
    } else {
        None
    };
    let libs = read_apk_native_libs(apk_path, filter.as_ref()).map_err(|e| e.to_string())?;

    println!("=== NativeAPK ELF64 Analyzer & Loader ===");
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

        if load_x64 && abi == AndroidAbi::X86_64 && insp.status == ElfStatus::Ok {
            let loaded = load_elf_x86_64_bytes(&bytes);
            println!(
                "      [LOAD x86_64] status={} | base=0x{:x} | size=0x{:x} | relocs={} | bionic={} | stubs={} | JNI_OnLoad=0x{:x}",
                loaded.status,
                loaded.mapped_base,
                loaded.mapped_size,
                loaded.relocations_applied,
                loaded.bionic_symbols_resolved,
                loaded.stubbed_symbols,
                loaded.jni_onload_addr
            );
        }
    }

    Ok(())
}
