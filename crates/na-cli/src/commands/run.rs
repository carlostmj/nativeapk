use std::path::Path;
use std::process::Command;

use crate::stub_locator::find_or_build_stub;

pub fn execute(apk_path: &Path, gl_mode: bool) -> Result<(), String> {
    let stub_exe = find_or_build_stub(apk_path)?;
    println!("Iniciando {} via {}...", apk_path.display(), stub_exe.display());
    let mut cmd = Command::new(&stub_exe);
    cmd.arg(apk_path);
    if gl_mode {
        cmd.arg("--gl");
    }
    let status = cmd
        .status()
        .map_err(|e| format!("falha ao iniciar na-stub: {e}"))?;
    if !status.success() {
        return Err(format!("na-stub encerrou com código {:?}", status.code()));
    }
    Ok(())
}
