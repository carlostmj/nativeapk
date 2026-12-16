use std::fmt;

/// Arquiteturas nativas (ABIs) suportadas dentro da pasta `lib/` de um APK.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AndroidAbi {
    Arm64V8a,
    ArmeabiV7a,
    X86_64,
    X86,
    Other(String),
}

impl AndroidAbi {
    pub fn from_folder(name: &str) -> Self {
        match name {
            "arm64-v8a" => Self::Arm64V8a,
            "armeabi-v7a" => Self::ArmeabiV7a,
            "x86_64" => Self::X86_64,
            "x86" => Self::X86,
            other => Self::Other(other.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Arm64V8a => "arm64-v8a",
            Self::ArmeabiV7a => "armeabi-v7a",
            Self::X86_64 => "x86_64",
            Self::X86 => "x86",
            Self::Other(s) => s.as_str(),
        }
    }

    pub fn is_64_bit(&self) -> bool {
        matches!(self, Self::Arm64V8a | Self::X86_64)
    }

    pub fn requires_arm_translation_on_x64(&self) -> bool {
        matches!(self, Self::Arm64V8a | Self::ArmeabiV7a)
    }
}

impl fmt::Display for AndroidAbi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
