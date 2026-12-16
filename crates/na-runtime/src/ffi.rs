//! Ponte FFI tipada entre `na-runtime` (Rust) e `na_native` (C++20).

use std::fmt;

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

#[repr(C)]
struct NaNativeInfoRaw {
    abi_version: u32,
    host_os: u32,
    host_arch: u32,
    elf_loader_state: u32,
    graphics_bridge_state: u32,
    arm64_translator_state: u32,
}

extern "C" {
    fn na_native_get_info() -> NaNativeInfoRaw;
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
