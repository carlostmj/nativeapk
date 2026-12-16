//! Módulo responsável por abrir arquivos `.apk`, decodificar `AndroidManifest.xml` (AXML)
//! e mapear `classes*.dex`, recursos e bibliotecas nativas (`lib/<abi>/*.so`).

/// Metadados extraídos de um arquivo APK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApkMetadata {
    pub package_name: String,
    pub version_name: Option<String>,
    pub version_code: Option<u32>,
    pub main_activity: Option<String>,
    pub abis: Vec<String>,
    pub dex_count: usize,
}

/// Retorna o status atual do módulo para diagnóstico.
pub fn module_status() -> &'static str {
    "ready (skeleton - Etapa 1: ZIP + AXML parser)"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_not_empty() {
        assert!(!module_status().is_empty());
    }
}
