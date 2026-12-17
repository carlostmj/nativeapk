use std::collections::BTreeMap;
use std::fmt;

use na_dex::{DalvikValue, HostCallOutcome};

use crate::ffi::{
    call_arm64_jni, call_jni_onload, find_elf_export, find_registered_native, invoke_java_i64_args,
    inspect_elf_bytes, load_arm64_group, load_elf_bytes, register_elf_library,
    register_native_primitive_array, unregister_native_primitive_array, ElfArch,
    Arm64GroupLoadReport, ElfStatus,
};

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
    View,
    ViewConfiguration,
    StringBuilder,
    System,
    Looper,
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
            "Landroid/view/View;"
            | "Landroid/view/ViewGroup;"
            | "Landroid/view/SurfaceView;"
            | "Landroid/widget/FrameLayout;"
            | "Landroid/widget/FrameLayout$LayoutParams;" => Self::View,
            "Landroid/view/ViewConfiguration;" => Self::ViewConfiguration,
            "Ljava/lang/StringBuilder;" => Self::StringBuilder,
            "Ljava/lang/System;" => Self::System,
            "Landroid/os/Looper;" => Self::Looper,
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

#[derive(Debug, Clone, Default)]
pub struct FrameworkState {
    pub logs: Vec<AndroidLogEntry>,
    pub ui_elements: Vec<RenderedUiElement>,
    pub loaded_libraries: Vec<String>,
    pub loaded_elf_modules: Vec<u32>,
    pub resolved_jni_exports: Vec<String>,
    available_native_libs: BTreeMap<String, Vec<u8>>,
    arm64_guest_load_attempted: bool,
    arm64_guest_load_report: Option<Arm64GroupLoadReport>,
    last_arm64_call_timed_out: bool,
    text_views: BTreeMap<u32, String>,
    string_builders: BTreeMap<u32, String>,
}

enum PendingJniArray {
    Long { id: u32, values: Vec<i64> },
    Byte { id: u32, values: Vec<i8> },
}

impl FrameworkState {
    pub fn set_available_native_libs(&mut self, libs: BTreeMap<String, Vec<u8>>) {
        self.available_native_libs = libs;
    }

    pub fn arm64_last_call_timed_out(&self) -> bool {
        self.last_arm64_call_timed_out
    }

    fn load_arm64_guest_group(&mut self, initial_library_path: &str) -> Option<Arm64GroupLoadReport> {
        if let Some(report) = self.arm64_guest_load_report {
            return Some(report);
        }
        if self.arm64_guest_load_attempted {
            return None;
        }
        if !self.available_native_libs.values().any(|bytes| {
            inspect_elf_bytes(bytes).arch == ElfArch::Aarch64
        }) {
            return None;
        }
        self.arm64_guest_load_attempted = true;
        let report = load_arm64_group(&self.available_native_libs, initial_library_path);
        self.arm64_guest_load_report = Some(report);
        if std::env::var_os("NA_TRACE_NATIVE").is_some() {
            eprintln!(
                "[na-arm64-linker] status={} libs={} constructors={} relocs={} unresolved_imports={} unsupported_relocations={} ctor_insns={} ctor_timeouts={} jni_onload={}/{} failed={} natives={} jni_insns={} jni_timeouts={} native_loader={}/{} loader_insns={}",
                report.status,
                report.libraries_loaded,
                report.constructors_run,
                report.relocations_applied,
                report.unresolved_imports,
                report.unsupported_relocations,
                report.constructor_instructions,
                report.constructors_timed_out,
                report.jni_onload_succeeded,
                report.jni_onload_called,
                report.jni_onload_failed,
                report.native_methods_registered,
                report.jni_onload_instructions,
                report.jni_onload_timed_out,
                report.native_loader_succeeded,
                report.native_loader_called,
                report.native_loader_instructions,
            );
        }
        self.logs.push(AndroidLogEntry {
            level: if report.status == ElfStatus::Ok {
                AndroidLogLevel::Info
            } else {
                AndroidLogLevel::Error
            },
            tag: "ARM64GuestLinker".into(),
            message: format!(
                "status={} libs={} constructors={} relocs={} imports_sem_stub={} relocs_unsupported={} ctor_insns={} ctor_timeouts={} JNI_OnLoad={}/{} falhas={} natives={} jni_insns={} jni_timeouts={} native_loader={}/{} loader_insns={}",
                report.status,
                report.libraries_loaded,
                report.constructors_run,
                report.relocations_applied,
                report.unresolved_imports,
                report.unsupported_relocations,
                report.constructor_instructions,
                report.constructors_timed_out,
                report.jni_onload_succeeded,
                report.jni_onload_called,
                report.jni_onload_failed,
                report.native_methods_registered,
                report.jni_onload_instructions,
                report.jni_onload_timed_out,
                report.native_loader_succeeded,
                report.native_loader_called,
                report.native_loader_instructions,
            ),
        });
        if report.status == ElfStatus::Ok && report.native_loader_succeeded != 0 {
            self.loaded_libraries
                .extend(self.available_native_libs.keys().cloned());
        }
        Some(report)
    }

