//! Runtime de execução direta do NativeAPK.
//! Responsável por simular as APIs essenciais do Android (Activity, Log, AssetManager)
//! e futuramente fazer a ponte FFI com o núcleo C++20 (`native/`).

/// Retorna o status atual do módulo para diagnóstico.
pub fn module_status() -> &'static str {
    "ready (skeleton - Etapa 2/3: Android API stubs + FFI C++20)"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_not_empty() {
        assert!(!module_status().is_empty());
    }
}
