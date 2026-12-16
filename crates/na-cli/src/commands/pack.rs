use std::path::{Path, PathBuf};

use na_apk::inspect_apk_file;
use na_packager::{pack_apk_to_executable, sanitize_filename, PackTargetOs};

use crate::stub_locator::find_or_build_stub;

pub fn execute(apk_path: &Path, output: Option<&Path>) -> Result<(), String> {
    let stub_exe = find_or_build_stub(apk_path)?;
    let out_path: PathBuf = match output {
        Some(p) => p.to_path_buf(),
        None => {
            let meta = inspect_apk_file(apk_path).map_err(|e| e.to_string())?;
            let base = sanitize_filename(meta.display_name());
            let ext = PackTargetOs::current().extension();
            Path::new("dist").join(format!("{base}{ext}"))
        }
    };

    let result =
        pack_apk_to_executable(apk_path, &stub_exe, &out_path).map_err(|e| e.to_string())?;

    println!("=== NativeAPK Packager ===");
    println!("App: {} ({})", result.manifest.app_name, result.manifest.package_name);
    println!("ABIs: {}", result.manifest.abis);
    println!(
        "Executável gerado: {} ({} bytes)",
        result.output_exe.display(),
        result.total_output_bytes
    );
    Ok(())
}
