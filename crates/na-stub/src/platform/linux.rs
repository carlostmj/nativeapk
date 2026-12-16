use na_packager::StubManifest;

pub fn show_app_summary(manifest: &StubManifest, vm_summary: &str) -> Result<(), String> {
    println!(
        "NativeAPK Stub: {} ({}) v{} | MainActivity={} | ABIs={}\n{}",
        manifest.app_name,
        manifest.package_name,
        manifest.version_name,
        manifest.main_activity,
        manifest.abis,
        vm_summary
    );
    Ok(())
}
