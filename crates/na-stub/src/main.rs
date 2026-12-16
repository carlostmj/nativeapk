#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod mode;
mod platform;

use std::env;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::process;

use na_apk::{inspect_apk_file, read_apk_dex_blobs, read_apk_dex_blobs_from_bytes};
use na_dex::DexFile;
use na_packager::{read_embedded_payload, StubManifest};
use na_runtime::{run_activity_on_create, ActivityLaunchReport, RenderedUiElement};

use mode::{StubAction, StubLaunchPlan, StubSource};

pub struct StubPresentation {
    pub manifest: StubManifest,
    pub vm_summary: String,
}

fn load_presentation(source: &StubSource) -> Result<Option<StubPresentation>, String> {
    let (manifest, dex_blobs) = match source {
        StubSource::DirectApk(path) => {
            let meta = inspect_apk_file(path).map_err(|e| e.to_string())?;
            let blobs = read_apk_dex_blobs(path).unwrap_or_default();
            (StubManifest::from_apk(&meta), blobs)
        }
        StubSource::EmbeddedTrailer => {
            let exe = env::current_exe().map_err(|e| e.to_string())?;
            let Some(payload) = read_embedded_payload(&exe).map_err(|e| e.to_string())? else {
                return Ok(None);
            };
            let blobs = read_embedded_dex_blobs(&exe, payload.apk_offset, payload.apk_len)
                .unwrap_or_default();
            (payload.manifest, blobs)
        }
    };

    let vm_summary = execute_vm_stage2(&manifest, dex_blobs);
    Ok(Some(StubPresentation {
        manifest,
        vm_summary,
    }))
}

fn read_embedded_dex_blobs(
    exe_path: &std::path::Path,
    apk_offset: u64,
    apk_len: u64,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut file = File::open(exe_path).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(apk_offset))
        .map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; apk_len as usize];
    file.read_exact(&mut buf).map_err(|e| e.to_string())?;
    read_apk_dex_blobs_from_bytes(&buf).map_err(|e| e.to_string())
}

fn execute_vm_stage2(manifest: &StubManifest, blobs: Vec<(String, Vec<u8>)>) -> String {
    let mut dexes = Vec::new();
    for (_name, bytes) in blobs {
        if let Ok(dex) = DexFile::parse(bytes) {
            dexes.push(dex);
        }
    }
    if dexes.is_empty() || manifest.main_activity.starts_with('<') {
        return "Dalvik VM (Etapa 2): nenhum bytecode DEX executável encontrado.".into();
    }
    let report = run_activity_on_create(&dexes, &manifest.main_activity);
    format_vm_report(&report)
}

fn format_vm_report(report: &ActivityLaunchReport) -> String {
    let mut lines = vec![format!(
        "Dalvik VM (Etapa 2): onCreate={} | {} instruções",
        if report.executed { "ok" } else { "não iniciado" },
        report.instructions_executed
    )];
    for elem in report.ui_elements.iter().take(2) {
        match elem {
            RenderedUiElement::TextLabel(t) => lines.push(format!("UI TextView: \"{t}\"")),
            RenderedUiElement::LayoutResource(id) => lines.push(format!("UI Layout: @0x{id:08x}")),
        }
    }
    for log in report.logs.iter().take(2) {
        lines.push(format!("Log/{} [{}]: {}", log.level, log.tag, log.message));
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
            process::exit(if plan.action == StubAction::CheckOnly { 2 } else { 1 });
        }
        Err(err) => {
            platform::attach_parent_console();
            eprintln!("na-stub erro: {err}");
            process::exit(1);
        }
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
            if let Err(err) = platform::present_app(&pres.manifest, &pres.vm_summary, plan.render_mode) {
                platform::attach_parent_console();
                eprintln!("na-stub erro ao abrir janela: {err}");
                process::exit(1);
            }
        }
    }
}
