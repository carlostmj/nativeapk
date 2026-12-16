use crate::axml::types::{AxmlChunkType, ResValueType};

const FLAG_UTF8: u32 = 1 << 8;

pub fn build_axml_string_pool(strings: &[&str], utf8: bool) -> Vec<u8> {
    let mut string_data = Vec::new();
    let mut offsets = Vec::with_capacity(strings.len());

    for s in strings {
        offsets.push(string_data.len() as u32);
        if utf8 {
            let char_len = s.chars().count();
            let bytes = s.as_bytes();
            string_data.push(char_len as u8);
            string_data.push(bytes.len() as u8);
            string_data.extend_from_slice(bytes);
            string_data.push(0);
        } else {
            let units: Vec<u16> = s.encode_utf16().collect();
            string_data.extend_from_slice(&(units.len() as u16).to_le_bytes());
            for u in units {
                string_data.extend_from_slice(&u.to_le_bytes());
            }
            string_data.extend_from_slice(&0u16.to_le_bytes());
        }
    }
    while string_data.len() % 4 != 0 {
        string_data.push(0);
    }

    let header_size: u16 = 28;
    let strings_start = header_size as u32 + (strings.len() as u32) * 4;
    let chunk_size = strings_start + string_data.len() as u32;
    let flags = if utf8 { FLAG_UTF8 } else { 0 };

    let mut buf = Vec::with_capacity(chunk_size as usize);
    buf.extend_from_slice(&AxmlChunkType::StringPool.to_u16().to_le_bytes());
    buf.extend_from_slice(&header_size.to_le_bytes());
    buf.extend_from_slice(&chunk_size.to_le_bytes());
    buf.extend_from_slice(&(strings.len() as u32).to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&flags.to_le_bytes());
    buf.extend_from_slice(&strings_start.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    for off in offsets {
        buf.extend_from_slice(&off.to_le_bytes());
    }
    buf.extend_from_slice(&string_data);
    buf
}

pub fn axml_start_element(name_idx: i32, attrs: &[(i32, i32, ResValueType, u32)]) -> Vec<u8> {
    let chunk_size = 36 + attrs.len() * 20;
    let mut buf = Vec::with_capacity(chunk_size);
    buf.extend_from_slice(&AxmlChunkType::StartElement.to_u16().to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(&(chunk_size as u32).to_le_bytes());
    buf.extend_from_slice(&1u32.to_le_bytes());
    buf.extend_from_slice(&(-1i32).to_le_bytes());
    buf.extend_from_slice(&(-1i32).to_le_bytes());
    buf.extend_from_slice(&name_idx.to_le_bytes());
    buf.extend_from_slice(&20u16.to_le_bytes());
    buf.extend_from_slice(&20u16.to_le_bytes());
    buf.extend_from_slice(&(attrs.len() as u16).to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());

    for &(a_ns, a_name, data_type, data) in attrs {
        let raw_val = if data_type == ResValueType::String {
            data as i32
        } else {
            -1
        };
        buf.extend_from_slice(&a_ns.to_le_bytes());
        buf.extend_from_slice(&a_name.to_le_bytes());
        buf.extend_from_slice(&raw_val.to_le_bytes());
        buf.extend_from_slice(&8u16.to_le_bytes());
        buf.push(0);
        buf.push(data_type.to_u8());
        buf.extend_from_slice(&data.to_le_bytes());
    }
    buf
}

pub fn axml_end_element(name_idx: i32) -> Vec<u8> {
    let mut buf = Vec::with_capacity(24);
    buf.extend_from_slice(&AxmlChunkType::EndElement.to_u16().to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(&24u32.to_le_bytes());
    buf.extend_from_slice(&1u32.to_le_bytes());
    buf.extend_from_slice(&(-1i32).to_le_bytes());
    buf.extend_from_slice(&(-1i32).to_le_bytes());
    buf.extend_from_slice(&name_idx.to_le_bytes());
    buf
}

pub fn wrap_axml_doc(body: Vec<u8>) -> Vec<u8> {
    let total = 8 + body.len() as u32;
    let mut doc = Vec::with_capacity(total as usize);
    doc.extend_from_slice(&AxmlChunkType::Xml.to_u16().to_le_bytes());
    doc.extend_from_slice(&8u16.to_le_bytes());
    doc.extend_from_slice(&total.to_le_bytes());
    doc.extend_from_slice(&body);
    doc
}

pub fn build_sample_manifest_axml(utf8: bool) -> Vec<u8> {
    let strings = [
        "manifest",
        "package",
        "com.nativeapk.demo",
        "versionCode",
        "versionName",
        "1.2.0",
        "uses-sdk",
        "minSdkVersion",
        "targetSdkVersion",
        "uses-permission",
        "name",
        "android.permission.INTERNET",
        "application",
        "label",
        "Demo Game",
        "activity",
        ".MainActivity",
        "intent-filter",
        "action",
        "android.intent.action.MAIN",
        "category",
        "android.intent.category.LAUNCHER",
    ];

    let mut body = build_axml_string_pool(&strings, utf8);
    body.extend(axml_start_element(
        0,
        &[
            (-1, 1, ResValueType::String, 2),
            (-1, 3, ResValueType::IntDec, 12),
            (-1, 4, ResValueType::String, 5),
        ],
    ));
    body.extend(axml_start_element(
        6,
        &[
            (-1, 7, ResValueType::IntDec, 24),
            (-1, 8, ResValueType::IntDec, 34),
        ],
    ));
    body.extend(axml_end_element(6));

    body.extend(axml_start_element(
        9,
        &[(-1, 10, ResValueType::String, 11)],
    ));
    body.extend(axml_end_element(9));

    body.extend(axml_start_element(
        12,
        &[(-1, 13, ResValueType::String, 14)],
    ));
    body.extend(axml_start_element(
        15,
        &[(-1, 10, ResValueType::String, 16)],
    ));
    body.extend(axml_start_element(17, &[]));
    body.extend(axml_start_element(
        18,
        &[(-1, 10, ResValueType::String, 19)],
    ));
    body.extend(axml_end_element(18));
    body.extend(axml_start_element(
        20,
        &[(-1, 10, ResValueType::String, 21)],
    ));
    body.extend(axml_end_element(20));
    body.extend(axml_end_element(17));
    body.extend(axml_end_element(15));
    body.extend(axml_end_element(12));
    body.extend(axml_end_element(0));

    wrap_axml_doc(body)
}
