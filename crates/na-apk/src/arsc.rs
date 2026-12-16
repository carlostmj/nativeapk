//! Resolvedor leve de `resources.arsc` para traduzir IDs `@0xPPTTNNNN` (ex: `android:label`).

use crate::axml::types::ResValueType;
use crate::string_pool::{read_string_pool_entry, read_u16, read_u32, ResChunkType};

const NO_ENTRY: u32 = 0xFFFF_FFFF;
const TYPE_FLAG_SPARSE: u8 = 0x01;
const ENTRY_FLAG_COMPLEX: u16 = 0x0001;
const ENTRY_FLAG_COMPACT: u16 = 0x0008;

/// ID de recurso Android de 32 bits (`0xPPTTNNNN`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceId {
    pub package_id: u8,
    pub type_id: u8,
    pub entry_id: u16,
}

impl ResourceId {
    pub const fn from_u32(raw: u32) -> Self {
        Self {
            package_id: ((raw >> 24) & 0xFF) as u8,
            type_id: ((raw >> 16) & 0xFF) as u8,
            entry_id: (raw & 0xFFFF) as u16,
        }
    }
}

struct GlobalPoolSlice<'a> {
    chunk: &'a [u8],
    header_size: usize,
}

/// Resolve um `ResourceId` para sua string no `resources.arsc`, priorizando a configuração padrão.
pub fn resolve_resource_string(arsc_bytes: &[u8], raw_id: u32) -> Option<String> {
    if arsc_bytes.len() < 12 {
        return None;
    }
    let root_type = ResChunkType::from_u16(read_u16(arsc_bytes, 0).ok()?);
    if root_type != ResChunkType::Table {
        return None;
    }
    let header_size = read_u16(arsc_bytes, 2).ok()? as usize;
    let total_size = (read_u32(arsc_bytes, 4).ok()? as usize).min(arsc_bytes.len());
    let target = ResourceId::from_u32(raw_id);

    let mut global_pool: Option<GlobalPoolSlice<'_>> = None;
    let mut best_match: Option<(bool, String)> = None;

    let mut pos = header_size;
    while pos + 8 <= total_size {
        let ctype = ResChunkType::from_u16(read_u16(arsc_bytes, pos).ok()?);
        let chs = read_u16(arsc_bytes, pos + 2).ok()? as usize;
        let csz = read_u32(arsc_bytes, pos + 4).ok()? as usize;
        if csz < 8 || pos + csz > total_size {
            break;
        }
        let chunk = &arsc_bytes[pos..pos + csz];

        match ctype {
            ResChunkType::StringPool if global_pool.is_none() => {
                global_pool = Some(GlobalPoolSlice {
                    chunk,
                    header_size: chs,
                });
            }
            ResChunkType::TablePackage => {
                let pkg_id = read_u32(chunk, 8).ok()? as u8;
                if pkg_id == target.package_id {
                    if let Some(ref pool) = global_pool {
                        scan_package(chunk, chs, target, pool, &mut best_match);
                        if matches!(best_match, Some((true, _))) {
                            break;
                        }
                    }
                }
            }
            _ => {}
        }

        pos += csz;
    }

    best_match.map(|(_, s)| s)
}

/// Resolve valores de cor ARSC empacotados como `0xAARRGGBB`.
pub fn resolve_resource_color(arsc_bytes: &[u8], raw_id: u32) -> Option<u32> {
    if arsc_bytes.len() < 12
        || ResChunkType::from_u16(read_u16(arsc_bytes, 0).ok()?) != ResChunkType::Table
    {
        return None;
    }
    let target = ResourceId::from_u32(raw_id);
    let header_size = read_u16(arsc_bytes, 2).ok()? as usize;
    let total_size = (read_u32(arsc_bytes, 4).ok()? as usize).min(arsc_bytes.len());
    let mut pos = header_size;
    let mut fallback = None;
    while pos + 8 <= total_size {
        let kind = ResChunkType::from_u16(read_u16(arsc_bytes, pos).ok()?);
        let chunk_size = read_u32(arsc_bytes, pos + 4).ok()? as usize;
        let chunk_header = read_u16(arsc_bytes, pos + 2).ok()? as usize;
        if chunk_size < 8 || pos + chunk_size > total_size {
            break;
        }
        let chunk = &arsc_bytes[pos..pos + chunk_size];
        if kind == ResChunkType::TablePackage && read_u32(chunk, 8).ok()? as u8 == target.package_id
        {
            let mut child_pos = chunk_header;
            while child_pos + 8 <= chunk.len() {
                let child_kind = ResChunkType::from_u16(read_u16(chunk, child_pos).ok()?);
                let child_header = read_u16(chunk, child_pos + 2).ok()? as usize;
                let child_size = read_u32(chunk, child_pos + 4).ok()? as usize;
                if child_size < 8 || child_pos + child_size > chunk.len() {
                    break;
                }
                let child = &chunk[child_pos..child_pos + child_size];
                if child_kind == ResChunkType::TableType
                    && child.len() >= 28
                    && child[8] == target.type_id
                {
                    if let Some((dtype, data)) =
                        lookup_type_entry_raw(child, child_header, target.entry_id)
                    {
                        if matches!(dtype, ResValueType::IntHex | ResValueType::IntDec) {
                            if is_default_locale_config(child) {
                                return Some(data);
                            }
                            fallback.get_or_insert(data);
                        }
                    }
                }
                child_pos += child_size;
            }
        }
        pos += chunk_size;
    }
    fallback
}

