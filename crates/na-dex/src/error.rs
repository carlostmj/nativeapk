use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DexError {
    TooShort,
    InvalidMagic,
    OutOfBounds(&'static str),
    InvalidUleb128,
    UnsupportedOpcode(u8),
    ClassNotFound(String),
    MethodNotFound(String),
    ExecutionError(String),
    ThrownObject { class_name: String, display: String },
}

impl fmt::Display for DexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(f, "arquivo DEX menor que o cabeçalho mínimo (112 bytes)"),
            Self::InvalidMagic => write!(f, "assinatura mágica DEX inválida (esperado dex\\n...\\0)"),
            Self::OutOfBounds(ctx) => write!(f, "leitura fora dos limites do DEX em: {ctx}"),
            Self::InvalidUleb128 => write!(f, "codificação ULEB128/SLEB128 inválida"),
            Self::UnsupportedOpcode(op) => write!(f, "opcode Dalvik não suportado: 0x{op:02x}"),
            Self::ClassNotFound(c) => write!(f, "classe DEX não encontrada: {c}"),
            Self::MethodNotFound(m) => write!(f, "método DEX não encontrado: {m}"),
            Self::ExecutionError(msg) => write!(f, "erro na VM Dalvik: {msg}"),
            Self::ThrownObject { class_name, display } => {
                write!(f, "exceção Dalvik não capturada ({class_name}): {display}")
            }
        }
    }
}

impl std::error::Error for DexError {}
