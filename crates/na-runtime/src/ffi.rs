//! Ponte FFI tipada entre `na-runtime` (Rust) e `na_native` (C++20).

use std::ffi::{c_void, CStr, CString};
use std::fmt;
use std::collections::BTreeMap;
use std::os::raw::c_char;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum HostOs {
    Unknown = 0,
    Windows = 1,
    Linux = 2,
}

impl HostOs {
    fn from_raw(raw: u32) -> Self {
        match raw {
            1 => Self::Windows,
            2 => Self::Linux,
            _ => Self::Unknown,
        }
    }
}

impl fmt::Display for HostOs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("unknown"),
            Self::Windows => f.write_str("windows"),
            Self::Linux => f.write_str("linux"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum HostArch {
    Unknown = 0,
    X86_64 = 1,
    Aarch64 = 2,
}

impl HostArch {
    fn from_raw(raw: u32) -> Self {
        match raw {
            1 => Self::X86_64,
            2 => Self::Aarch64,
            _ => Self::Unknown,
        }
    }
}

impl fmt::Display for HostArch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("unknown"),
            Self::X86_64 => f.write_str("x86_64"),
            Self::Aarch64 => f.write_str("aarch64"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum SubsystemState {
    Unimplemented = 0,
    Experimental = 1,
    Ready = 2,
}

impl SubsystemState {
    fn from_raw(raw: u32) -> Self {
        match raw {
            1 => Self::Experimental,
            2 => Self::Ready,
            _ => Self::Unimplemented,
        }
    }
}

impl fmt::Display for SubsystemState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unimplemented => f.write_str("unimplemented"),
            Self::Experimental => f.write_str("experimental"),
            Self::Ready => f.write_str("ready"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ElfStatus {
    Ok = 0,
    InvalidMagic = 1,
    UnsupportedClass = 2,
    UnsupportedArch = 3,
    InvalidBounds = 4,
    MemoryError = 5,
    RelocError = 6,
}

impl ElfStatus {
    fn from_raw(raw: u32) -> Self {
        match raw {
            0 => Self::Ok,
            1 => Self::InvalidMagic,
            2 => Self::UnsupportedClass,
            3 => Self::UnsupportedArch,
            4 => Self::InvalidBounds,
            5 => Self::MemoryError,
            _ => Self::RelocError,
        }
    }
}

impl fmt::Display for ElfStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ok => f.write_str("ok"),
            Self::InvalidMagic => f.write_str("invalid_magic"),
            Self::UnsupportedClass => f.write_str("unsupported_class"),
            Self::UnsupportedArch => f.write_str("unsupported_arch"),
            Self::InvalidBounds => f.write_str("invalid_bounds"),
            Self::MemoryError => f.write_str("memory_error"),
            Self::RelocError => f.write_str("reloc_error"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ElfArch {
    Unknown = 0,
    X86_64 = 1,
    Aarch64 = 2,
    X86 = 3,
    Arm = 4,
}

impl ElfArch {
    fn from_raw(raw: u32) -> Self {
        match raw {
            1 => Self::X86_64,
            2 => Self::Aarch64,
            3 => Self::X86,
            4 => Self::Arm,
            _ => Self::Unknown,
        }
    }
}

impl fmt::Display for ElfArch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("unknown"),
            Self::X86_64 => f.write_str("x86_64"),
            Self::Aarch64 => f.write_str("aarch64"),
            Self::X86 => f.write_str("x86"),
            Self::Arm => f.write_str("arm"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum GraphicsBackend {
    None = 0,
    Win32Wgl = 1,
    LinuxGlxEgl = 2,
}

impl GraphicsBackend {
    fn from_raw(raw: u32) -> Self {
        match raw {
            1 => Self::Win32Wgl,
            2 => Self::LinuxGlxEgl,
            _ => Self::None,
        }
    }
}

impl fmt::Display for GraphicsBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("none"),
            Self::Win32Wgl => f.write_str("win32_wgl"),
            Self::LinuxGlxEgl => f.write_str("linux_glx_egl"),
        }
    }
}

#[repr(C)]
struct NaNativeInfoRaw {
    abi_version: u32,
    host_os: u32,
    host_arch: u32,
    elf_loader_state: u32,
    graphics_bridge_state: u32,
    arm64_translator_state: u32,
}

#[repr(C)]
struct NaElfInspectReportRaw {
    status: u32,
    arch: u32,
    elf_type: u16,
    load_segment_count: u32,
    virtual_span: u64,
    dynamic_symbol_count: u32,
    needed_lib_count: u32,
    jni_export_count: u32,
    has_jni_onload: u8,
}

#[repr(C)]
struct NaElfLoadReportRaw {
    status: u32,
    module_id: u32,
    mapped_base: u64,
    mapped_size: u64,
    relocations_applied: u32,
    bionic_symbols_resolved: u32,
    stubbed_symbols: u32,
    fs_canary_patches: u32,
    has_jni_onload: u8,
    jni_onload_addr: u64,
}

#[repr(C)]
struct NaJniCallReportRaw {
    return_code: i32,
    classes_found: u32,
    fields_resolved: u32,
    methods_resolved: u32,
    natives_registered: u32,
    direct_buffers_created: u32,
}

#[repr(C)]
struct NaGpuProbeReportRaw {
    backend: u32,
    context_created: u8,
    vendor: *const c_char,
    renderer: *const c_char,
    version: *const c_char,
}

#[repr(C)]
struct NaArm64AnalysisReportRaw {
    status: u32,
    total_insns: u32,
    known_insns: u32,
    branch_insns: u32,
    call_bl_insns: u32,
    ret_insns: u32,
    adrp_insns: u32,
    load_store_insns: u32,
    svc_insns: u32,
}

#[repr(C)]
struct NaArm64ExecReportRaw {
    status: u32,
    found_symbol: u8,
    return_value: u64,
    steps_executed: u32,
    extern_calls: u32,
    end_pc: u64,
}

#[repr(C)]
struct NaArm64LibraryInputRaw {
    name: *const c_char,
    data: *const u8,
    len: usize,
}

#[repr(C)]
struct NaArm64GroupLoadReportRaw {
    status: u32,
    libraries_loaded: u32,
    constructors_run: u32,
    relocations_applied: u32,
    unresolved_imports: u32,
    unsupported_relocations: u32,
    constructor_instructions: u64,
    constructors_timed_out: u32,
    jni_onload_called: u32,
    jni_onload_succeeded: u32,
    jni_onload_failed: u32,
    native_methods_registered: u32,
    jni_onload_instructions: u64,
    jni_onload_timed_out: u32,
    native_loader_called: u32,
    native_loader_succeeded: u32,
    native_loader_instructions: u64,
}

extern "C" {
    fn na_native_get_info() -> NaNativeInfoRaw;
    fn na_native_inspect_elf(data: *const u8, len: usize) -> NaElfInspectReportRaw;
    fn na_native_load_elf(data: *const u8, len: usize) -> NaElfLoadReportRaw;
    fn na_native_register_library(module_id: u32, library_name: *const c_char);
    fn na_native_set_android_app_info(version_code: i32, target_sdk: i32);
    fn na_native_find_export(module_id: u32, symbol_name: *const c_char) -> u64;
    fn na_native_find_registered_native(class_name: *const c_char, method_name: *const c_char) -> u64;
    fn na_native_call_jni_onload(module_id: u32) -> NaJniCallReportRaw;
    fn na_native_smoke_test_libgdx(module_id: u32, size_bytes: i32) -> u64;
    fn na_native_probe_gpu() -> NaGpuProbeReportRaw;
    fn na_native_gl_attach_window(native_hwnd: *mut c_void) -> u8;
    fn na_native_gl_render_frame(width: i32, height: i32, phase_rad: f32);
    fn na_native_gl_detach_window();
    fn na_native_register_asset(path: *const c_char, data: *const u8, len: usize);
    fn na_native_clear_assets();
    fn na_native_asset_count() -> u32;
    fn na_native_invoke_java_i64(fn_addr: u64, arg0: i64, arg1: i64) -> i64;
    fn na_native_invoke_java_i64_args(
        fn_addr: u64,
        receiver: u64,
        args: *const u64,
        count: usize,
    ) -> i64;
    fn na_native_register_primitive_array(
        handle: u64,
        data: *mut c_void,
        count: usize,
        element_size: usize,
    );
    fn na_native_unregister_primitive_array(handle: u64);
    fn na_native_inspect_arm64_elf(data: *const u8, len: usize) -> NaArm64AnalysisReportRaw;
    fn na_native_exec_arm64_export(
        data: *const u8,
        len: usize,
        symbol_name: *const c_char,
        arg0: u64,
        arg1: u64,
    ) -> NaArm64ExecReportRaw;
    fn na_native_load_arm64_group(
        libraries: *const NaArm64LibraryInputRaw,
        library_count: usize,
        initial_library_path: *const c_char,
    ) -> NaArm64GroupLoadReportRaw;
    fn na_native_call_arm64_jni(
        class_name: *const c_char, method_name: *const c_char, receiver: u64,
        args: *const u64, arg_count: usize, steps_out: *mut u64, end_pc_out: *mut u64,
    ) -> i64;
    fn na_native_run_native_activity(
        module_id: u32,
        run_full_lifecycle: u8,
    ) -> NaNativeActivityReportRaw;
    fn na_native_gl_begin_frame(width: i32, height: i32);
    fn na_native_gl_end_frame();
    fn na_native_gl_release_context();
    fn na_native_gl_make_context_current() -> u8;
    fn na_native_gl_clear_color(r: f32, g: f32, b: f32, a: f32);
    fn na_native_gl_clear(mask: u32);
    fn na_native_gl_viewport(x: i32, y: i32, w: i32, h: i32);
    fn na_native_gl_enable(cap: u32);
    fn na_native_gl_disable(cap: u32);
    fn na_native_gl_blend_func(sfactor: u32, dfactor: u32);
    fn na_native_probe_audio() -> NaAudioProbeReportRaw;
    fn na_native_push_motion_event(action: i32, x: f32, y: f32, pointer_id: i32);
    fn na_native_push_key_event(action: i32, key_code: i32);
    fn na_native_input_queue_count() -> u32;
    fn na_native_clear_input_events();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum AudioBackend {
    None = 0,
    Win32WaveOut = 1,
    LinuxPulse = 2,
}

impl AudioBackend {
    fn from_raw(raw: u32) -> Self {
        match raw {
            1 => Self::Win32WaveOut,
            2 => Self::LinuxPulse,
            _ => Self::None,
        }
    }
}

impl fmt::Display for AudioBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("none"),
            Self::Win32WaveOut => f.write_str("win32-waveout"),
            Self::LinuxPulse => f.write_str("linux-pulse"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum MotionAction {
    Down = 0,
    Up = 1,
    Move = 2,
    Cancel = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum KeyAction {
    Down = 0,
    Up = 1,
}

#[repr(C)]
struct NaAudioProbeReportRaw {
    backend: u32,
    ready: u8,
    device_count: u32,
    active_streams: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioProbeReport {
    pub backend: AudioBackend,
    pub ready: bool,
    pub device_count: u32,
    pub active_streams: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum NativeActivityStatus {
    Ok = 0,
    NoEntryPoint = 1,
    InvalidModule = 2,
}

impl NativeActivityStatus {
    fn from_raw(raw: u32) -> Self {
        match raw {
            0 => Self::Ok,
            1 => Self::NoEntryPoint,
            _ => Self::InvalidModule,
        }
    }
}

impl fmt::Display for NativeActivityStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ok => f.write_str("ok"),
            Self::NoEntryPoint => f.write_str("no_entry_point"),
            Self::InvalidModule => f.write_str("invalid_module"),
        }
    }
}

#[repr(C)]
struct NaNativeActivityReportRaw {
    status: u32,
    has_on_create: u8,
    callbacks_registered: u8,
    invoked_start: u8,
    invoked_resume: u8,
    invoked_window_created: u8,
    invoked_window_destroyed: u8,
    invoked_destroy: u8,
    instance_ptr: u64,
}

/// Metadados estruturados retornados pelo núcleo C++20 via C ABI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCoreInfo {
    pub abi_version: u32,
    pub host_os: HostOs,
    pub host_arch: HostArch,
    pub elf_loader_state: SubsystemState,
    pub graphics_bridge_state: SubsystemState,
    pub arm64_translator_state: SubsystemState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElfInspectReport {
    pub status: ElfStatus,
    pub arch: ElfArch,
    pub elf_type: u16,
    pub load_segment_count: u32,
    pub virtual_span: u64,
    pub dynamic_symbol_count: u32,
    pub needed_lib_count: u32,
    pub jni_export_count: u32,
    pub has_jni_onload: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElfLoadReport {
    pub status: ElfStatus,
    pub module_id: u32,
    pub mapped_base: u64,
    pub mapped_size: u64,
    pub relocations_applied: u32,
    pub bionic_symbols_resolved: u32,
    pub stubbed_symbols: u32,
    pub fs_canary_patches: u32,
    pub has_jni_onload: bool,
    pub jni_onload_addr: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JniCallReport {
    pub return_code: i32,
    pub classes_found: u32,
    pub fields_resolved: u32,
    pub methods_resolved: u32,
    pub natives_registered: u32,
    pub direct_buffers_created: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuProbeReport {
    pub backend: GraphicsBackend,
    pub context_created: bool,
    pub vendor: String,
    pub renderer: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arm64AnalysisReport {
    pub status: ElfStatus,
    pub total_insns: u32,
    pub known_insns: u32,
    pub branch_insns: u32,
    pub call_bl_insns: u32,
    pub ret_insns: u32,
    pub adrp_insns: u32,
    pub load_store_insns: u32,
    pub svc_insns: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arm64ExecReport {
    pub status: ElfStatus,
    pub found_symbol: bool,
    pub return_value: u64,
    pub steps_executed: u32,
    pub extern_calls: u32,
    pub end_pc: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arm64GroupLoadReport {
    pub status: ElfStatus,
    pub libraries_loaded: u32,
    pub constructors_run: u32,
    pub relocations_applied: u32,
    pub unresolved_imports: u32,
    pub unsupported_relocations: u32,
    pub constructor_instructions: u64,
    pub constructors_timed_out: u32,
    pub jni_onload_called: u32,
    pub jni_onload_succeeded: u32,
    pub jni_onload_failed: u32,
    pub native_methods_registered: u32,
    pub jni_onload_instructions: u64,
    pub jni_onload_timed_out: u32,
    pub native_loader_called: u32,
    pub native_loader_succeeded: u32,
    pub native_loader_instructions: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeActivityReport {
    pub status: NativeActivityStatus,
    pub has_on_create: bool,
    pub callbacks_registered: bool,
    pub invoked_start: bool,
    pub invoked_resume: bool,
    pub invoked_window_created: bool,
    pub invoked_window_destroyed: bool,
    pub invoked_destroy: bool,
    pub instance_ptr: u64,
}

/// Consulta o núcleo C++20 (`native/`) via FFI.
pub fn query_native_core() -> NativeCoreInfo {
    unsafe {
        let raw = na_native_get_info();
        NativeCoreInfo {
            abi_version: raw.abi_version,
            host_os: HostOs::from_raw(raw.host_os),
            host_arch: HostArch::from_raw(raw.host_arch),
            elf_loader_state: SubsystemState::from_raw(raw.elf_loader_state),
            graphics_bridge_state: SubsystemState::from_raw(raw.graphics_bridge_state),
            arm64_translator_state: SubsystemState::from_raw(raw.arm64_translator_state),
        }
    }
}

pub fn inspect_elf_bytes(bytes: &[u8]) -> ElfInspectReport {
    let raw = unsafe { na_native_inspect_elf(bytes.as_ptr(), bytes.len()) };
    ElfInspectReport {
        status: ElfStatus::from_raw(raw.status),
        arch: ElfArch::from_raw(raw.arch),
        elf_type: raw.elf_type,
        load_segment_count: raw.load_segment_count,
        virtual_span: raw.virtual_span,
        dynamic_symbol_count: raw.dynamic_symbol_count,
        needed_lib_count: raw.needed_lib_count,
        jni_export_count: raw.jni_export_count,
        has_jni_onload: raw.has_jni_onload != 0,
    }
}

pub fn load_elf_bytes(bytes: &[u8]) -> ElfLoadReport {
    let raw = unsafe { na_native_load_elf(bytes.as_ptr(), bytes.len()) };
    ElfLoadReport {
        status: ElfStatus::from_raw(raw.status),
        module_id: raw.module_id,
        mapped_base: raw.mapped_base,
        mapped_size: raw.mapped_size,
        relocations_applied: raw.relocations_applied,
        bionic_symbols_resolved: raw.bionic_symbols_resolved,
        stubbed_symbols: raw.stubbed_symbols,
        fs_canary_patches: raw.fs_canary_patches,
        has_jni_onload: raw.has_jni_onload != 0,
        jni_onload_addr: raw.jni_onload_addr,
    }
}

pub fn register_elf_library(module_id: u32, library_name: &str) {
    if let Ok(name) = CString::new(library_name) {
        unsafe { na_native_register_library(module_id, name.as_ptr()) };
    }
}

/// Compatibility alias retained for existing x86_64 callers.
pub fn load_elf_x86_64_bytes(bytes: &[u8]) -> ElfLoadReport {
    load_elf_bytes(bytes)
}

pub fn find_elf_export(module_id: u32, symbol_name: &str) -> Option<u64> {
    let c_name = CString::new(symbol_name).ok()?;
    let addr = unsafe { na_native_find_export(module_id, c_name.as_ptr()) };
    if addr == 0 {
        None
    } else {
        Some(addr)
    }
}

pub fn find_registered_native(class_name: &str, method_name: &str) -> Option<u64> {
    let class_name = class_name
        .strip_prefix('L')
        .and_then(|name| name.strip_suffix(';'))
        .unwrap_or(class_name);
    let class_name = CString::new(class_name).ok()?;
    let method_name = CString::new(method_name).ok()?;
    let addr = unsafe { na_native_find_registered_native(class_name.as_ptr(), method_name.as_ptr()) };
    (addr != 0).then_some(addr)
}

pub fn call_jni_onload(module_id: u32) -> JniCallReport {
    let raw = unsafe { na_native_call_jni_onload(module_id) };
    JniCallReport {
        return_code: raw.return_code,
        classes_found: raw.classes_found,
        fields_resolved: raw.fields_resolved,
        methods_resolved: raw.methods_resolved,
        natives_registered: raw.natives_registered,
        direct_buffers_created: raw.direct_buffers_created,
    }
}

pub fn smoke_test_libgdx_buffer(module_id: u32, size_bytes: i32) -> u64 {
    unsafe { na_native_smoke_test_libgdx(module_id, size_bytes) }
}

pub fn probe_gpu_opengl() -> GpuProbeReport {
    unsafe {
        let raw = na_native_probe_gpu();
        GpuProbeReport {
            backend: GraphicsBackend::from_raw(raw.backend),
            context_created: raw.context_created != 0,
            vendor: cstr_to_string(raw.vendor),
            renderer: cstr_to_string(raw.renderer),
            version: cstr_to_string(raw.version),
        }
    }
}

pub fn inspect_arm64_elf_bytes(bytes: &[u8]) -> Arm64AnalysisReport {
    let raw = unsafe { na_native_inspect_arm64_elf(bytes.as_ptr(), bytes.len()) };
    Arm64AnalysisReport {
        status: ElfStatus::from_raw(raw.status),
        total_insns: raw.total_insns,
        known_insns: raw.known_insns,
        branch_insns: raw.branch_insns,
        call_bl_insns: raw.call_bl_insns,
        ret_insns: raw.ret_insns,
        adrp_insns: raw.adrp_insns,
        load_store_insns: raw.load_store_insns,
        svc_insns: raw.svc_insns,
    }
}

pub fn exec_arm64_export(
    bytes: &[u8],
    symbol_name: &str,
    arg0: u64,
    arg1: u64,
) -> Arm64ExecReport {
    let Ok(c_sym) = CString::new(symbol_name) else {
        return Arm64ExecReport {
            status: ElfStatus::InvalidBounds,
            found_symbol: false,
            return_value: 0,
            steps_executed: 0,
            extern_calls: 0,
            end_pc: 0,
        };
    };
    let raw = unsafe {
        na_native_exec_arm64_export(bytes.as_ptr(), bytes.len(), c_sym.as_ptr(), arg0, arg1)
    };
    Arm64ExecReport {
        status: ElfStatus::from_raw(raw.status),
        found_symbol: raw.found_symbol != 0,
        return_value: raw.return_value,
        steps_executed: raw.steps_executed,
        extern_calls: raw.extern_calls,
        end_pc: raw.end_pc,
    }
}

pub fn load_arm64_group(
    libraries: &BTreeMap<String, Vec<u8>>,
    initial_library_path: &str,
) -> Arm64GroupLoadReport {
    let Ok(initial_path) = CString::new(initial_library_path) else {
        return Arm64GroupLoadReport {
            status: ElfStatus::InvalidBounds,
            libraries_loaded: 0, constructors_run: 0, relocations_applied: 0,
            unresolved_imports: 0, unsupported_relocations: 0,
            constructor_instructions: 0, constructors_timed_out: 0,
            jni_onload_called: 0, jni_onload_succeeded: 0, jni_onload_failed: 0,
            native_methods_registered: 0, jni_onload_instructions: 0,
            jni_onload_timed_out: 0, native_loader_called: 0,
            native_loader_succeeded: 0, native_loader_instructions: 0,
        };
    };
    let names: Vec<CString> = libraries
        .keys()
        .filter_map(|name| CString::new(name.as_str()).ok())
        .collect();
    if names.len() != libraries.len() {
        return Arm64GroupLoadReport {
            status: ElfStatus::InvalidBounds,
            libraries_loaded: 0,
            constructors_run: 0,
            relocations_applied: 0,
            unresolved_imports: 0,
            unsupported_relocations: 0,
            constructor_instructions: 0,
            constructors_timed_out: 0,
            jni_onload_called: 0,
            jni_onload_succeeded: 0,
            jni_onload_failed: 0,
            native_methods_registered: 0,
            jni_onload_instructions: 0,
            jni_onload_timed_out: 0,
            native_loader_called: 0,
            native_loader_succeeded: 0,
            native_loader_instructions: 0,
        };
    }
    let inputs: Vec<NaArm64LibraryInputRaw> = libraries
        .iter()
        .zip(names.iter())
        .map(|((_, bytes), name)| NaArm64LibraryInputRaw {
            name: name.as_ptr(),
            data: bytes.as_ptr(),
            len: bytes.len(),
        })
        .collect();
    let raw = unsafe {
        na_native_load_arm64_group(inputs.as_ptr(), inputs.len(), initial_path.as_ptr())
    };
    Arm64GroupLoadReport {
        status: ElfStatus::from_raw(raw.status),
        libraries_loaded: raw.libraries_loaded,
        constructors_run: raw.constructors_run,
        relocations_applied: raw.relocations_applied,
        unresolved_imports: raw.unresolved_imports,
        unsupported_relocations: raw.unsupported_relocations,
        constructor_instructions: raw.constructor_instructions,
        constructors_timed_out: raw.constructors_timed_out,
        jni_onload_called: raw.jni_onload_called,
        jni_onload_succeeded: raw.jni_onload_succeeded,
        jni_onload_failed: raw.jni_onload_failed,
        native_methods_registered: raw.native_methods_registered,
        jni_onload_instructions: raw.jni_onload_instructions,
        jni_onload_timed_out: raw.jni_onload_timed_out,
        native_loader_called: raw.native_loader_called,
        native_loader_succeeded: raw.native_loader_succeeded,
        native_loader_instructions: raw.native_loader_instructions,
    }
}

pub fn call_arm64_jni(class_name: &str, method_name: &str, receiver: u64, args: &[u64]) -> Option<(i64, u64, u64)> {
    let class_name = CString::new(class_name).ok()?;
    let method_name = CString::new(method_name).ok()?;
    let mut steps = 0;
    let mut end_pc = 0;
    let value = unsafe {
        na_native_call_arm64_jni(class_name.as_ptr(), method_name.as_ptr(), receiver,
            args.as_ptr(), args.len(), &mut steps, &mut end_pc)
    };
    (steps > 0).then_some((value, steps, end_pc))
}

pub fn gl_attach_window(hwnd: *mut c_void) -> bool {
    unsafe { na_native_gl_attach_window(hwnd) != 0 }
}

pub fn gl_render_frame(width: i32, height: i32, phase_rad: f32) {
    unsafe { na_native_gl_render_frame(width, height, phase_rad) }
}

pub fn gl_detach_window() {
    unsafe { na_native_gl_detach_window() }
}

pub fn gl_begin_frame(width: i32, height: i32) {
    unsafe { na_native_gl_begin_frame(width, height) }
}

pub fn gl_end_frame() {
    unsafe { na_native_gl_end_frame() }
}

pub fn gl_release_context() {
    unsafe { na_native_gl_release_context() }
}

pub fn gl_make_context_current() -> bool {
    unsafe { na_native_gl_make_context_current() != 0 }
}

pub fn gl_clear_color(r: f32, g: f32, b: f32, a: f32) {
    unsafe { na_native_gl_clear_color(r, g, b, a) }
}

pub fn gl_clear(mask: u32) {
    unsafe { na_native_gl_clear(mask) }
}

pub fn gl_viewport(x: i32, y: i32, w: i32, h: i32) {
    unsafe { na_native_gl_viewport(x, y, w, h) }
}

pub fn gl_enable(cap: u32) {
    unsafe { na_native_gl_enable(cap) }
}

pub fn gl_disable(cap: u32) {
    unsafe { na_native_gl_disable(cap) }
}

pub fn gl_blend_func(sfactor: u32, dfactor: u32) {
    unsafe { na_native_gl_blend_func(sfactor, dfactor) }
}

pub fn probe_audio_backend() -> AudioProbeReport {
    let raw = unsafe { na_native_probe_audio() };
    AudioProbeReport {
        backend: AudioBackend::from_raw(raw.backend),
        ready: raw.ready != 0,
        device_count: raw.device_count,
        active_streams: raw.active_streams,
    }
}

pub fn push_motion_event(action: MotionAction, x: f32, y: f32, pointer_id: i32) {
    unsafe { na_native_push_motion_event(action as i32, x, y, pointer_id) }
}

pub fn push_key_event(action: KeyAction, key_code: i32) {
    unsafe { na_native_push_key_event(action as i32, key_code) }
}

pub fn input_queue_count() -> u32 {
    unsafe { na_native_input_queue_count() }
}

pub fn clear_input_events() {
    unsafe { na_native_clear_input_events() }
}

pub fn register_native_asset(path: &str, bytes: &[u8]) {
    if let Ok(c_path) = CString::new(path) {
        unsafe { na_native_register_asset(c_path.as_ptr(), bytes.as_ptr(), bytes.len()) }
    }
}

pub fn set_android_app_info(version_code: i32, target_sdk: i32) {
    unsafe { na_native_set_android_app_info(version_code, target_sdk) }
}

pub fn clear_native_assets() {
    unsafe { na_native_clear_assets() }
}

pub fn native_asset_count() -> u32 {
    unsafe { na_native_asset_count() }
}

pub fn invoke_java_i64(fn_addr: u64, arg0: i64, arg1: i64) -> i64 {
    unsafe { na_native_invoke_java_i64(fn_addr, arg0, arg1) }
}

pub fn invoke_java_i64_args(fn_addr: u64, receiver: u64, args: &[u64]) -> i64 {
    unsafe { na_native_invoke_java_i64_args(fn_addr, receiver, args.as_ptr(), args.len()) }
}

pub fn register_native_primitive_array(
    handle: u64,
    data: *mut c_void,
    count: usize,
    element_size: usize,
) {
    unsafe { na_native_register_primitive_array(handle, data, count, element_size) }
}

pub fn unregister_native_primitive_array(handle: u64) {
    unsafe { na_native_unregister_primitive_array(handle) }
}

pub fn run_native_activity(module_id: u32, run_full_lifecycle: bool) -> NativeActivityReport {
    let raw = unsafe {
        na_native_run_native_activity(module_id, if run_full_lifecycle { 1 } else { 0 })
    };
    NativeActivityReport {
        status: NativeActivityStatus::from_raw(raw.status),
        has_on_create: raw.has_on_create != 0,
        callbacks_registered: raw.callbacks_registered != 0,
        invoked_start: raw.invoked_start != 0,
        invoked_resume: raw.invoked_resume != 0,
        invoked_window_created: raw.invoked_window_created != 0,
        invoked_window_destroyed: raw.invoked_window_destroyed != 0,
        invoked_destroy: raw.invoked_destroy != 0,
        instance_ptr: raw.instance_ptr,
    }
}

unsafe fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        "unavailable".into()
    } else {
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}