fn scan_package(
    pkg_chunk: &[u8],
    pkg_header_size: usize,
    target: ResourceId,
    global_pool: &GlobalPoolSlice<'_>,
    best_match: &mut Option<(bool, String)>,
) {
    let mut pos = pkg_header_size;
    while pos + 8 <= pkg_chunk.len() {
        let Ok(raw_type) = read_u16(pkg_chunk, pos) else {
            break;
        };
        let Ok(chs) = read_u16(pkg_chunk, pos + 2) else {
            break;
        };
        let Ok(csz) = read_u32(pkg_chunk, pos + 4) else {
            break;
        };
        let chs = chs as usize;
        let csz = csz as usize;
        if csz < 8 || pos + csz > pkg_chunk.len() {
            break;
        }
        let chunk = &pkg_chunk[pos..pos + csz];

        if ResChunkType::from_u16(raw_type) == ResChunkType::TableType && chunk.len() >= 28 {
            let type_id = chunk[8];
            if type_id == target.type_id {
                let is_default = is_default_locale_config(chunk);
                if let Some(val) = lookup_type_entry(chunk, chs, target.entry_id, global_pool) {
                    if is_default {
                        *best_match = Some((true, val));
                        return;
                    } else if best_match.is_none() {
                        *best_match = Some((false, val));
                    }
                }
            }
        }

        pos += csz;
    }
}

fn is_default_locale_config(type_chunk: &[u8]) -> bool {
    if type_chunk.len() < 32 {
        return false;
    }
    type_chunk[28] == 0 && type_chunk[29] == 0 && type_chunk[30] == 0 && type_chunk[31] == 0
}

fn lookup_type_entry(
    chunk: &[u8],
    header_size: usize,
    entry_id: u16,
    global_pool: &GlobalPoolSlice<'_>,
) -> Option<String> {
    let (dtype, data) = lookup_type_entry_raw(chunk, header_size, entry_id)?;
    resolve_value(dtype, data, global_pool)
}

fn lookup_type_entry_raw(
    chunk: &[u8],
    header_size: usize,
    entry_id: u16,
) -> Option<(ResValueType, u32)> {
    let flags = chunk[9];
    let entry_count = read_u32(chunk, 12).ok()? as usize;
    let entries_start = read_u32(chunk, 16).ok()? as usize;

    let rel_offset = if (flags & TYPE_FLAG_SPARSE) != 0 {
        find_sparse_offset(chunk, header_size, entry_count, entry_id)?
    } else {
        let idx = entry_id as usize;
        if idx >= entry_count {
            return None;
        }
        let off = read_u32(chunk, header_size + idx * 4).ok()?;
        if off == NO_ENTRY {
            return None;
        }
        off as usize
    };

    let entry_pos = entries_start + rel_offset;
    if entry_pos + 8 > chunk.len() {
        return None;
    }

    let entry_size_or_key = read_u16(chunk, entry_pos).ok()?;
    let entry_flags = read_u16(chunk, entry_pos + 2).ok()?;

    if (entry_flags & ENTRY_FLAG_COMPACT) != 0 {
        let dtype = ResValueType::from_u8(((entry_flags >> 8) & 0xFF) as u8);
        let data = read_u32(chunk, entry_pos + 4).ok()?;
        return Some((dtype, data));
    }

    if (entry_flags & ENTRY_FLAG_COMPLEX) != 0 {
        return None;
    }

    let val_pos = entry_pos + entry_size_or_key as usize;
    if val_pos + 8 > chunk.len() {
        return None;
    }
    let dtype = ResValueType::from_u8(chunk[val_pos + 3]);
    let data = read_u32(chunk, val_pos + 4).ok()?;
    Some((dtype, data))
}

fn find_sparse_offset(
    chunk: &[u8],
    header_size: usize,
    entry_count: usize,
    entry_id: u16,
) -> Option<usize> {
    for i in 0..entry_count {
        let off = header_size + i * 4;
        let idx = read_u16(chunk, off).ok()?;
        if idx == entry_id {
            let scaled = read_u16(chunk, off + 2).ok()?;
            return Some((scaled as usize) * 4);
        }
    }
    None
}

fn resolve_value(
    dtype: ResValueType,
    data: u32,
    global_pool: &GlobalPoolSlice<'_>,
) -> Option<String> {
    if dtype == ResValueType::String {
        read_string_pool_entry(global_pool.chunk, global_pool.header_size, data as usize).ok()
    } else {
        None
    }
}
