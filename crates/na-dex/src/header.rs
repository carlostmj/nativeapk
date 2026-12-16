use crate::error::DexError;
use crate::version::DexVersion;

pub const DEX_HEADER_SIZE: usize = 112;

/// Cabeçalho resumido de um arquivo DEX válido (`dex\n035\0` .. `041`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexHeaderSummary {
    pub version: DexVersion,
    pub file_size: u32,
    pub string_ids_size: u32,
    pub type_ids_size: u32,
    pub proto_ids_size: u32,
    pub field_ids_size: u32,
    pub method_ids_size: u32,
    pub class_defs_size: u32,
}

/// Verifica se os primeiros bytes correspondem à assinatura mágica `dex\n...\0`.
pub fn is_valid_dex_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 8 && &bytes[0..4] == b"dex\n" && bytes[7] == 0
}

/// Faz o parsing do cabeçalho padrão de 112 bytes de um arquivo `.dex`.
pub fn parse_dex_header(bytes: &[u8]) -> Result<DexHeaderSummary, DexError> {
    if !is_valid_dex_magic(bytes) {
        return Err(DexError::InvalidMagic);
    }
    if bytes.len() < DEX_HEADER_SIZE {
        return Err(DexError::TooShort);
    }

    let version = DexVersion::from_bytes([bytes[4], bytes[5], bytes[6]]);
    Ok(DexHeaderSummary {
        version,
        file_size: read_u32(bytes, 32),
        string_ids_size: read_u32(bytes, 56),
        type_ids_size: read_u32(bytes, 64),
        proto_ids_size: read_u32(bytes, 72),
        field_ids_size: read_u32(bytes, 80),
        method_ids_size: read_u32(bytes, 88),
        class_defs_size: read_u32(bytes, 96),
    })
}

fn read_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}
