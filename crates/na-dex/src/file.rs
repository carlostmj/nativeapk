use crate::error::DexError;
use crate::header::{parse_dex_header, DexHeaderSummary};
use crate::uleb128::{read_mutf8_string, read_uleb128};

const NO_INDEX: u32 = 0xFFFF_FFFF;
pub const ACC_NATIVE: u32 = 0x0100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexProto {
    pub shorty: String,
    pub return_type: String,
    pub params: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexFieldId {
    pub class_type: String,
    pub field_type: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexMethodId {
    pub class_type: String,
    pub name: String,
    pub proto_idx: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexClassDef {
    pub class_name: String,
    pub superclass_name: Option<String>,
    pub access_flags: u32,
    pub class_data_off: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexTryHandler {
    pub type_idx: Option<u32>,
    pub addr: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexTryItem {
    pub start_addr: u32,
    pub insn_count: u16,
    pub handlers: Vec<DexTryHandler>,
    pub catch_all_addr: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexCodeItem {
    pub registers_size: u16,
    pub ins_size: u16,
    pub outs_size: u16,
    pub insns: Vec<u16>,
    pub tries: Vec<DexTryItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexEncodedMethod {
    pub method_idx: u32,
    pub access_flags: u32,
    pub code: Option<DexCodeItem>,
}

impl DexEncodedMethod {
    pub const fn is_native(&self) -> bool {
        (self.access_flags & ACC_NATIVE) != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexEncodedField {
    pub field_idx: u32,
    pub access_flags: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DexClassData {
    pub static_fields: Vec<DexEncodedField>,
    pub instance_fields: Vec<DexEncodedField>,
    pub direct_methods: Vec<DexEncodedMethod>,
    pub virtual_methods: Vec<DexEncodedMethod>,
}

/// Representação indexada de um arquivo `classes*.dex`.
#[derive(Debug, Clone)]
pub struct DexFile {
    raw: Vec<u8>,
    pub header: DexHeaderSummary,
    pub strings: Vec<String>,
    pub types: Vec<String>,
    pub protos: Vec<DexProto>,
    pub fields: Vec<DexFieldId>,
    pub methods: Vec<DexMethodId>,
    pub classes: Vec<DexClassDef>,
}

impl DexFile {
    pub fn parse(bytes: Vec<u8>) -> Result<Self, DexError> {
        let header = parse_dex_header(&bytes)?;
        let strings = parse_strings(&bytes, &header)?;
        let types = parse_types(&bytes, &header, &strings)?;
        let protos = parse_protos(&bytes, &header, &strings, &types)?;
        let fields = parse_fields(&bytes, &header, &strings, &types)?;
        let methods = parse_methods(&bytes, &header, &strings, &types)?;
        let classes = parse_classes(&bytes, &header, &types)?;

        Ok(Self {
            raw: bytes,
            header,
            strings,
            types,
            protos,
            fields,
            methods,
            classes,
        })
    }

    /// Converte nome Java (`com.foo.Bar`) para descritor DEX (`Lcom/foo/Bar;`).
    pub fn to_descriptor(java_class: &str) -> String {
        if java_class.starts_with('L') && java_class.ends_with(';') {
            java_class.to_string()
        } else {
            format!("L{};", java_class.replace('.', "/"))
        }
    }

    pub fn find_class(&self, descriptor_or_java: &str) -> Option<&DexClassDef> {
        let desc = Self::to_descriptor(descriptor_or_java);
        self.classes.iter().find(|c| c.class_name == desc)
    }

    pub fn parse_class_data(&self, class_def: &DexClassDef) -> Result<DexClassData, DexError> {
        if class_def.class_data_off == 0 {
            return Ok(DexClassData::default());
        }
        let mut pos = class_def.class_data_off as usize;
        let (static_cnt, n) = read_uleb128(slice_from(&self.raw, pos, "class_data")?)?;
        pos += n;
        let (instance_cnt, n) = read_uleb128(slice_from(&self.raw, pos, "class_data")?)?;
        pos += n;
        let (direct_cnt, n) = read_uleb128(slice_from(&self.raw, pos, "class_data")?)?;
        pos += n;
        let (virtual_cnt, n) = read_uleb128(slice_from(&self.raw, pos, "class_data")?)?;
        pos += n;

        let static_fields = read_encoded_fields(&self.raw, &mut pos, static_cnt as usize)?;
        let instance_fields = read_encoded_fields(&self.raw, &mut pos, instance_cnt as usize)?;
        let direct_methods = read_encoded_methods(&self.raw, &mut pos, direct_cnt as usize)?;
        let virtual_methods = read_encoded_methods(&self.raw, &mut pos, virtual_cnt as usize)?;

        Ok(DexClassData {
            static_fields,
            instance_fields,
            direct_methods,
            virtual_methods,
        })
    }

    pub fn find_method_in_class(
        &self,
        class_name: &str,
        method_name: &str,
    ) -> Result<(DexClassDef, DexEncodedMethod), DexError> {
        self.find_method_in_class_with_proto(class_name, method_name, None)
    }

    pub fn find_method_in_class_with_proto(
        &self,
        class_name: &str,
        method_name: &str,
        proto_idx: Option<u16>,
    ) -> Result<(DexClassDef, DexEncodedMethod), DexError> {
        let mut current = Some(class_name.to_string());
        let mut hops = 0usize;
        while let Some(cur_name) = current {
            if hops > 16 {
                break;
            }
            hops += 1;
            let Some(cls) = self.find_class(&cur_name).cloned() else {
                break;
            };
            let data = self.parse_class_data(&cls)?;
            for m in data.direct_methods.into_iter().chain(data.virtual_methods) {
                if let Some(meta) = self.methods.get(m.method_idx as usize) {
                    if meta.name == method_name
                        && proto_idx.map_or(true, |p| meta.proto_idx == p)
                    {
                        return Ok((cls, m));
                    }
                }
            }
            if method_name == "<init>" || method_name == "<clinit>" {
                break;
            }
            current = cls.superclass_name;
        }
        Err(DexError::MethodNotFound(format!("{class_name}.{method_name}")))
    }

    pub fn find_method_in_single_class_by_sig(
        &self,
        class_name: &str,
        method_name: &str,
        expected_sig: Option<(&str, &[String])>,
    ) -> Result<(DexClassDef, DexEncodedMethod), DexError> {
        let cls = self
            .find_class(class_name)
            .ok_or_else(|| DexError::ClassNotFound(class_name.to_string()))?
            .clone();
        let data = self.parse_class_data(&cls)?;
        for m in data.direct_methods.into_iter().chain(data.virtual_methods) {
            if let Some(meta) = self.methods.get(m.method_idx as usize) {
                if meta.name == method_name {
                    let sig_ok = match expected_sig {
                        None => true,
                        Some((ret, params)) => self
                            .protos
                            .get(meta.proto_idx as usize)
                            .map(|p| p.return_type == ret && p.params.as_slice() == params)
                            .unwrap_or(false),
                    };
                    if sig_ok {
                        return Ok((cls, m));
                    }
                }
            }
        }
        Err(DexError::MethodNotFound(format!("{class_name}.{method_name}")))
    }

    pub fn method_display(&self, method_idx: u32) -> String {
        match self.methods.get(method_idx as usize) {
            Some(m) => {
                let ret = self
                    .protos
                    .get(m.proto_idx as usize)
                    .map(|p| p.return_type.as_str())
                    .unwrap_or("?");
                format!("{}->{}():{}", m.class_type, m.name, ret)
            }
            None => format!("method#{method_idx}"),
        }
    }
}

fn read_encoded_fields(
    raw: &[u8],
    pos: &mut usize,
    count: usize,
) -> Result<Vec<DexEncodedField>, DexError> {
    let mut out = Vec::with_capacity(count);
    let mut idx_acc = 0u32;
    for _ in 0..count {
        let (diff, n) = read_uleb128(slice_from(raw, *pos, "encoded_field")?)?;
        *pos += n;
        let (flags, n) = read_uleb128(slice_from(raw, *pos, "encoded_field_flags")?)?;
        *pos += n;
        idx_acc += diff;
        out.push(DexEncodedField {
            field_idx: idx_acc,
            access_flags: flags,
        });
    }
    Ok(out)
}

fn read_encoded_methods(
    raw: &[u8],
    pos: &mut usize,
    count: usize,
) -> Result<Vec<DexEncodedMethod>, DexError> {
    let mut out = Vec::with_capacity(count);
    let mut idx_acc = 0u32;
    for _ in 0..count {
        let (diff, n) = read_uleb128(slice_from(raw, *pos, "encoded_method")?)?;
        *pos += n;
        let (flags, n) = read_uleb128(slice_from(raw, *pos, "encoded_method_flags")?)?;
        *pos += n;
        let (code_off, n) = read_uleb128(slice_from(raw, *pos, "encoded_method_code")?)?;
        *pos += n;
        idx_acc += diff;
        let code = if code_off == 0 {
            None
        } else {
            Some(parse_code_item(raw, code_off as usize)?)
        };
        out.push(DexEncodedMethod {
            method_idx: idx_acc,
            access_flags: flags,
            code,
        });
    }
    Ok(out)
}

fn parse_code_item(raw: &[u8], off: usize) -> Result<DexCodeItem, DexError> {
    let s = slice_from(raw, off, "code_item")?;
    if s.len() < 16 {
        return Err(DexError::OutOfBounds("code_item header"));
    }
    let registers_size = get_u16(s, 0);
    let ins_size = get_u16(s, 2);
    let outs_size = get_u16(s, 4);
    let tries_size = get_u16(s, 6) as usize;
    let insns_size = get_u32(s, 12) as usize;
    let byte_len = insns_size * 2;
    let insns_bytes = s
        .get(16..16 + byte_len)
        .ok_or(DexError::OutOfBounds("code_item insns"))?;
    let insns = insns_bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();

    let tries = if tries_size == 0 {
        Vec::new()
    } else {
        parse_tries(s, 16 + byte_len, insns_size, tries_size)
    };

    Ok(DexCodeItem {
        registers_size,
        ins_size,
        outs_size,
        insns,
        tries,
    })
}

fn parse_tries(
    code_slice: &[u8],
    after_insns: usize,
    insns_size: usize,
    tries_size: usize,
) -> Vec<DexTryItem> {
    let mut tries_off = after_insns;
    if (insns_size % 2) != 0 {
        tries_off += 2; // padding para alinhar try_item em 4 bytes
    }
    let handlers_base = tries_off + tries_size * 8;
    if handlers_base > code_slice.len() {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(tries_size);
    for i in 0..tries_size {
        let toff = tries_off + i * 8;
        let start_addr = get_u32(code_slice, toff);
        let insn_count = get_u16(code_slice, toff + 4);
        let handler_off = get_u16(code_slice, toff + 6) as usize;
        let (handlers, catch_all_addr) =
            parse_catch_handler(code_slice, handlers_base + handler_off);
        out.push(DexTryItem {
            start_addr,
            insn_count,
            handlers,
            catch_all_addr,
        });
    }
    out
}

fn parse_catch_handler(code_slice: &[u8], off: usize) -> (Vec<DexTryHandler>, Option<u32>) {
    let Some(mut cur) = code_slice.get(off..) else {
        return (Vec::new(), None);
    };
    let Ok((size_signed, n)) = read_sleb128(cur) else {
        return (Vec::new(), None);
    };
    cur = &cur[n..];

    let count = size_signed.unsigned_abs() as usize;
    let mut handlers = Vec::with_capacity(count);
    for _ in 0..count {
        let Ok((type_idx, n1)) = read_uleb128(cur) else {
            break;
        };
        cur = &cur[n1..];
        let Ok((addr, n2)) = read_uleb128(cur) else {
            break;
        };
        cur = &cur[n2..];
        handlers.push(DexTryHandler {
            type_idx: Some(type_idx),
            addr,
        });
    }

    let catch_all_addr = if size_signed <= 0 {
        read_uleb128(cur).ok().map(|(a, _)| a)
    } else {
        None
    };

    (handlers, catch_all_addr)
}

fn read_sleb128(bytes: &[u8]) -> Result<(i32, usize), DexError> {
    let mut result: i32 = 0;
    let mut shift = 0u32;
    for (idx, &b) in bytes.iter().take(5).enumerate() {
        result |= ((b & 0x7F) as i32) << shift;
        shift += 7;
        if (b & 0x80) == 0 {
            if shift < 32 && (b & 0x40) != 0 {
                result |= !0i32 << shift;
            }
            return Ok((result, idx + 1));
        }
    }
    Err(DexError::InvalidUleb128)
}

fn parse_strings(raw: &[u8], hdr: &DexHeaderSummary) -> Result<Vec<String>, DexError> {
    let base = hdr.string_ids_off as usize;
    let count = hdr.string_ids_size as usize;
    let table = slice_len(raw, base, count * 4, "string_ids")?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let data_off = get_u32(table, i * 4) as usize;
        out.push(read_mutf8_string(slice_from(raw, data_off, "string_data")?)?);
    }
    Ok(out)
}

fn parse_types(
    raw: &[u8],
    hdr: &DexHeaderSummary,
    strings: &[String],
) -> Result<Vec<String>, DexError> {
    let base = hdr.type_ids_off as usize;
    let count = hdr.type_ids_size as usize;
    let table = slice_len(raw, base, count * 4, "type_ids")?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let str_idx = get_u32(table, i * 4) as usize;
        let s = strings
            .get(str_idx)
            .ok_or(DexError::OutOfBounds("type_id string"))?;
        out.push(s.clone());
    }
    Ok(out)
}

fn parse_protos(
    raw: &[u8],
    hdr: &DexHeaderSummary,
    strings: &[String],
    types: &[String],
) -> Result<Vec<DexProto>, DexError> {
    let base = hdr.proto_ids_off as usize;
    let count = hdr.proto_ids_size as usize;
    let table = slice_len(raw, base, count * 12, "proto_ids")?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = i * 12;
        let shorty_idx = get_u32(table, off) as usize;
        let ret_idx = get_u32(table, off + 4) as usize;
        let params_off = get_u32(table, off + 8) as usize;
        let shorty = strings.get(shorty_idx).cloned().unwrap_or_default();
        let return_type = types.get(ret_idx).cloned().unwrap_or_default();
        let params = if params_off == 0 {
            Vec::new()
        } else {
            parse_type_list(raw, params_off, types)?
        };
        out.push(DexProto {
            shorty,
            return_type,
            params,
        });
    }
    Ok(out)
}

fn parse_type_list(raw: &[u8], off: usize, types: &[String]) -> Result<Vec<String>, DexError> {
    let s = slice_from(raw, off, "type_list")?;
    if s.len() < 4 {
        return Err(DexError::OutOfBounds("type_list size"));
    }
    let size = get_u32(s, 0) as usize;
    let items = slice_len(s, 4, size * 2, "type_list items")?;
    let mut out = Vec::with_capacity(size);
    for i in 0..size {
        let idx = get_u16(items, i * 2) as usize;
        out.push(types.get(idx).cloned().unwrap_or_default());
    }
    Ok(out)
}

fn parse_fields(
    raw: &[u8],
    hdr: &DexHeaderSummary,
    strings: &[String],
    types: &[String],
) -> Result<Vec<DexFieldId>, DexError> {
    let base = hdr.field_ids_off as usize;
    let count = hdr.field_ids_size as usize;
    let table = slice_len(raw, base, count * 8, "field_ids")?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = i * 8;
        let class_idx = get_u16(table, off) as usize;
        let type_idx = get_u16(table, off + 2) as usize;
        let name_idx = get_u32(table, off + 4) as usize;
        out.push(DexFieldId {
            class_type: types.get(class_idx).cloned().unwrap_or_default(),
            field_type: types.get(type_idx).cloned().unwrap_or_default(),
            name: strings.get(name_idx).cloned().unwrap_or_default(),
        });
    }
    Ok(out)
}

fn parse_methods(
    raw: &[u8],
    hdr: &DexHeaderSummary,
    strings: &[String],
    types: &[String],
) -> Result<Vec<DexMethodId>, DexError> {
    let base = hdr.method_ids_off as usize;
    let count = hdr.method_ids_size as usize;
    let table = slice_len(raw, base, count * 8, "method_ids")?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = i * 8;
        let class_idx = get_u16(table, off) as usize;
        let proto_idx = get_u16(table, off + 2);
        let name_idx = get_u32(table, off + 4) as usize;
        out.push(DexMethodId {
            class_type: types.get(class_idx).cloned().unwrap_or_default(),
            name: strings.get(name_idx).cloned().unwrap_or_default(),
            proto_idx,
        });
    }
    Ok(out)
}

fn parse_classes(
    raw: &[u8],
    hdr: &DexHeaderSummary,
    types: &[String],
) -> Result<Vec<DexClassDef>, DexError> {
    let base = hdr.class_defs_off as usize;
    let count = hdr.class_defs_size as usize;
    let table = slice_len(raw, base, count * 32, "class_defs")?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = i * 32;
        let class_idx = get_u32(table, off) as usize;
        let access_flags = get_u32(table, off + 4);
        let super_idx = get_u32(table, off + 8);
        let class_data_off = get_u32(table, off + 24);
        let class_name = types.get(class_idx).cloned().unwrap_or_default();
        let superclass_name = if super_idx == NO_INDEX {
            None
        } else {
            types.get(super_idx as usize).cloned()
        };
        out.push(DexClassDef {
            class_name,
            superclass_name,
            access_flags,
            class_data_off,
        });
    }
    Ok(out)
}

fn slice_from<'a>(buf: &'a [u8], off: usize, ctx: &'static str) -> Result<&'a [u8], DexError> {
    buf.get(off..).ok_or(DexError::OutOfBounds(ctx))
}

fn slice_len<'a>(
    buf: &'a [u8],
    off: usize,
    len: usize,
    ctx: &'static str,
) -> Result<&'a [u8], DexError> {
    let end = off.checked_add(len).ok_or(DexError::OutOfBounds(ctx))?;
    buf.get(off..end).ok_or(DexError::OutOfBounds(ctx))
}

fn get_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

fn get_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}
