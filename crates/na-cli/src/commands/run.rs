use std::path::Path;
use std::process::Command;

use crate::stub_locator::find_or_build_stub;

pub fn execute(apk_path: &Path) -> Result<(), String> {
    let stub_exe = find_or_build_stub()?;
    println!("Iniciando {} via {}...", apk_path.display(), stub_exe.display());
    let status = Command::new(&stub_exe)
        .arg(apk_path)
        .status()
        .map_err(|e| format!("falha ao iniciar na-stub: {e}"))?;
    if !status.success() {
        return Err(format!("na-stub encerrou com código {:?}", status.code()));
    }
    Ok(())
}
