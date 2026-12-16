use crate::axml::types::{
    AxmlAttribute, AxmlChunkType, AxmlElement, AxmlError, AxmlValue, ResValueType,
};
use crate::string_pool::{parse_string_pool, read_i32, read_u16, read_u32};

pub fn parse_axml_tree(bytes: &[u8]) -> Result<AxmlElement, AxmlError> {
    if bytes.len() < 8 {
        return Err(AxmlError::UnexpectedEof);
    }
    let root_raw = read_u16(bytes, 0)?;
    if AxmlChunkType::from_u16(root_raw) != AxmlChunkType::Xml {
        return Err(AxmlError::InvalidMagic(root_raw));
    }
    let header_size = read_u16(bytes, 2)? as usize;
    let total_size = read_u32(bytes, 4)? as usize;
    let end = total_size.min(bytes.len());

    let mut pos = header_size;
    let mut strings: Vec<String> = Vec::new();
    let mut stack: Vec<AxmlElement> = Vec::new();
    let mut root: Option<AxmlElement> = None;

    while pos + 8 <= end {
        let chunk_type = AxmlChunkType::from_u16(read_u16(bytes, pos)?);
        let chunk_header_size = read_u16(bytes, pos + 2)? as usize;
        let chunk_size = read_u32(bytes, pos + 4)? as usize;
        if chunk_size < 8 || pos + chunk_size > end {
            return Err(AxmlError::UnexpectedEof);
        }
        let chunk = &bytes[pos..pos + chunk_size];

        match chunk_type {
            AxmlChunkType::StringPool => {
                strings = parse_string_pool(chunk, chunk_header_size)?;
            }
            AxmlChunkType::StartElement => {
                let elem = parse_start_element(chunk, &strings)?;
                stack.push(elem);
            }
            AxmlChunkType::EndElement => {
                if let Some(elem) = stack.pop() {
                    attach_element(&mut stack, &mut root, elem);
                }
            }
            AxmlChunkType::ResourceMap
            | AxmlChunkType::StartNamespace
            | AxmlChunkType::EndNamespace
            | AxmlChunkType::CData
            | AxmlChunkType::Xml
            | AxmlChunkType::Table
            | AxmlChunkType::TablePackage
            | AxmlChunkType::TableType
            | AxmlChunkType::TableTypeSpec
            | AxmlChunkType::Unknown(_) => {}
        }

        pos += chunk_size;
    }

    while let Some(elem) = stack.pop() {
        attach_element(&mut stack, &mut root, elem);
    }

    root.ok_or(AxmlError::UnexpectedEof)
}

fn attach_element(stack: &mut [AxmlElement], root: &mut Option<AxmlElement>, elem: AxmlElement) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(elem);
    } else {
        *root = Some(elem);
    }
}

fn parse_start_element(chunk: &[u8], strings: &[String]) -> Result<AxmlElement, AxmlError> {
    if chunk.len() < 36 {
        return Err(AxmlError::UnexpectedEof);
    }
    let ns_idx = read_i32(chunk, 16)?;
    let name_idx = read_i32(chunk, 20)?;
    let attr_start = read_u16(chunk, 24)? as usize;
    let attr_size = read_u16(chunk, 26)? as usize;
    let attr_count = read_u16(chunk, 28)? as usize;

    let name = get_string(strings, name_idx).unwrap_or_default();
    let namespace = get_string(strings, ns_idx);

    let attrs_base = 16 + attr_start;
    let mut attributes = Vec::with_capacity(attr_count);
    for i in 0..attr_count {
        let off = attrs_base + i * attr_size;
        if off + 20 > chunk.len() {
            return Err(AxmlError::UnexpectedEof);
        }
        let a_ns_idx = read_i32(chunk, off)?;
        let a_name_idx = read_i32(chunk, off + 4)?;
        let a_raw_val_idx = read_i32(chunk, off + 8)?;
        let a_data_type = ResValueType::from_u8(chunk[off + 15]);
        let a_data = read_u32(chunk, off + 16)?;

        let a_name = get_string(strings, a_name_idx).unwrap_or_default();
        let a_ns = get_string(strings, a_ns_idx);
        let value = decode_attr_value(strings, a_raw_val_idx, a_data_type, a_data);
        attributes.push(AxmlAttribute {
            namespace: a_ns,
            name: a_name,
            value,
        });
    }

    Ok(AxmlElement {
        namespace,
        name,
        attributes,
        children: Vec::new(),
    })
}

fn decode_attr_value(
    strings: &[String],
    raw_idx: i32,
    data_type: ResValueType,
    data: u32,
) -> AxmlValue {
    match data_type {
        ResValueType::String => {
            let idx = if raw_idx >= 0 { raw_idx } else { data as i32 };
            AxmlValue::String(get_string(strings, idx).unwrap_or_default())
        }
        ResValueType::Reference => AxmlValue::Reference(data),
        ResValueType::IntDec => AxmlValue::Int(data as i32),
        ResValueType::IntHex => AxmlValue::Hex(data),
        ResValueType::IntBoolean => AxmlValue::Bool(data != 0),
        ResValueType::Null => {
            if let Some(s) = get_string(strings, raw_idx) {
                AxmlValue::String(s)
            } else {
                AxmlValue::Null
            }
        }
        other => AxmlValue::Raw {
            data_type: other,
            data,
        },
    }
}

fn get_string(strings: &[String], idx: i32) -> Option<String> {
    if idx < 0 {
        None
    } else {
        strings.get(idx as usize).cloned()
    }
}
