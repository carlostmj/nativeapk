#[cfg(target_os = "windows")]
pub mod win32;

#[cfg(not(target_os = "windows"))]
pub mod linux;

use na_packager::StubManifest;

use crate::mode::StubRenderMode;

pub fn present_app(
    manifest: &StubManifest,
    vm_summary: &str,
    render_mode: StubRenderMode,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win32::show_app_window(manifest, vm_summary, render_mode)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = render_mode;
        linux::show_app_summary(manifest, vm_summary)
    }
}

pub fn attach_parent_console() {
    #[cfg(target_os = "windows")]
    win32::attach_parent_console();
}
