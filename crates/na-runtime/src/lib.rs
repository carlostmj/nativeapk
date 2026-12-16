//! Runtime de execução direta do NativeAPK.
//! Modularizado entre ponte FFI C++20 (`ffi`) e stubs do Android Framework (`android`).

pub mod android;
pub mod ffi;

pub use android::{
    run_activity_on_create, ActivityLaunchReport, AndroidFrameworkBridge, AndroidLogEntry,
    AndroidLogLevel, FrameworkClass, JdkClass, RenderedUiElement,
};
pub use ffi::{
    call_jni_onload, gl_attach_window, gl_detach_window, gl_render_frame, inspect_arm64_elf_bytes,
    inspect_elf_bytes, load_elf_x86_64_bytes, probe_gpu_opengl, query_native_core,
    smoke_test_libgdx_buffer, Arm64AnalysisReport, ElfArch, ElfInspectReport, ElfLoadReport,
    ElfStatus, GpuProbeReport, GraphicsBackend, HostArch, HostOs, JniCallReport, NativeCoreInfo,
    SubsystemState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeStage {
    FfiConnected,
    DalvikActive,
    NativeElfActive,
}

/// Retorna o status atual do módulo para diagnóstico.
pub fn module_status() -> &'static str {
    match current_stage() {
        RuntimeStage::FfiConnected => "active (FFI C++20 ligada)",
        RuntimeStage::DalvikActive => {
            "active (Etapa 2: FFI C++20 + stubs Android Activity/Log/TextView)"
        }
        RuntimeStage::NativeElfActive => "active (ELF + Bionic + GLES operacionais)",
    }
}

pub const fn current_stage() -> RuntimeStage {
    RuntimeStage::DalvikActive
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_cpp20_core_over_ffi() {
        let info = query_native_core();
        assert_eq!(info.abi_version, 2);
        assert_ne!(info.host_os, HostOs::Unknown);
        assert_ne!(info.host_arch, HostArch::Unknown);
        assert_eq!(info.elf_loader_state, SubsystemState::Experimental);
        assert_eq!(info.graphics_bridge_state, SubsystemState::Experimental);
        assert_eq!(info.arm64_translator_state, SubsystemState::Experimental);
    }

    #[test]
    fn framework_bridge_captures_logs_and_text_view() {
        use na_dex::{DalvikHostBridge, DalvikValue, InvokeKind};

        let mut bridge = AndroidFrameworkBridge::default();
        bridge.on_invoke(
            InvokeKind::Static,
            "Landroid/util/Log;",
            "i",
            &[
                DalvikValue::String("Demo".into()),
                DalvikValue::String("Running!".into()),
            ],
        );

        let tv = DalvikValue::Object {
            id: 7,
            class_name: "Landroid/widget/TextView;".into(),
        };
        bridge.on_invoke(
            InvokeKind::Direct,
            "Landroid/widget/TextView;",
            "<init>",
            std::slice::from_ref(&tv),
        );
        bridge.on_invoke(
            InvokeKind::Virtual,
            "Landroid/widget/TextView;",
            "setText",
            &[tv.clone(), DalvikValue::String("Olá do APK!".into())],
        );
        bridge.on_invoke(
            InvokeKind::Virtual,
            "Landroid/app/Activity;",
            "setContentView",
            &[
                DalvikValue::Object {
                    id: 1,
                    class_name: "Lcom/demo/MainActivity;".into(),
                },
                tv,
            ],
        );

        assert_eq!(bridge.logs().len(), 1);
        assert_eq!(bridge.logs()[0].message, "Running!");
        assert_eq!(
            bridge.ui_elements(),
            &[RenderedUiElement::TextLabel("Olá do APK!".into())]
        );
    }
}
