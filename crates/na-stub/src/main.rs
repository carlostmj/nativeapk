#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod mode;
mod platform;

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process;

use na_apk::{
    inspect_apk_bytes, inspect_apk_file, read_apk_assets_from_bytes, read_apk_dex_blobs_from_bytes,
    read_apk_icon_from_bytes, read_apk_native_libs_from_bytes, AndroidAbi,
};
use na_dex::DexFile;
use na_packager::{read_embedded_payload, StubManifest};
use na_runtime::{
    clear_native_assets, native_asset_count, register_native_asset, set_android_app_info,
    start_dalvik_session, ActivityLaunchReport, AppContextMeta, DalvikSession, RenderedUiElement,
};

use mode::{StubAction, StubLaunchPlan, StubRenderMode, StubSource};

pub struct StubPresentation {
    pub manifest: StubManifest,
    pub icon_bytes: Option<Vec<u8>>,
    pub vm_summary: String,
    pub gl_surface_requested: bool,
    pub session: Option<DalvikSession>,
}

fn load_presentation(source: &StubSource) -> Result<Option<StubPresentation>, String> {
    let (manifest, apk_bytes, asset_root) = match source {
        StubSource::DirectApk(path) => {
            let meta = inspect_apk_file(path).map_err(|e| e.to_string())?;
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            let root = path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
            (StubManifest::from_apk(&meta), bytes, root)
        }
        StubSource::EmbeddedTrailer => {
            let exe = env::current_exe().map_err(|e| e.to_string())?;
            let Some(payload) = read_embedded_payload(&exe).map_err(|e| e.to_string())? else {
                return Ok(None);
            };
            let bytes = read_embedded_bytes(&exe, payload.apk_offset, payload.apk_len)?;
            let root = exe.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
            (payload.manifest, bytes, root)
        }
    };

    let (vm_summary, gl_surface_requested, session) =
        execute_vm_pipeline(&manifest, &apk_bytes, &asset_root);
    let icon_bytes = read_apk_icon_from_bytes(&apk_bytes).ok().flatten();
    Ok(Some(StubPresentation {
        manifest,
        icon_bytes,
        vm_summary,
        gl_surface_requested,
        session,
    }))
}

fn read_embedded_bytes(
    exe_path: &std::path::Path,
    apk_offset: u64,
    apk_len: u64,
) -> Result<Vec<u8>, String> {
    let mut file = File::open(exe_path).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(apk_offset))
        .map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; apk_len as usize];
    file.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

fn execute_vm_pipeline(
    manifest: &StubManifest,
    apk_bytes: &[u8],
    asset_root: &Path,
) -> (String, bool, Option<DalvikSession>) {
    clear_native_assets();
    let apk_meta = inspect_apk_bytes(apk_bytes).ok();
    let version_code = apk_meta
        .as_ref()
        .and_then(|meta| meta.manifest.version_code)
        .unwrap_or(0)
        .min(i32::MAX as u32) as i32;
    let target_sdk = apk_meta
        .as_ref()
        .and_then(|meta| meta.manifest.target_sdk)
        .unwrap_or(28)
        .min(i32::MAX as u32) as i32;
    set_android_app_info(version_code, target_sdk);
    let mut java_assets = BTreeMap::new();
    if let Ok(assets) = read_apk_assets_from_bytes(apk_bytes) {
        for (rel, data) in assets {
            register_native_asset(&rel, &data);
            java_assets.insert(rel, data);
        }
    }
    let obb_dir = asset_root
        .join("Android")
        .join("obb")
        .join(&manifest.package_name);
    if let Ok(entries) = fs::read_dir(&obb_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("obb") {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else { continue };
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            let guest_path = format!(
                "/storage/emulated/0/Android/obb/{}/{}",
                manifest.package_name, name
            );
            let short_guest_path = format!("/obb/{name}");
            if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                eprintln!("[na-obb] mounted {} ({} bytes)", path.display(), bytes.len());
            }
            register_native_asset(&guest_path, &bytes);
            register_native_asset(&short_guest_path, &bytes);
        }
    }

    #[cfg(target_arch = "x86")]
    let runtime_abi = AndroidAbi::X86;
    #[cfg(not(target_arch = "x86"))]
    let runtime_abi = {
        let abis = apk_meta.as_ref().map(|meta| meta.abis()).unwrap_or_default();
        if abis.iter().any(|abi| **abi == AndroidAbi::X86_64) {
            AndroidAbi::X86_64
        } else if abis.iter().any(|abi| **abi == AndroidAbi::Arm64V8a) {
            AndroidAbi::Arm64V8a
        } else {
            AndroidAbi::X86_64
        }
    };
    let native_libs: BTreeMap<String, Vec<u8>> =
        read_apk_native_libs_from_bytes(apk_bytes, Some(&runtime_abi))
            .unwrap_or_default()
            .into_iter()
            .map(|(_, name, bytes)| (name, bytes))
            .collect();

    let blobs = read_apk_dex_blobs_from_bytes(apk_bytes).unwrap_or_default();
    let mut dexes = Vec::new();
    for (_name, bytes) in blobs {
        if let Ok(dex) = DexFile::parse(bytes) {
            dexes.push(dex);
        }
    }
    if dexes.is_empty() || manifest.main_activity.starts_with('<') {
        return (
            "Dalvik VM (Etapa 2): nenhum bytecode DEX executável encontrado.".into(),
            false,
            None,
        );
    }

    let meta = AppContextMeta {
        package_name: manifest.package_name.clone(),
        version_name: manifest.version_name.clone(),
        version_code,
    };
    let (mut session, report) =
        start_dalvik_session(&dexes, &manifest.main_activity, native_libs, meta);
    if let Some(active) = session.as_mut() {
        active.set_java_assets(java_assets);
    }
    let gl_req = report.gl_surface_requested;
    (format_vm_report(&report), gl_req, session)
}

