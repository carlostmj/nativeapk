//! Runtime de execução direta do NativeAPK.
//! Modularizado entre ponte FFI C++20 (`ffi`) e stubs do Android Framework (`android`).

pub mod android;
pub mod ffi;

pub use android::{
    run_activity_on_create, run_activity_on_create_with_context, run_activity_on_create_with_libs,
    start_dalvik_session, ActivityLaunchReport, AndroidFrameworkBridge, AndroidLogEntry,
    AndroidLogLevel, AppContextMeta, ContextClass, DalvikSession, FrameworkClass, JdkClass,
    RenderedUiElement,
};
pub use ffi::{
    call_jni_onload, clear_input_events, clear_native_assets, exec_arm64_export, find_elf_export,
    find_registered_native,
    gl_attach_window, gl_begin_frame, gl_blend_func, gl_clear, gl_clear_color, gl_detach_window,
    gl_disable, gl_enable, gl_end_frame, gl_make_context_current, gl_release_context,
    gl_render_frame, gl_viewport, input_queue_count,
    inspect_arm64_elf_bytes, inspect_elf_bytes, invoke_java_i64, load_arm64_group, load_elf_bytes,
    load_elf_x86_64_bytes,
    native_asset_count, probe_audio_backend, probe_gpu_opengl, push_key_event, push_motion_event,
    query_native_core, register_native_asset, run_native_activity, set_android_app_info,
    smoke_test_libgdx_buffer,
    Arm64AnalysisReport, Arm64ExecReport, Arm64GroupLoadReport, AudioBackend, AudioProbeReport, ElfArch,
    ElfInspectReport, ElfLoadReport, ElfStatus, GpuProbeReport, GraphicsBackend, HostArch, HostOs,
    JniCallReport, KeyAction, MotionAction, NativeActivityReport, NativeActivityStatus,
    NativeCoreInfo, SubsystemState,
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

    #[test]
    fn system_load_library_triggers_elf_loader_and_jni_mangle() {
        use na_dex::{DalvikHostBridge, DalvikValue, InvokeKind};

        assert_eq!(
            android::framework::jni_mangle("Lcom/badlogic/gdx/utils/BufferUtils;", "freeMemory"),
            "Java_com_badlogic_gdx_utils_BufferUtils_freeMemory"
        );

        // ELF64 x86_64 sintético mínimo
        let mut elf = vec![0u8; 4096];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2; // ELF64
        elf[5] = 1; // LE
        elf[6] = 1;
        elf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        elf[18..20].copy_from_slice(&62u16.to_le_bytes()); // EM_X86_64
        elf[20..24].copy_from_slice(&1u32.to_le_bytes());
        elf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
        elf[52..54].copy_from_slice(&64u16.to_le_bytes());
        elf[54..56].copy_from_slice(&56u16.to_le_bytes());
        elf[56..58].copy_from_slice(&1u16.to_le_bytes()); // e_phnum
        let ph = 64;
        elf[ph..ph + 4].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
        elf[ph + 4..ph + 8].copy_from_slice(&5u32.to_le_bytes()); // PF_R | PF_X
        elf[ph + 32..ph + 40].copy_from_slice(&4096u64.to_le_bytes());
        elf[ph + 40..ph + 48].copy_from_slice(&4096u64.to_le_bytes());

        let mut bridge = AndroidFrameworkBridge::default();
        bridge
            .framework
            .set_available_native_libs(std::collections::BTreeMap::from([(
                "libdemo.so".to_string(),
                elf,
            )]));

        bridge.on_invoke(
            InvokeKind::Static,
            "Ljava/lang/System;",
            "loadLibrary",
            &[DalvikValue::String("demo".into())],
        );

        assert_eq!(bridge.framework.loaded_libraries, vec!["demo"]);
        assert_eq!(bridge.framework.loaded_elf_modules.len(), 1);
    }

    #[test]
    fn registers_and_counts_assets_in_native_manager() {
        clear_native_assets();
        register_native_asset("shaders/main.vert", b"void main(){}");
        assert_eq!(native_asset_count(), 1);
        clear_native_assets();
        assert_eq!(native_asset_count(), 0);
    }

    #[test]
    fn nio_int_buffer_and_shader_status_work_together() {
        use std::collections::BTreeMap;
        use na_dex::{DalvikHostBridge, DalvikValue, HostCallOutcome, InvokeKind};

        let mut bridge = AndroidFrameworkBridge::default();
        let mut arrays = BTreeMap::new();

        let HostCallOutcome::Handled(bb) = bridge.on_invoke(
            InvokeKind::Static,
            "Ljava/nio/ByteBuffer;",
            "allocateDirect",
            &[DalvikValue::Int(4)],
        ) else {
            panic!("esperava ByteBuffer");
        };
        let HostCallOutcome::Handled(intbuf) = bridge.on_invoke(
            InvokeKind::Virtual,
            "Ljava/nio/ByteBuffer;",
            "asIntBuffer",
            std::slice::from_ref(&bb),
        ) else {
            panic!("esperava IntBuffer");
        };

        bridge.on_invoke_with_arrays(
            InvokeKind::Static,
            "Landroid/opengl/GLES20;",
            "glGetShaderiv",
            &[DalvikValue::Int(2), DalvikValue::Int(0x8B81), intbuf.clone()],
            &mut arrays,
        );
        let HostCallOutcome::Handled(status) = bridge.on_invoke(
            InvokeKind::Virtual,
            "Ljava/nio/IntBuffer;",
            "get",
            &[intbuf, DalvikValue::Int(0)],
        ) else {
            panic!("esperava retorno de IntBuffer.get");
        };
        assert_eq!(status, DalvikValue::Int(1));
    }

    #[test]
    fn audio_probe_and_input_queue_work_over_ffi() {
        let audio = probe_audio_backend();
        assert_ne!(audio.backend, AudioBackend::None);

        clear_input_events();
        assert_eq!(input_queue_count(), 0);
        push_motion_event(MotionAction::Down, 120.0, 240.0, 0);
        push_key_event(KeyAction::Down, 0x20);
        assert_eq!(input_queue_count(), 2);
        clear_input_events();
        assert_eq!(input_queue_count(), 0);
    }
}
