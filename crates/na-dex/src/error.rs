use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DexError {
    TooShort,
    InvalidMagic,
}

impl fmt::Display for DexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(f, "arquivo DEX menor que o cabeçalho mínimo (112 bytes)"),
            Self::InvalidMagic => write!(f, "assinatura mágica DEX inválida (esperado dex\\n...\\0)"),
        }
    }
}

impl std::error::Error for DexError {}
