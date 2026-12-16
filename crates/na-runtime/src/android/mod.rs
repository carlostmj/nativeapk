pub mod collections;
pub mod framework;

use na_dex::{
    DalvikHostBridge, DalvikValue, DalvikVm, DexFile, HostCallOutcome, InvokeKind, VmExecutionTrace,
};

pub use collections::{JdkClass, JdkStore};
pub use framework::{
    AndroidLogEntry, AndroidLogLevel, FrameworkClass, FrameworkState, RenderedUiElement,
};

#[derive(Debug, Default)]
pub struct AndroidFrameworkBridge {
    pub framework: FrameworkState,
    pub jdk: JdkStore,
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
        match self.framework.handle_invoke(class_desc, method_name, args) {
            HostCallOutcome::Unhandled => self.jdk.handle_invoke(class_desc, method_name, args),
            handled => handled,
        }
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
    pub unhandled_calls: Vec<String>,
    pub error: Option<String>,
}

/// Tenta instanciar `main_activity` e executar `onCreate(null)` nos `DexFile` fornecidos.
pub fn run_activity_on_create(dex_files: &[DexFile], main_activity: &str) -> ActivityLaunchReport {
    let mut report = ActivityLaunchReport {
        main_activity: main_activity.to_string(),
        ..Default::default()
    };

    for dex in dex_files {
        if dex.find_class(main_activity).is_none() {
            continue;
        }
        let mut vm = DalvikVm::default();
        let mut bridge = AndroidFrameworkBridge::default();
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
        report.unhandled_calls = trace.unhandled_calls;
        return report;
    }

    report.error = Some(format!(
        "classe `{main_activity}` não encontrada nos classes*.dex"
    ));
    report
}
