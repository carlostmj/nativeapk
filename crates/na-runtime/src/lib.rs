//! Runtime de execução direta do NativeAPK.
//! Modularizado entre ponte FFI C++20 (`ffi`) e futuras APIs Android (Etapas 2/3).

pub mod ffi;

pub use ffi::{query_native_core, HostArch, HostOs, NativeCoreInfo, SubsystemState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeStage {
    FfiConnected,
    DalvikActive,
    NativeElfActive,
}

/// Retorna o status atual do módulo para diagnóstico.
pub fn module_status() -> &'static str {
    match current_stage() {
        RuntimeStage::FfiConnected => "active (FFI C++20 ligada; stubs Android na Etapa 2/3)",
        RuntimeStage::DalvikActive => "active (Dalvik VM operacional)",
        RuntimeStage::NativeElfActive => "active (ELF + Bionic + GLES operacionais)",
    }
}

pub const fn current_stage() -> RuntimeStage {
    RuntimeStage::FfiConnected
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
        assert_eq!(info.elf_loader_state, SubsystemState::Unimplemented);
    }
}
