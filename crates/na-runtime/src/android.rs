use std::collections::BTreeMap;
use std::fmt;

use na_dex::{DalvikHostBridge, DalvikValue, DalvikVm, DexFile, HostCallOutcome, InvokeKind, VmExecutionTrace};

/// Nível de log do `android.util.Log`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AndroidLogLevel {
    Verbose,
    Debug,
    Info,
    Warn,
    Error,
}

impl AndroidLogLevel {
    pub fn from_method(name: &str) -> Option<Self> {
        match name {
            "v" => Some(Self::Verbose),
            "d" => Some(Self::Debug),
            "i" => Some(Self::Info),
            "w" => Some(Self::Warn),
            "e" => Some(Self::Error),
            _ => None,
        }
    }
}

impl fmt::Display for AndroidLogLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Verbose => f.write_str("V"),
            Self::Debug => f.write_str("D"),
            Self::Info => f.write_str("I"),
            Self::Warn => f.write_str("W"),
            Self::Error => f.write_str("E"),
        }
    }
}

/// Classes do Android Framework / JDK com stubs implementados na Etapa 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameworkClass {
    Log,
    Activity,
    TextView,
    StringBuilder,
    Object,
    Unknown,
}

impl FrameworkClass {
    pub fn from_descriptor(desc: &str) -> Self {
        match desc {
            "Landroid/util/Log;" => Self::Log,
            "Landroid/app/Activity;"
            | "Landroidx/appcompat/app/AppCompatActivity;"
            | "Landroidx/activity/ComponentActivity;" => Self::Activity,
            "Landroid/widget/TextView;" => Self::TextView,
            "Ljava/lang/StringBuilder;" => Self::StringBuilder,
            "Ljava/lang/Object;" => Self::Object,
            _ => Self::Unknown,
        }
    }
}

/// Elementos de UI capturados durante a execução de `onCreate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderedUiElement {
    TextLabel(String),
    LayoutResource(i32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidLogEntry {
    pub level: AndroidLogLevel,
    pub tag: String,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct AndroidFrameworkBridge {
    pub logs: Vec<AndroidLogEntry>,
    pub ui_elements: Vec<RenderedUiElement>,
    text_views: BTreeMap<u32, String>,
    string_builders: BTreeMap<u32, String>,
}

impl DalvikHostBridge for AndroidFrameworkBridge {
    fn on_invoke(
        &mut self,
        _kind: InvokeKind,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
    ) -> HostCallOutcome {
        match FrameworkClass::from_descriptor(class_desc) {
            FrameworkClass::Object if method_name == "<init>" => {
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            FrameworkClass::Log => self.handle_log(method_name, args),
            FrameworkClass::Activity => self.handle_activity(method_name, args),
            FrameworkClass::TextView => self.handle_text_view(method_name, args),
            FrameworkClass::StringBuilder => self.handle_string_builder(method_name, args),
            FrameworkClass::Object | FrameworkClass::Unknown => HostCallOutcome::Unhandled,
        }
    }
}

impl AndroidFrameworkBridge {
    fn handle_log(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let Some(level) = AndroidLogLevel::from_method(method_name) else {
            return HostCallOutcome::Unhandled;
        };
        let tag = args.first().map(DalvikValue::as_display).unwrap_or_default();
        let message = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
        self.logs.push(AndroidLogEntry {
            level,
            tag,
            message,
        });
        HostCallOutcome::Handled(DalvikValue::Int(0))
    }

    fn handle_activity(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        match method_name {
            "<init>" | "onCreate" => HostCallOutcome::Handled(DalvikValue::Void),
            "setContentView" => {
                match args.get(1) {
                    Some(DalvikValue::Int(layout_id)) => {
                        self.ui_elements
                            .push(RenderedUiElement::LayoutResource(*layout_id));
                    }
                    Some(DalvikValue::Object { id, .. }) => {
                        if let Some(txt) = self.text_views.get(id) {
                            self.ui_elements
                                .push(RenderedUiElement::TextLabel(txt.clone()));
                        }
                    }
                    _ => {}
                }
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_text_view(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let Some(DalvikValue::Object { id, .. }) = args.first() else {
            return HostCallOutcome::Unhandled;
        };
        match method_name {
            "<init>" => {
                self.text_views.entry(*id).or_default();
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "setText" => {
                let txt = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                self.text_views.insert(*id, txt);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_string_builder(
        &mut self,
        method_name: &str,
        args: &[DalvikValue],
    ) -> HostCallOutcome {
        let Some(DalvikValue::Object { id, .. }) = args.first() else {
            return HostCallOutcome::Unhandled;
        };
        match method_name {
            "<init>" => {
                let init = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                self.string_builders.insert(*id, init);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "append" => {
                let extra = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                self.string_builders.entry(*id).or_default().push_str(&extra);
                HostCallOutcome::Handled(args[0].clone())
            }
            "toString" => {
                let s = self
                    .string_builders
                    .get(id)
                    .cloned()
                    .unwrap_or_default();
                HostCallOutcome::Handled(DalvikValue::String(s))
            }
            _ => HostCallOutcome::Unhandled,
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
        report.logs = bridge.logs;
        report.ui_elements = bridge.ui_elements;
        report.unhandled_calls = trace.unhandled_calls;
        return report;
    }

    report.error = Some(format!(
        "classe `{main_activity}` não encontrada nos classes*.dex"
    ));
    report
}
