//! Módulo para leitura de arquivos `classes.dex` (cabeçalho, string_ids, type_ids,
//! method_ids, class_defs) e futura execução interpretada ou compilada (Cranelift).

/// Cabeçalho resumido de um arquivo DEX válido (`dex\n035\0` / `039`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexHeaderSummary {
    pub version: [u8; 3],
    pub file_size: u32,
    pub string_ids_size: u32,
    pub type_ids_size: u32,
    pub method_ids_size: u32,
    pub class_defs_size: u32,
}

/// Verifica se os primeiros bytes correspondem à assinatura mágica `dex\n`.
pub fn is_valid_dex_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 8 && &bytes[0..4] == b"dex\n" && bytes[7] == 0
}

/// Retorna o status atual do módulo para diagnóstico.
pub fn module_status() -> &'static str {
    "ready (skeleton - Etapa 2: DEX parser & VM)"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_dex_magic() {
        assert!(is_valid_dex_magic(b"dex\n035\0extra"));
        assert!(!is_valid_dex_magic(b"PK\x03\x04"));
    }
}
