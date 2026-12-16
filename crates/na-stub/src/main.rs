#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod mode;
mod platform;

use std::env;
use std::process;

use na_apk::inspect_apk_file;
use na_packager::{read_embedded_payload, StubManifest};

use mode::{StubAction, StubLaunchPlan, StubSource};

fn load_manifest(source: &StubSource) -> Result<Option<StubManifest>, String> {
    match source {
        StubSource::DirectApk(path) => {
            let meta = inspect_apk_file(path).map_err(|e| e.to_string())?;
            Ok(Some(StubManifest::from_apk(&meta)))
        }
        StubSource::EmbeddedTrailer => {
            let exe = env::current_exe().map_err(|e| e.to_string())?;
            Ok(read_embedded_payload(&exe)
                .map_err(|e| e.to_string())?
                .map(|p| p.manifest))
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let plan = StubLaunchPlan::from_args(&args);

    if plan.action == StubAction::CheckOnly {
        platform::attach_parent_console();
    }

    let manifest = match load_manifest(&plan.source) {
        Ok(Some(m)) => m,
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
                "[na-stub] OK app=\"{}\" package={} version={} abis=\"{}\"",
                manifest.app_name, manifest.package_name, manifest.version_name, manifest.abis
            );
        }
        StubAction::ShowWindow => {
            if let Err(err) = platform::present_manifest(&manifest) {
                platform::attach_parent_console();
                eprintln!("na-stub erro ao abrir janela: {err}");
                process::exit(1);
            }
        }
    }
}
