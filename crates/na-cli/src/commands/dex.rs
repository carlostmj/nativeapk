use std::collections::BTreeMap;
use std::path::Path;

use na_apk::{inspect_apk_file, read_apk_dex_blobs, read_apk_native_libs, AndroidAbi};
use na_dex::DexFile;
use na_runtime::{run_activity_on_create_with_libs, RenderedUiElement};

pub fn execute(apk_path: &Path, run_vm: bool) -> Result<(), String> {
    let meta = inspect_apk_file(apk_path).map_err(|e| e.to_string())?;
    let blobs = read_apk_dex_blobs(apk_path).map_err(|e| e.to_string())?;

    println!("=== NativeAPK DEX Analyzer ===");
    println!("Arquivo: {} ({} arquivo(s) DEX)", apk_path.display(), blobs.len());

    let mut parsed_dexes = Vec::with_capacity(blobs.len());
    for (name, bytes) in blobs {
        let dex = DexFile::parse(bytes).map_err(|e| format!("{name}: {e}"))?;
        println!(
            "  - {name}: DEX v{} | strings={} | types={} | protos={} | fields={} | methods={} | classes={}",
            dex.header.version,
            dex.strings.len(),
            dex.types.len(),
            dex.protos.len(),
            dex.fields.len(),
            dex.methods.len(),
            dex.classes.len(),
        );
        parsed_dexes.push(dex);
    }

    if let Some(main_act) = meta.manifest.main_activity.as_deref() {
        for dex in &parsed_dexes {
            if let Some(cls) = dex.find_class(main_act) {
                println!(
                    "MainActivity encontrada: {} (super={})",
                    cls.class_name,
                    cls.superclass_name.as_deref().unwrap_or("<none>")
                );
                if let Ok(data) = dex.parse_class_data(cls) {
                    println!(
                        "  Métodos diretos: {} | virtuais: {} | campos: {}",
                        data.direct_methods.len(),
                        data.virtual_methods.len(),
                        data.static_fields.len() + data.instance_fields.len()
                    );
                    for m in data.direct_methods.iter().chain(data.virtual_methods.iter()).take(12) {
                        println!("    • {}", dex.method_display(m.method_idx));
                    }
                }
                break;
            }
        }

        if run_vm {
            println!("--- Executando {main_act}.onCreate na Mini VM Dalvik ---");
            let libs: BTreeMap<String, Vec<u8>> =
                read_apk_native_libs(apk_path, Some(&AndroidAbi::X86_64))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(_, name, bytes)| (name, bytes))
                    .collect();
            let report = run_activity_on_create_with_libs(&parsed_dexes, main_act, libs);
            println!("Executado: {} | Instruções: {}", report.executed, report.instructions_executed);
            if !report.loaded_elf_modules.is_empty() {
                println!(
                    "Libs carregadas via System.loadLibrary: {:?} (ELF IDs: {:?})",
                    report.loaded_libraries, report.loaded_elf_modules
                );
            }
            if let Some(err) = report.error {
                println!("Nota/Erro VM: {err}");
            }
            for log in &report.logs {
                println!("  [Log/{}] {}: {}", log.level, log.tag, log.message);
            }
            for elem in &report.ui_elements {
                match elem {
                    RenderedUiElement::TextLabel(t) => println!("  [UI TextView] \"{t}\""),
                    RenderedUiElement::LayoutResource(id) => println!("  [UI Layout] @0x{id:08x}"),
                }
            }
            if !report.unhandled_calls.is_empty() {
                println!(
                    "Chamadas ainda sem stub ({}): {}",
                    report.unhandled_calls.len(),
                    report
                        .unhandled_calls
                        .iter()
                        .take(8)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
        }
    }

    Ok(())
}
