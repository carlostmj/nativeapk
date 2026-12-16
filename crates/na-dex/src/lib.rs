//! Módulo para leitura de arquivos `classes.dex` e futura VM/AOT Dalvik.

pub mod error;
pub mod header;
pub mod version;

pub use error::DexError;
pub use header::{is_valid_dex_magic, parse_dex_header, DexHeaderSummary, DEX_HEADER_SIZE};
pub use version::DexVersion;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DexStage {
    HeaderParserReady,
    InterpreterReady,
    AotCompilerReady,
}

/// Retorna o status atual do módulo para diagnóstico.
pub fn module_status() -> &'static str {
    match DexStage::HeaderParserReady {
        DexStage::HeaderParserReady => "active (header parser pronto; VM Dalvik na Etapa 2)",
        DexStage::InterpreterReady => "active (interpretador Dalvik pronto)",
        DexStage::AotCompilerReady => "active (AOT Cranelift pronto)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_parses_dex_header() {
        assert!(!is_valid_dex_magic(b"PK\x03\x04"));
        let mut buf = vec![0u8; DEX_HEADER_SIZE];
        buf[0..8].copy_from_slice(b"dex\n039\0");
        buf[32..36].copy_from_slice(&1024u32.to_le_bytes());
        buf[56..60].copy_from_slice(&42u32.to_le_bytes());
        buf[96..100].copy_from_slice(&7u32.to_le_bytes());

        let hdr = parse_dex_header(&buf).unwrap();
        assert_eq!(hdr.version, DexVersion::V039);
        assert_eq!(hdr.file_size, 1024);
        assert_eq!(hdr.string_ids_size, 42);
        assert_eq!(hdr.class_defs_size, 7);
    }
}
