use crate::axml::types::AxmlError;

const FLAG_UTF8: u32 = 1 << 8;

/// Tipos de chunk do formato binário de recursos/XML do Android (`ResourceTypes.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResChunkType {
    StringPool,
    Table,
    Xml,
    StartNamespace,
    EndNamespace,
    StartElement,
    EndElement,
    CData,
    ResourceMap,
    TablePackage,
    TableType,
    TableTypeSpec,
    Unknown(u16),
}

impl ResChunkType {
    pub const fn from_u16(raw: u16) -> Self {
        match raw {
            0x0001 => Self::StringPool,
            0x0002 => Self::Table,
            0x0003 => Self::Xml,
            0x0100 => Self::StartNamespace,
            0x0101 => Self::EndNamespace,
            0x0102 => Self::StartElement,
            0x0103 => Self::EndElement,
            0x0104 => Self::CData,
            0x0180 => Self::ResourceMap,
            0x0200 => Self::TablePackage,
            0x0201 => Self::TableType,
            0x0202 => Self::TableTypeSpec,
            other => Self::Unknown(other),
        }
    }

    pub const fn to_u16(self) -> u16 {
        match self {
            Self::StringPool => 0x0001,
            Self::Table => 0x0002,
            Self::Xml => 0x0003,
            Self::StartNamespace => 0x0100,
            Self::EndNamespace => 0x0101,
            Self::StartElement => 0x0102,
            Self::EndElement => 0x0103,
            Self::CData => 0x0104,
            Self::ResourceMap => 0x0180,
            Self::TablePackage => 0x0200,
            Self::TableType => 0x0201,
            Self::TableTypeSpec => 0x0202,
            Self::Unknown(v) => v,
        }
    }
}

/// Faz o parsing de um chunk `RES_STRING_POOL_TYPE` compartilhado entre AXML e ARSC.
pub fn parse_string_pool(chunk: &[u8], header_size: usize) -> Result<Vec<String>, AxmlError> {
    if chunk.len() < 28 || header_size < 28 {
        return Err(AxmlError::UnexpectedEof);
    }
    let string_count = read_u32(chunk, 8)? as usize;
    let flags = read_u32(chunk, 16)?;
    let strings_start = read_u32(chunk, 20)? as usize;
    let is_utf8 = (flags & FLAG_UTF8) != 0;

    let offsets_end = header_size + string_count * 4;
    if offsets_end > chunk.len() || strings_start > chunk.len() {
        return Err(AxmlError::InvalidStringPool("offsets fora dos limites".into()));
    }

    let mut out = Vec::with_capacity(string_count);
    for i in 0..string_count {
        let rel = read_u32(chunk, header_size + i * 4)? as usize;
        let str_off = strings_start + rel;
        if str_off >= chunk.len() {
            return Err(AxmlError::InvalidStringPool("string fora dos limites".into()));
        }
        let s = read_string_at(&chunk[str_off..], is_utf8)?;
        out.push(s);
    }
    Ok(out)
}

/// Lê apenas uma entrada específica de `RES_STRING_POOL_TYPE` em O(1) sem alocar o pool inteiro.
pub fn read_string_pool_entry(
    chunk: &[u8],
    header_size: usize,
    index: usize,
) -> Result<String, AxmlError> {
    if chunk.len() < 28 || header_size < 28 {
        return Err(AxmlError::UnexpectedEof);
    }
    let string_count = read_u32(chunk, 8)? as usize;
    if index >= string_count {
        return Err(AxmlError::InvalidStringPool("índice fora dos limites".into()));
    }
    let flags = read_u32(chunk, 16)?;
    let strings_start = read_u32(chunk, 20)? as usize;
    let is_utf8 = (flags & FLAG_UTF8) != 0;

    let rel = read_u32(chunk, header_size + index * 4)? as usize;
    let str_off = strings_start + rel;
    if str_off >= chunk.len() {
        return Err(AxmlError::InvalidStringPool("string fora dos limites".into()));
    }
    read_string_at(&chunk[str_off..], is_utf8)
}

fn read_string_at(slice: &[u8], is_utf8: bool) -> Result<String, AxmlError> {
    if is_utf8 {
        read_pool_utf8(slice)
    } else {
        read_pool_utf16(slice)
    }
}

fn read_pool_utf8(slice: &[u8]) -> Result<String, AxmlError> {
    let (_char_len, p1) = read_u8_len(slice)?;
    let (byte_len, p2) = read_u8_len(&slice[p1..])?;
    let start = p1 + p2;
    let end = start + byte_len;
    if end > slice.len() {
        return Err(AxmlError::UnexpectedEof);
    }
    // Android AAPT2 pode emitir CESU-8/UTF-8 modificado para emojis; lossy evita abortar o pool inteiro.
    Ok(String::from_utf8_lossy(&slice[start..end]).into_owned())
}

fn read_u8_len(slice: &[u8]) -> Result<(usize, usize), AxmlError> {
    if slice.is_empty() {
        return Err(AxmlError::UnexpectedEof);
    }
    let b0 = slice[0] as usize;
    if (b0 & 0x80) != 0 {
        if slice.len() < 2 {
            return Err(AxmlError::UnexpectedEof);
        }
        let b1 = slice[1] as usize;
        Ok((((b0 & 0x7F) << 8) | b1, 2))
    } else {
        Ok((b0, 1))
    }
}

fn read_pool_utf16(slice: &[u8]) -> Result<String, AxmlError> {
    if slice.len() < 2 {
        return Err(AxmlError::UnexpectedEof);
    }
    let first = read_u16(slice, 0)? as usize;
    let (char_len, start) = if (first & 0x8000) != 0 {
        if slice.len() < 4 {
            return Err(AxmlError::UnexpectedEof);
        }
        let second = read_u16(slice, 2)? as usize;
        (((first & 0x7FFF) << 16) | second, 4)
    } else {
        (first, 2)
    };
    let end = start + char_len * 2;
    if end > slice.len() {
        return Err(AxmlError::UnexpectedEof);
    }
    let units: Vec<u16> = slice[start..end]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&units).map_err(|_| AxmlError::InvalidUtf8)
}

pub fn read_u16(buf: &[u8], off: usize) -> Result<u16, AxmlError> {
    buf.get(off..off + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or(AxmlError::UnexpectedEof)
}

pub fn read_u32(buf: &[u8], off: usize) -> Result<u32, AxmlError> {
    buf.get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or(AxmlError::UnexpectedEof)
}

pub fn read_i32(buf: &[u8], off: usize) -> Result<i32, AxmlError> {
    buf.get(off..off + 4)
        .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or(AxmlError::UnexpectedEof)
}
