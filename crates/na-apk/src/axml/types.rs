use std::fmt;

pub use crate::string_pool::ResChunkType;

/// Alias retrocompatível para chunks AXML usando o enum unificado `ResChunkType`.
pub type AxmlChunkType = ResChunkType;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AxmlError {
    UnexpectedEof,
    InvalidMagic(u16),
    InvalidStringPool(String),
    InvalidUtf8,
}

impl fmt::Display for AxmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof => write!(f, "AXML truncado inesperadamente"),
            Self::InvalidMagic(t) => write!(f, "cabeçalho AXML inválido (chunk type 0x{t:04x})"),
            Self::InvalidStringPool(msg) => write!(f, "StringPool inválido: {msg}"),
            Self::InvalidUtf8 => write!(f, "string UTF-8/UTF-16 inválida no AXML"),
        }
    }
}

impl std::error::Error for AxmlError {}

/// Tipos primitivos de valor (`Res_value::dataType`) usados em atributos AXML/ARSC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResValueType {
    Null,
    Reference,
    Attribute,
    String,
    Float,
    Dimension,
    Fraction,
    IntDec,
    IntHex,
    IntBoolean,
    Unknown(u8),
}

impl ResValueType {
    pub const fn from_u8(raw: u8) -> Self {
        match raw {
            0x00 => Self::Null,
            0x01 => Self::Reference,
            0x02 => Self::Attribute,
            0x03 => Self::String,
            0x04 => Self::Float,
            0x05 => Self::Dimension,
            0x06 => Self::Fraction,
            0x10 => Self::IntDec,
            0x11 => Self::IntHex,
            0x12 => Self::IntBoolean,
            other => Self::Unknown(other),
        }
    }

    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Null => 0x00,
            Self::Reference => 0x01,
            Self::Attribute => 0x02,
            Self::String => 0x03,
            Self::Float => 0x04,
            Self::Dimension => 0x05,
            Self::Fraction => 0x06,
            Self::IntDec => 0x10,
            Self::IntHex => 0x11,
            Self::IntBoolean => 0x12,
            Self::Unknown(v) => v,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AxmlValue {
    String(String),
    Int(i32),
    Hex(u32),
    Bool(bool),
    Reference(u32),
    Null,
    Raw { data_type: ResValueType, data: u32 },
}

impl AxmlValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Self::Int(v) if *v >= 0 => Some(*v as u32),
            Self::Hex(v) | Self::Reference(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_reference(&self) -> Option<u32> {
        match self {
            Self::Reference(id) => Some(*id),
            _ => None,
        }
    }

    pub fn format_display(&self) -> String {
        match self {
            Self::String(s) => s.clone(),
            Self::Reference(id) => format!("@0x{id:08x}"),
            Self::Int(v) => v.to_string(),
            Self::Hex(v) => format!("0x{v:08x}"),
            Self::Bool(b) => b.to_string(),
            Self::Null => String::new(),
            Self::Raw { data_type, data } => {
                format!("type(0x{:02x}):0x{data:08x}", data_type.to_u8())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxmlAttribute {
    pub namespace: Option<String>,
    pub name: String,
    pub value: AxmlValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxmlElement {
    pub namespace: Option<String>,
    pub name: String,
    pub attributes: Vec<AxmlAttribute>,
    pub children: Vec<AxmlElement>,
}

impl AxmlElement {
    pub fn attr(&self, name: &str) -> Option<&AxmlValue> {
        self.attributes
            .iter()
            .find(|a| a.name == name)
            .map(|a| &a.value)
    }

    pub fn attr_str(&self, name: &str) -> Option<&str> {
        self.attr(name).and_then(AxmlValue::as_str)
    }
}
