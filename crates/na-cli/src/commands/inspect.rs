use std::path::Path;

use na_apk::{inspect_apk_file, read_apk_icon_from_bytes};

pub fn execute(apk_path: &Path) -> Result<(), String> {
    let meta = inspect_apk_file(apk_path).map_err(|e| e.to_string())?;
    let apk_bytes = std::fs::read(apk_path).map_err(|e| e.to_string())?;
    let icon_bytes = read_apk_icon_from_bytes(&apk_bytes).map_err(|e| e.to_string())?;
    println!("=== NativeAPK Inspector ===");
    println!(
        "Arquivo: {} ({} bytes, {} entradas)",
        apk_path.display(),
        meta.file_size,
        meta.entry_count
    );
    println!("App Name: {}", meta.display_name());
    println!("Package: {}", meta.manifest.package_name);
    println!(
        "Icon: {} | extracted raster: {}",
        meta.manifest
            .app_icon
            .as_deref()
            .unwrap_or("<not declared>"),
        icon_bytes
            .as_ref()
            .map(|bytes| format!("{} bytes", bytes.len()))
            .unwrap_or_else(|| "not found".into())
    );
    println!(
        "Versão: {} (code: {})",
        meta.manifest
            .version_name
            .as_deref()
            .unwrap_or("<não informada>"),
        meta.manifest
            .version_code
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into())
    );
    println!(
        "SDK: min={} | target={}",
        meta.manifest
            .min_sdk
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into()),
        meta.manifest
            .target_sdk
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into())
    );
    println!(
        "MainActivity: {}",
        meta.manifest
            .main_activity
            .as_deref()
            .unwrap_or("<não declarada>")
    );
    println!(
        "DEX ({}): {}",
        meta.dex_files.len(),
        if meta.dex_files.is_empty() {
            "nenhum".into()
        } else {
            meta.dex_files.join(", ")
        }
    );
    println!(
        "Resources: {} | Assets: {}",
        if meta.has_resources_arsc {
            "sim"
        } else {
            "não"
        },
        meta.asset_count
    );

    if meta.native_libs.is_empty() {
        println!("ABIs Nativas: nenhuma (app Java/Kotlin puro)");
    } else {
        println!("ABIs Nativas:");
        for (abi, libs) in &meta.native_libs {
            let note = if abi.requires_arm_translation_on_x64() {
                " [requer tradução ARM em x86_64]"
            } else {
                ""
            };
            println!("  - {abi}{note}: {}", libs.join(", "));
        }
    }

    if !meta.manifest.permissions.is_empty() {
        println!("Permissões ({}):", meta.manifest.permissions.len());
        for perm in &meta.manifest.permissions {
            println!("  - {perm}");
        }
    }
    Ok(())
}
