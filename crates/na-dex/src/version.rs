use std::fmt;

/// Versões conhecidas do formato Dalvik Executable (`.dex`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DexVersion {
    V035,
    V037,
    V038,
    V039,
    V040,
    V041,
    Unknown([u8; 3]),
}

impl DexVersion {
    pub fn from_bytes(bytes: [u8; 3]) -> Self {
        match &bytes {
            b"035" => Self::V035,
            b"037" => Self::V037,
            b"038" => Self::V038,
            b"039" => Self::V039,
            b"040" => Self::V040,
            b"041" => Self::V041,
            _ => Self::Unknown(bytes),
        }
    }
}

impl fmt::Display for DexVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::V035 => f.write_str("035"),
            Self::V037 => f.write_str("037"),
            Self::V038 => f.write_str("038"),
            Self::V039 => f.write_str("039"),
            Self::V040 => f.write_str("040"),
            Self::V041 => f.write_str("041"),
            Self::Unknown(b) => write!(f, "{}", String::from_utf8_lossy(b)),
        }
    }
}
