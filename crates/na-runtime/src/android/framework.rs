use std::collections::BTreeMap;
use std::fmt;

use na_dex::{DalvikValue, HostCallOutcome};

use crate::ffi::{call_jni_onload, find_elf_export, load_elf_x86_64_bytes, ElfStatus};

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

/// Classes do Android Framework com stubs implementados na Etapa 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameworkClass {
    Log,
    Activity,
    TextView,
    ViewConfiguration,
    StringBuilder,
    System,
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
            "Landroid/view/ViewConfiguration;" => Self::ViewConfiguration,
            "Ljava/lang/StringBuilder;" => Self::StringBuilder,
            "Ljava/lang/System;" => Self::System,
            "Ljava/lang/Object;" => Self::Object,
            _ => Self::Unknown,
        }
    }
}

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
pub struct FrameworkState {
    pub logs: Vec<AndroidLogEntry>,
    pub ui_elements: Vec<RenderedUiElement>,
    pub loaded_libraries: Vec<String>,
    pub loaded_elf_modules: Vec<u32>,
    pub resolved_jni_exports: Vec<String>,
    available_native_libs: BTreeMap<String, Vec<u8>>,
    text_views: BTreeMap<u32, String>,
    string_builders: BTreeMap<u32, String>,
}

impl FrameworkState {
    pub fn set_available_native_libs(&mut self, libs: BTreeMap<String, Vec<u8>>) {
        self.available_native_libs = libs;
    }

    pub fn try_resolve_native_jni(&self, class_desc: &str, method_name: &str) -> Option<(u32, u64, String)> {
        if self.loaded_elf_modules.is_empty() {
            return None;
        }
        let symbol = jni_mangle(class_desc, method_name);
        for &module_id in &self.loaded_elf_modules {
            if let Some(addr) = find_elf_export(module_id, &symbol) {
                return Some((module_id, addr, symbol));
            }
        }
        None
    }
    pub fn handle_invoke(
        &mut self,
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
            FrameworkClass::ViewConfiguration => handle_view_configuration(method_name),
            FrameworkClass::StringBuilder => self.handle_string_builder(method_name, args),
            FrameworkClass::System => self.handle_system(method_name, args),
            FrameworkClass::Object | FrameworkClass::Unknown => HostCallOutcome::Unhandled,
        }
    }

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
            "<init>" | "onCreate" | "finish" | "runOnUiThread" => {
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "getWindow" => HostCallOutcome::Handled(DalvikValue::Object {
                id: 2020,
                class_name: "Landroid/view/Window;".into(),
            }),
            "getWindowManager" => HostCallOutcome::Handled(DalvikValue::Object {
                id: 2002,
                class_name: "Landroid/view/WindowManager;".into(),
            }),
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

    fn handle_system(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        match method_name {
            "loadLibrary" => {
                let lib = args.first().map(DalvikValue::as_display).unwrap_or_default();
                if !lib.is_empty() {
                    self.loaded_libraries.push(lib.clone());
                    let so_name = format!("lib{lib}.so");
                    if let Some(bytes) = self.available_native_libs.get(&so_name) {
                        let loaded = load_elf_x86_64_bytes(bytes);
                        if loaded.status == ElfStatus::Ok {
                            self.loaded_elf_modules.push(loaded.module_id);
                            if loaded.has_jni_onload {
                                let _ = call_jni_onload(loaded.module_id);
                            }
                        }
                    }
                }
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "currentTimeMillis" => HostCallOutcome::Handled(DalvikValue::Long(1_700_000_000_000)),
            "nanoTime" => HostCallOutcome::Handled(DalvikValue::Long(1_000_000)),
            _ => HostCallOutcome::Unhandled,
        }
    }
}

fn handle_view_configuration(method_name: &str) -> HostCallOutcome {
    match method_name {
        "getLongPressTimeout" => HostCallOutcome::Handled(DalvikValue::Int(500)),
        "getTapTimeout" => HostCallOutcome::Handled(DalvikValue::Int(100)),
        _ => HostCallOutcome::Handled(DalvikValue::Int(0)),
    }
}

/// Gera o nome C mangled padrão JNI (`Java_pkg_Class_method`).
pub fn jni_mangle(class_desc: &str, method_name: &str) -> String {
    let trimmed = class_desc
        .strip_prefix('L')
        .unwrap_or(class_desc)
        .strip_suffix(';')
        .unwrap_or(class_desc);
    let mut out = String::from("Java_");
    for ch in trimmed.chars() {
        match ch {
            '/' => out.push('_'),
            '_' => out.push_str("_1"),
            c => out.push(c),
        }
    }
    out.push('_');
    for ch in method_name.chars() {
        if ch == '_' {
            out.push_str("_1");
        } else {
            out.push(ch);
        }
    }
    out
}
