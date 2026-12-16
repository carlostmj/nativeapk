use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use na_apk::{inspect_apk_file, AndroidAbi};
use na_packager::PackTargetOs;

pub fn stub_filename() -> String {
    format!("na-stub{}", PackTargetOs::current().extension())
}

pub fn find_or_build_stub(apk_path: &Path) -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe
        .parent()
        .ok_or_else(|| "diretório do executável inválido".to_string())?;
    let meta = inspect_apk_file(apk_path).map_err(|e| e.to_string())?;
    let needs_x86 = meta.native_libs.contains_key(&AndroidAbi::X86)
        && !meta.native_libs.contains_key(&AndroidAbi::X86_64);
    let is_release = dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n == "release")
        .unwrap_or(false);
    let profile = if is_release { "release" } else { "debug" };
    let target_dir = dir.parent().ok_or_else(|| "diretório target inválido".to_string())?;
    let running_i686 = target_dir
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "i686-pc-windows-gnu");
    let candidate = if needs_x86 && !running_i686 {
        target_dir.join("i686-pc-windows-gnu").join(profile).join(stub_filename())
    } else {
        dir.join(stub_filename())
    };
    if candidate.exists() {
        return Ok(candidate);
    }

    println!("Compilando stub nativo (na-stub)...");
    let mut cmd = Command::new("cargo");
    cmd.args(["build", "-p", "na-stub"]);
    if needs_x86 {
        if !running_i686 && !command_exists("i686-w64-mingw32-g++") {
            return Err("este APK precisa do helper x86; instale o toolchain MinGW i686 (i686-w64-mingw32-g++) e o target Rust i686-pc-windows-gnu".into());
        }
        cmd.args(["--target", "i686-pc-windows-gnu"]);
        if !running_i686 {
            cmd.env("CXX_i686_pc_windows_gnu", "i686-w64-mingw32-g++");
        }
    }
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

fn command_exists(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
