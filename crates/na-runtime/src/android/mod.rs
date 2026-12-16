pub mod collections;
pub mod context;
pub mod framework;

use std::collections::BTreeMap;

use na_dex::{
    DalvikHostBridge, DalvikValue, DalvikVm, DexFile, HostCallOutcome, InvokeKind, VmExecutionTrace,
};

pub use collections::{JdkClass, JdkStore};
pub use context::{AppContextMeta, ContextClass, ContextState};
pub use framework::{
    AndroidLogEntry, AndroidLogLevel, FrameworkClass, FrameworkState, RenderedUiElement,
};

#[derive(Debug, Default)]
pub struct AndroidFrameworkBridge {
    pub framework: FrameworkState,
    pub jdk: JdkStore,
    pub context: ContextState,
}

impl AndroidFrameworkBridge {
    pub fn logs(&self) -> &[AndroidLogEntry] {
        &self.framework.logs
    }

    pub fn ui_elements(&self) -> &[RenderedUiElement] {
        &self.framework.ui_elements
    }
}

impl DalvikHostBridge for AndroidFrameworkBridge {
    fn on_invoke(
        &mut self,
        _kind: InvokeKind,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
    ) -> HostCallOutcome {
        if let HostCallOutcome::Handled(v) = self.framework.handle_invoke(class_desc, method_name, args)
        {
            return HostCallOutcome::Handled(v);
        }
        if let HostCallOutcome::Handled(v) = self.context.handle_invoke(class_desc, method_name) {
            return HostCallOutcome::Handled(v);
        }
        if let HostCallOutcome::Handled(v) = self.jdk.handle_invoke(class_desc, method_name, args) {
            return HostCallOutcome::Handled(v);
        }
        if let Some((mod_id, addr, sym, ret)) =
            self.framework.try_resolve_native_jni(class_desc, method_name, args)
        {
            self.framework
                .resolved_jni_exports
                .push(format!("{sym} (mod#{mod_id} @ 0x{addr:x}) -> 0x{ret:x}"));
            return HostCallOutcome::Handled(DalvikValue::Long(ret));
        }
        HostCallOutcome::Unhandled
    }

    fn on_invoke_with_arrays(
        &mut self,
        kind: InvokeKind,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
        arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        if class_desc == "Ljavax/microedition/khronos/egl/EGL10;"
            && method_name == "eglChooseConfig"
        {
            // eglChooseConfig(display, attrib_list, configs, config_size, num_config)
            if let Some(DalvikValue::Object { id, .. }) = args.last() {
                if let Some(vec) = arrays.get_mut(id) {
                    if let Some(slot) = vec.first_mut() {
                        *slot = DalvikValue::Int(1);
                    }
                }
            }
            self.context.gl_surface_requested = true;
            return HostCallOutcome::Handled(DalvikValue::Int(1));
        }
        self.on_invoke(kind, class_desc, method_name, args)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ActivityLaunchReport {
    pub main_activity: String,
    pub executed: bool,
    pub instructions_executed: usize,
    pub logs: Vec<AndroidLogEntry>,
    pub ui_elements: Vec<RenderedUiElement>,
    pub loaded_libraries: Vec<String>,
    pub loaded_elf_modules: Vec<u32>,
    pub resolved_jni_exports: Vec<String>,
    pub gl_surface_requested: bool,
    pub unhandled_calls: Vec<String>,
    pub recent_calls: Vec<String>,
    pub error: Option<String>,
}

/// Tenta instanciar `main_activity` e executar `onCreate(null)` nos `DexFile` fornecidos.
pub fn run_activity_on_create(dex_files: &[DexFile], main_activity: &str) -> ActivityLaunchReport {
    run_activity_on_create_with_context(
        dex_files,
        main_activity,
        BTreeMap::new(),
        AppContextMeta::default(),
    )
}

/// Compatibilidade com chamadas existentes passando bibliotecas nativas `x86_64`.
pub fn run_activity_on_create_with_libs(
    dex_files: &[DexFile],
    main_activity: &str,
    native_libs: BTreeMap<String, Vec<u8>>,
) -> ActivityLaunchReport {
    run_activity_on_create_with_context(
        dex_files,
        main_activity,
        native_libs,
        AppContextMeta::default(),
    )
}

/// Executa `onCreate(null)` com contexto real do APK e bibliotecas nativas `x86_64`.
pub fn run_activity_on_create_with_context(
    dex_files: &[DexFile],
    main_activity: &str,
    native_libs: BTreeMap<String, Vec<u8>>,
    app_meta: AppContextMeta,
) -> ActivityLaunchReport {
    let mut report = ActivityLaunchReport {
        main_activity: main_activity.to_string(),
        ..Default::default()
    };

    for dex in dex_files {
        if dex.find_class(main_activity).is_none() {
            continue;
        }
        let mut vm = DalvikVm::default();
        vm.set_static_field("Landroid/os/Build$VERSION;", "SDK_INT", DalvikValue::Int(34));
        vm.set_static_field("Landroid/os/Build$VERSION;", "RELEASE", DalvikValue::String("14".into()));
        vm.set_static_field("Landroid/os/Build;", "MODEL", DalvikValue::String("NativeAPK-PC".into()));
        vm.set_static_field("Landroid/os/Build;", "MANUFACTURER", DalvikValue::String("NativeAPK".into()));
        vm.set_static_field("Landroid/os/Build;", "BRAND", DalvikValue::String("NativeAPK".into()));
        vm.set_static_field("Landroid/os/Build;", "DEVICE", DalvikValue::String("generic_x86_64".into()));
        let mut bridge = AndroidFrameworkBridge::default();
        bridge.framework.set_available_native_libs(native_libs);
        bridge.context.meta = app_meta;
        let mut trace = VmExecutionTrace::default();

        let activity_obj = vm.alloc_object(DexFile::to_descriptor(main_activity));
        if let Ok((_, init_m)) = dex.find_method_in_class(main_activity, "<init>") {
            if let Err(e) = vm.execute_method(
                dex,
                &init_m,
                std::slice::from_ref(&activity_obj),
                &mut bridge,
                &mut trace,
            ) {
                report.error = Some(e.to_string());
            }
        }

        match dex.find_method_in_class(main_activity, "onCreate") {
            Ok((_, on_create)) => {
                report.executed = true;
                if let Err(e) = vm.execute_method(
                    dex,
                    &on_create,
                    &[activity_obj, DalvikValue::Null],
                    &mut bridge,
                    &mut trace,
                ) {
                    report.error = Some(e.to_string());
                }
            }
            Err(e) => {
                report.error = Some(e.to_string());
            }
        }

        report.instructions_executed = trace.instructions_executed;
        report.logs = bridge.framework.logs;
        report.ui_elements = bridge.framework.ui_elements;
        report.loaded_libraries = bridge.framework.loaded_libraries;
        report.loaded_elf_modules = bridge.framework.loaded_elf_modules;
        report.resolved_jni_exports = bridge.framework.resolved_jni_exports;
        report.gl_surface_requested = bridge.context.gl_surface_requested;
        report.unhandled_calls = trace.unhandled_calls;
        report.recent_calls = trace.recent_calls;
        return report;
    }

    report.error = Some(format!(
        "classe `{main_activity}` não encontrada nos classes*.dex"
    ));
    report
}