fn format_vm_report(report: &ActivityLaunchReport) -> String {
    let mut lines = vec![format!(
        "Dalvik VM (Etapa 2): onCreate={} | {} instruções | Assets={} | GLSurfaceView={}",
        if report.executed {
            "ok"
        } else {
            "não iniciado"
        },
        report.instructions_executed,
        native_asset_count(),
        report.gl_surface_requested,
    )];
    if !report.loaded_elf_modules.is_empty() {
        lines.push(format!(
            "ELF64 carregados: {:?} | JNI nativas executadas: {}",
            report.loaded_elf_modules,
            report.resolved_jni_exports.len()
        ));
    }
    for elem in report.ui_elements.iter().take(2) {
        match elem {
            RenderedUiElement::TextLabel(t) => lines.push(format!("UI TextView: \"{t}\"")),
            RenderedUiElement::LayoutResource(id) => lines.push(format!("UI Layout: @0x{id:08x}")),
        }
    }
    for log in report.logs.iter().take(2) {
        lines.push(format!("Log/{} [{}]: {}", log.level, log.tag, log.message));
    }
    if let Some(err) = &report.error {
        lines.push(format!("Nota VM: {err}"));
    }
    if !report.unhandled_calls.is_empty() {
        lines.push(format!(
            "APIs pendentes ({}): {}",
            report.unhandled_calls.len(),
            report
                .unhandled_calls
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    lines.join("\n")
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let plan = StubLaunchPlan::from_args(&args);

    if plan.action == StubAction::CheckOnly {
        platform::attach_parent_console();
    }

    let pres = match load_presentation(&plan.source) {
        Ok(Some(p)) => p,
        Ok(None) => {
            platform::attach_parent_console();
            eprintln!("na-stub: nenhum APK embutido (NATVAPK1) e nenhum caminho .apk informado.");
            eprintln!("Use `na-cli pack <arquivo.apk>` para gerar um executável standalone.");
            process::exit(if plan.action == StubAction::CheckOnly {
                2
            } else {
                1
            });
        }
        Err(err) => {
            platform::attach_parent_console();
            eprintln!("na-stub erro: {err}");
            process::exit(1);
        }
    };

    let effective_render = if pres.gl_surface_requested {
        StubRenderMode::OpenGlSurface
    } else {
        plan.render_mode
    };

    match plan.action {
        StubAction::CheckOnly => {
            println!(
                "[na-stub] OK app=\"{}\" package={} version={} | {}",
                pres.manifest.app_name,
                pres.manifest.package_name,
                pres.manifest.version_name,
                pres.vm_summary.replace('\n', " | ")
            );
        }
        StubAction::ShowWindow => {
            if let Err(err) = platform::present_app(
                &pres.manifest,
                pres.icon_bytes.as_deref(),
                &pres.vm_summary,
                effective_render,
                pres.session,
            ) {
                platform::attach_parent_console();
                eprintln!("na-stub erro gráfico: {err}");
                process::exit(1);
            }
        }
    }
}