    pub fn load_unity_native_libraries(&mut self) -> bool {
        if self.loaded_libraries.iter().any(|name| name == "libunity.so") {
            return true;
        }
        if let Some(report) = self.load_arm64_guest_group("0/libmain.so") {
            // The guest linker maps dependencies and runs ELF constructors, but
            // Unity must not be told that System.load succeeded until JNI_OnLoad
            // can receive a real guest JavaVM/JNIEnv.
            return report.native_loader_succeeded != 0;
        }
        let mut names: Vec<String> = self.available_native_libs.keys().cloned().collect();
        let order = ["libjs.so", "libmain.so", "libmono.so", "libunity.so", "libadcolony.so"];
        names.sort_by_key(|name| order.iter().position(|preferred| *preferred == name).unwrap_or(order.len()));
        let mut unity_loaded = false;
        for so_name in names {
            if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                eprintln!("[na-native] loading {so_name}");
            }
            let Some(bytes) = self.available_native_libs.get(&so_name) else { continue };
            let loaded = load_elf_bytes(bytes);
            if loaded.status != ElfStatus::Ok {
                self.logs.push(AndroidLogEntry {
                    level: AndroidLogLevel::Error,
                    tag: "NativeLoader".into(),
                    message: format!("Falha ao carregar {so_name}: {}", loaded.status),
                });
                return false;
            }
            self.loaded_elf_modules.push(loaded.module_id);
            register_elf_library(loaded.module_id, &so_name);
            self.loaded_libraries.push(so_name.clone());
            unity_loaded |= so_name == "libunity.so";
            if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                eprintln!("[na-native] loaded {so_name} id={} base=0x{:x} size=0x{:x}", loaded.module_id, loaded.mapped_base, loaded.mapped_size);
            }
            if loaded.has_jni_onload {
                if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                    eprintln!("[na-native] calling JNI_OnLoad {so_name} at 0x{:x}", loaded.jni_onload_addr);
                }
                let jni = call_jni_onload(loaded.module_id);
                if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                    eprintln!("[na-native] JNI_OnLoad {so_name} returned 0x{:x}", jni.return_code);
                }
                self.logs.push(AndroidLogEntry {
                    level: if (0x10001..=0x10006).contains(&jni.return_code) {
                        AndroidLogLevel::Info
                    } else {
                        AndroidLogLevel::Error
                    },
                    tag: so_name.clone(),
                    message: format!(
                        "JNI_OnLoad ret=0x{:x}, natives={}",
                        jni.return_code, jni.natives_registered
                    ),
                });
                if !(0x10001..=0x10006).contains(&jni.return_code) {
                    return false;
                }
            }
        }
        unity_loaded
    }

    pub fn try_resolve_native_jni(
        &mut self,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
        mut arrays: Option<&mut BTreeMap<u32, Vec<DalvikValue>>>,
        is_static: bool,
    ) -> Option<(u32, u64, String, DalvikValue)> {
        self.last_arm64_call_timed_out = false;
        if self.arm64_guest_load_report.is_some() {
            let (receiver, dex_args) = if is_static {
                (0x1234u64, args)
            } else {
                let receiver = match args.first()? {
                    DalvikValue::Object { id, .. } => *id as u64,
                    _ => return None,
                };
                (receiver, &args[1..])
            };
            let native_args: Vec<u64> = dex_args.iter().map(|arg| match arg {
                DalvikValue::Int(value) => *value as u64,
                DalvikValue::Long(value) => *value as u64,
                DalvikValue::Float(value) => value.to_bits() as u64,
                DalvikValue::Object { id, .. } => *id as u64,
                DalvikValue::String(_) | DalvikValue::Null | DalvikValue::Void => 0,
            }).collect();
            let internal_class = class_desc.strip_prefix('L').unwrap_or(class_desc)
                .strip_suffix(';').unwrap_or(class_desc.strip_prefix('L').unwrap_or(class_desc));
            if let Some((raw_ret, steps, end_pc)) = call_arm64_jni(internal_class, method_name, receiver, &native_args) {
                self.last_arm64_call_timed_out = steps >= 2_000_000;
                if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                    eprintln!("[na-arm64-jni] Dalvik {class_desc}->{method_name} returned 0x{raw_ret:x} steps={steps} end=0x{end_pc:x} capped={}", self.last_arm64_call_timed_out);
                }
                return Some((u32::MAX, 0, format!("ARM64:{internal_class}->{method_name}"), DalvikValue::Long(raw_ret)));
            }
        }
        if self.loaded_elf_modules.is_empty() && !self.available_native_libs.is_empty() {
            // Pré-carrega libs x86_64 conhecidas se o app chamar JNI nativo sem System.loadLibrary explícito
            let names: Vec<String> = self.available_native_libs.keys().cloned().collect();
            for so_name in names {
                if let Some(bytes) = self.available_native_libs.get(&so_name) {
                    let loaded = load_elf_bytes(bytes);
                    if loaded.status == ElfStatus::Ok {
                        if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                            eprintln!("[na-native] loaded {so_name} id={} base=0x{:x} size=0x{:x}", loaded.module_id, loaded.mapped_base, loaded.mapped_size);
                        }
                        self.loaded_elf_modules.push(loaded.module_id);
                        register_elf_library(loaded.module_id, &so_name);
                        self.loaded_libraries.push(so_name.clone());
                        if loaded.has_jni_onload {
                            let _ = call_jni_onload(loaded.module_id);
                        }
                    }
                }
            }
        }
        let symbol = jni_mangle(class_desc, method_name);
        let registered = find_registered_native(class_desc, method_name);
        for &module_id in &self.loaded_elf_modules {
            if let Some(addr) = find_elf_export(module_id, &symbol).or(registered) {
                let (jni_receiver, dex_args) = if is_static {
                    (0x1234u64, args)
                } else {
                    let receiver = match args.first()? {
                        DalvikValue::Object { id, .. } => *id as u64,
                        _ => return None,
                    };
                    (receiver, &args[1..])
                };
                let mut array_buffers = Vec::new();
                let mut native_args = Vec::with_capacity(dex_args.len());
                for arg in dex_args {
                    match arg {
                        DalvikValue::Int(value) => native_args.push(*value as u64),
                        DalvikValue::Long(value) => native_args.push(*value as u64),
                        DalvikValue::Float(value) => native_args.push(value.to_bits() as u64),
                        DalvikValue::Object { id, class_name }
                            if matches!(class_name.as_str(), "[J" | "[B") =>
                        {
                            let map = arrays.as_deref_mut()?;
                            let elements = map.get(id)?;
                            if class_name == "[J" {
                                array_buffers.push(PendingJniArray::Long {
                                    id: *id,
                                    values: elements
                                        .iter()
                                        .map(|v| match v {
                                            DalvikValue::Long(n) => *n,
                                            DalvikValue::Int(n) => *n as i64,
                                            _ => 0,
                                        })
                                        .collect(),
                                });
                            } else {
                                array_buffers.push(PendingJniArray::Byte {
                                    id: *id,
                                    values: elements
                                        .iter()
                                        .map(|v| v.as_int() as i8)
                                        .collect(),
                                });
                            }
                            native_args.push(*id as u64);
                        }
                        DalvikValue::Object { id, .. } => native_args.push(*id as u64),
                        DalvikValue::String(_) | DalvikValue::Null | DalvikValue::Void => {
                            native_args.push(0)
                        }
                    }
                }

                for array in &mut array_buffers {
                    match array {
                        PendingJniArray::Long { id, values } => register_native_primitive_array(
                            *id as u64,
                            values.as_mut_ptr().cast(),
                            values.len(),
                            std::mem::size_of::<i64>(),
                        ),
                        PendingJniArray::Byte { id, values } => register_native_primitive_array(
                            *id as u64,
                            values.as_mut_ptr().cast(),
                            values.len(),
                            std::mem::size_of::<i8>(),
                        ),
                    }
                }
                if std::env::var_os("NA_TRACE_JNI").is_some() {
                    let arg_details: Vec<String> = dex_args
                        .iter()
                        .map(|arg| match arg {
                            DalvikValue::Object { id, class_name } => {
                                let len = arrays.as_deref().and_then(|map| map.get(id)).map(Vec::len);
                                format!("{class_name}#{id}(len={len:?})")
                            }
                            other => other.as_display(),
                        })
                        .collect();
                    eprintln!("[na-jni] {symbol} module={module_id} args={arg_details:?}");
                }
                if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                    eprintln!("[na-native] calling {class_desc}->{method_name} at 0x{addr:x} args={dex_args:?}");
                }
                let raw_ret = invoke_java_i64_args(addr, jni_receiver, &native_args);
                if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                    eprintln!("[na-native] {class_desc}->{method_name} returned 0x{raw_ret:x}");
                }
                for array in array_buffers {
                    match array {
                        PendingJniArray::Long { id, values } => {
                            unregister_native_primitive_array(id as u64);
                            if let Some(target) = arrays.as_deref_mut().and_then(|m| m.get_mut(&id)) {
                                *target = values.into_iter().map(DalvikValue::Long).collect();
                            }
                        }
                        PendingJniArray::Byte { id, values } => {
                            unregister_native_primitive_array(id as u64);
                            if let Some(target) = arrays.as_deref_mut().and_then(|m| m.get_mut(&id)) {
                                *target = values.into_iter().map(|v| DalvikValue::Int(v as i32)).collect();
                            }
                        }
                    }
                }
                let ret = if class_desc == "Lcom/badlogic/gdx/graphics/g2d/Gdx2DPixmap;"
                    && matches!(method_name, "newPixmap" | "load")
                {
                    if raw_ret == 0 {
                        DalvikValue::Null
                    } else {
                        DalvikValue::Object {
                            id: raw_ret as u32,
                            class_name: "Ljava/nio/ByteBuffer;".into(),
                        }
                    }
                } else {
                    DalvikValue::Long(raw_ret)
                };
                return Some((module_id, addr, symbol, ret));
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
            FrameworkClass::Object if method_name == "hashCode" => {
                let hash = match args.first() {
                    Some(DalvikValue::Object { id, .. }) => *id as i32,
                    Some(other) => other.as_int(),
                    None => 0,
                };
                HostCallOutcome::Handled(DalvikValue::Int(hash))
            }
            FrameworkClass::Object if method_name == "getClass" => {
                let cls_desc = match args.first() {
                    Some(DalvikValue::Object { class_name, .. }) => class_name.clone(),
                    Some(DalvikValue::String(_)) => "Ljava/lang/String;".into(),
                    _ => "Ljava/lang/Object;".into(),
                };
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: 9010,
                    class_name: cls_desc,
                })
            }
            FrameworkClass::Log => self.handle_log(method_name, args),
            FrameworkClass::Activity => self.handle_activity(method_name, args),
            FrameworkClass::TextView => self.handle_text_view(method_name, args),
            FrameworkClass::View => HostCallOutcome::Handled(DalvikValue::Void),
            FrameworkClass::ViewConfiguration => handle_view_configuration(method_name),
            FrameworkClass::StringBuilder => self.handle_string_builder(method_name, args),
            FrameworkClass::System => self.handle_system(method_name, args),
            FrameworkClass::Looper => handle_looper(method_name),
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
            "<init>"
            | "onCreate"
            | "finish"
            | "runOnUiThread"
            | "setRequestedOrientation"
            | "setIntent"
            | "setVolumeControlStream" => HostCallOutcome::Handled(DalvikValue::Void),
            "requestWindowFeature" => HostCallOutcome::Handled(DalvikValue::Int(1)),
            "isInMultiWindowMode" | "getRequestedOrientation" => {
                HostCallOutcome::Handled(DalvikValue::Int(0))
            }
            "getIntent" => HostCallOutcome::Handled(DalvikValue::Object {
                id: 2015,
                class_name: "Landroid/content/Intent;".into(),
            }),
            "getOnBackInvokedDispatcher" => HostCallOutcome::Handled(DalvikValue::Object {
                id: 2021,
                class_name: "Landroid/window/OnBackInvokedDispatcher;".into(),
            }),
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
            "loadLibrary" | "load" => {
                let raw = args.first().map(DalvikValue::as_display).unwrap_or_default();
                let base = raw.rsplit('/').next().unwrap_or(&raw);
                let so_name = if base.ends_with(".so") {
                    base.to_string()
                } else {
                    format!("lib{base}.so")
                };
                if !raw.is_empty() {
                    if self.available_native_libs.get(&so_name).is_some_and(|bytes| {
                        inspect_elf_bytes(bytes).arch == ElfArch::Aarch64
                    }) {
                        let _ = self.load_arm64_guest_group(&raw);
                        return HostCallOutcome::Handled(DalvikValue::Void);
                    }
                    if !self.loaded_libraries.iter().any(|loaded| loaded == &so_name) {
                        if let Some(bytes) = self.available_native_libs.get(&so_name) {
                            let loaded = load_elf_bytes(bytes);
                            if loaded.status == ElfStatus::Ok {
                                self.loaded_elf_modules.push(loaded.module_id);
                                register_elf_library(loaded.module_id, &so_name);
                                self.loaded_libraries.push(so_name.clone());
                                if loaded.has_jni_onload {
                                    let _ = call_jni_onload(loaded.module_id);
                                }
                            } else {
                                self.logs.push(AndroidLogEntry {
                                    level: AndroidLogLevel::Error,
                                    tag: "NativeLoader".into(),
                                    message: format!(
                                        "{} nativa não carregada: {} (execução ARM64 convidada ainda não integrada)",
                                        so_name, loaded.status
                                    ),
                                });
                            }
                        }
                    }
                }
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "getProperty" => {
                let key = args.first().map(DalvikValue::as_display).unwrap_or_default();
                let prop = match key.as_str() {
                    "os.name" => "Linux",
                    "os.arch" => "amd64",
                    "java.vm.name" => "Dalvik",
                    "java.runtime.name" => "Android Runtime",
                    "java.specification.version" | "java.version" => "0.9",
                    _ => "",
                };
                if prop.is_empty() {
                    if let Some(def) = args.get(1) {
                        return HostCallOutcome::Handled(def.clone());
                    }
                }
                HostCallOutcome::Handled(DalvikValue::String(prop.into()))
            }
            "arraycopy" => HostCallOutcome::Handled(DalvikValue::Void),
            "currentTimeMillis" => HostCallOutcome::Handled(DalvikValue::Long(1_700_000_000_000)),
            "nanoTime" => HostCallOutcome::Handled(DalvikValue::Long(1_000_000)),
            _ => HostCallOutcome::Unhandled,
        }
    }
}

fn handle_looper(method_name: &str) -> HostCallOutcome {
    match method_name {
        "getMainLooper" | "myLooper" => HostCallOutcome::Handled(DalvikValue::Object {
            id: 2000,
            class_name: "Landroid/os/Looper;".into(),
        }),
        "getThread" => HostCallOutcome::Handled(DalvikValue::Object {
            id: 9001,
            class_name: "Ljava/lang/Thread;".into(),
        }),
        "isCurrentThread" => HostCallOutcome::Handled(DalvikValue::Int(1)),
        "prepareMainLooper" | "loop" | "quit" | "quitSafely" => {
            HostCallOutcome::Handled(DalvikValue::Void)
        }
        _ => HostCallOutcome::Unhandled,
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
