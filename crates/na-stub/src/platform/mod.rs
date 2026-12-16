#[cfg(target_os = "windows")]
pub mod win32;

#[cfg(not(target_os = "windows"))]
pub mod linux;

use na_packager::StubManifest;
use na_runtime::DalvikSession;

use crate::mode::StubRenderMode;

pub fn present_app(
    manifest: &StubManifest,
    icon_bytes: Option<&[u8]>,
    vm_summary: &str,
    render_mode: StubRenderMode,
    session: Option<DalvikSession>,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win32::show_app_window(manifest, icon_bytes, vm_summary, render_mode, session)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (icon_bytes, render_mode, session);
        linux::show_app_summary(manifest, vm_summary)
    }
}

pub fn attach_parent_console() {
    #[cfg(target_os = "windows")]
    win32::attach_parent_console();
}
