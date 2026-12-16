use std::env;
use std::path::PathBuf;
use std::process::Command;

use na_packager::PackTargetOs;

pub fn stub_filename() -> String {
    format!("na-stub{}", PackTargetOs::current().extension())
}

pub fn find_or_build_stub() -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe
        .parent()
        .ok_or_else(|| "diretório do executável inválido".to_string())?;
    let candidate = dir.join(stub_filename());
    if candidate.exists() {
        return Ok(candidate);
    }

    println!("Compilando stub nativo (na-stub)...");
    let is_release = dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n == "release")
        .unwrap_or(false);

    let mut cmd = Command::new("cargo");
    cmd.args(["build", "-p", "na-stub"]);
    if is_release {
        cmd.arg("--release");
    }
    let status = cmd
        .status()
        .map_err(|e| format!("falha ao invocar cargo para na-stub: {e}"))?;
    if !status.success() {
        return Err("falha ao compilar na-stub".into());
    }
    if candidate.exists() {
        Ok(candidate)
    } else {
        Err(format!("na-stub não encontrado em {}", candidate.display()))
    }
}
