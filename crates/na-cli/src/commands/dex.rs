use std::collections::BTreeMap;
use std::path::Path;

use na_apk::{
    inspect_apk_file, read_apk_assets, read_apk_dex_blobs, read_apk_native_libs, AndroidAbi,
};
use na_dex::DexFile;
use na_runtime::{
    clear_native_assets, native_asset_count, register_native_asset, start_dalvik_session,
    AppContextMeta, RenderedUiElement,
};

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
            clear_native_assets();
            let mut java_assets = BTreeMap::new();
            if let Ok(assets) = read_apk_assets(apk_path) {
                for (rel, bytes) in assets {
                    register_native_asset(&rel, &bytes);
                    java_assets.insert(rel, bytes);
                }
            }
            #[cfg(target_arch = "x86")]
            let runtime_abi = AndroidAbi::X86;
            #[cfg(not(target_arch = "x86"))]
            let runtime_abi = if meta.native_libs.contains_key(&AndroidAbi::X86_64) {
                AndroidAbi::X86_64
            } else if meta.native_libs.contains_key(&AndroidAbi::Arm64V8a) {
                AndroidAbi::Arm64V8a
            } else {
                AndroidAbi::X86_64
            };
            let libs: BTreeMap<String, Vec<u8>> =
                read_apk_native_libs(apk_path, Some(&runtime_abi))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(_, name, bytes)| (name, bytes))
                    .collect();
            let app_meta = AppContextMeta {
                package_name: meta.manifest.package_name.clone(),
                version_name: meta
                    .manifest
                    .version_name
                    .clone()
                    .unwrap_or_else(|| "1.0.0".into()),
                version_code: meta.manifest.version_code.unwrap_or(1) as i32,
            };
            let (mut session_opt, report) = start_dalvik_session(
                &parsed_dexes,
                main_act,
                libs,
                app_meta,
            );
            if let Some(session) = session_opt.as_mut() {
                session.set_java_assets(java_assets);
            }
            println!(
                "Executado: {} | Instruções: {} | Assets AAssetManager: {} | GLSurfaceView: {} | Renderer: {}",
                report.executed,
                report.instructions_executed,
                native_asset_count(),
                report.gl_surface_requested,
                report.has_gl_renderer
            );
            if !report.loaded_elf_modules.is_empty() {
                println!(
                    "Libs carregadas via System.loadLibrary: {:?} (ELF IDs: {:?})",
                    report.loaded_libraries, report.loaded_elf_modules
                );
            }
            if !report.resolved_jni_exports.is_empty() {
                println!(
                    "Chamadas JNI nativas executadas ({}): {}",
                    report.resolved_jni_exports.len(),
                    report.resolved_jni_exports.join(", ")
                );
            }
            if let Some(err) = report.error {
                println!("Nota/Erro VM: {err}");
                if !report.recent_calls.is_empty() {
                    println!("  Últimas chamadas: {}", report.recent_calls.join(" -> "));
                }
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
            if let Some(ref mut session) = session_opt {
                let activity_lifecycle = session.step_activity_lifecycle();
                println!("Activity onStart/onResume: {activity_lifecycle:?}");
                println!("Últimas chamadas Activity: {}", session.recent_calls().iter().rev().take(20).cloned().collect::<Vec<_>>().join(" -> "));
                if session.has_android_surface_callbacks() {
                    let surface_res = session.step_android_surface_created(820, 540);
                    println!("Android SurfaceHolder Lifecycle: {surface_res:?}");
                    println!("Últimas chamadas Surface: {}", session.recent_calls().iter().rev().take(30).cloned().collect::<Vec<_>>().join(" -> "));
                }
                if !session.resolved_jni_exports().is_empty() {
                    println!("JNI nativas após lifecycle/surface: {}", session.resolved_jni_exports().join(", "));
                }
                if !session.unhandled_calls().is_empty() {
                    println!(
                        "Chamadas sem suporte após lifecycle/surface ({}): {}",
                        session.unhandled_calls().len(),
                        session.unhandled_calls().iter().rev().take(8).cloned().collect::<Vec<_>>().join(", ")
                    );
                }
                if session.has_gl_renderer() {
                    let surf_res = session.step_gl_surface_created(820, 540);
                    let frame_res = session.step_gl_draw_frame();
                    println!(
                        "GLSurfaceView Lifecycle: onSurfaceCreated={:?} | onDrawFrame={:?} | GL calls={} ({})",
                        surf_res,
                        frame_res,
                        session.gl_draw_calls(),
                        session.gl_call_names().join(", ")
                    );
                    if frame_res.is_err() && !session.recent_calls().is_empty() {
                        println!(
                            "  Últimas chamadas GL frame: {}",
                            session.recent_calls().join(" -> ")
                        );
                    }
                    if !session.unhandled_calls().is_empty() {
                        println!(
                            "  Pendentes após GL frame ({}): {}",
                            session.unhandled_calls().len(),
                            session
                                .unhandled_calls()
                                .iter()
                                .rev()
                                .take(8)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                    }
                }
            }
        }
    }

    Ok(())
}
