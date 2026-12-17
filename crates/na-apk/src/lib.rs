//! Módulo responsável por abrir arquivos `.apk`, decodificar `AndroidManifest.xml` (AXML)
//! e mapear `classes*.dex`, recursos (`resources.arsc`) e bibliotecas nativas (`lib/<abi>/*.so`).

pub mod abi;
pub mod arsc;
pub mod axml;
pub mod error;
pub mod inspector;
pub mod string_pool;

pub use abi::AndroidAbi;
pub use arsc::{resolve_resource_color, resolve_resource_string, ResourceId};
pub use axml::{parse_manifest, AxmlError, ManifestInfo};
pub use error::ApkError;
pub use inspector::{
    inspect_apk_bytes, inspect_apk_file, read_apk_assets, read_apk_assets_from_bytes,
    read_apk_dex_blobs, read_apk_dex_blobs_from_bytes, read_apk_icon_from_bytes,
    read_apk_native_libs, read_apk_native_libs_from_bytes, ApkEntryKind, ApkMetadata,
};
pub use inspector::{normalize_apkm_bytes, inspect_normalized_apk_bytes};
pub use string_pool::ResChunkType;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApkStage {
    InspectorReady,
}

/// Retorna o status atual do módulo para diagnóstico.
pub fn module_status() -> &'static str {
    match ApkStage::InspectorReady {
        ApkStage::InspectorReady => "active (Etapa 1: ZIP + AXML + ARSC + ABI detector)",
    }
}

#[cfg(test)]
mod tests {
    use super::axml::test_helpers::{build_axml_string_pool, build_sample_manifest_axml};
    use super::axml::ResValueType;
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn build_sample_apk_bytes() -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default();

            zip.start_file("AndroidManifest.xml", opts).unwrap();
            zip.write_all(&build_sample_manifest_axml(true)).unwrap();

            zip.start_file("classes.dex", opts).unwrap();
            zip.write_all(b"dex\n035\0").unwrap();

            zip.start_file("lib/x86_64/libgame.so", opts).unwrap();
            zip.write_all(b"\x7fELF").unwrap();

            zip.start_file("lib/arm64-v8a/libgame.so", opts).unwrap();
            zip.write_all(b"\x7fELF").unwrap();

            zip.start_file("assets/config.json", opts).unwrap();
            zip.write_all(b"{}").unwrap();

            zip.finish().unwrap();
        }
        cursor.into_inner()
    }

    fn build_sample_arsc(label: &str) -> Vec<u8> {
        let global_pool = build_axml_string_pool(&[label], true);

        // ResTable_type chunk (type_id = 0x11, entry_id = 0)
        let entry_offset = 0u32;
        let mut entry = Vec::new();
        entry.extend_from_slice(&8u16.to_le_bytes()); // ResTable_entry.size
        entry.extend_from_slice(&0u16.to_le_bytes()); // flags
        entry.extend_from_slice(&0u32.to_le_bytes()); // key
        entry.extend_from_slice(&8u16.to_le_bytes()); // Res_value.size
        entry.push(0); // res0
        entry.push(ResValueType::String.to_u8());
        entry.extend_from_slice(&0u32.to_le_bytes()); // string pool index 0

        let type_hs: u16 = 84;
        let entries_start = type_hs as u32 + 4;
        let type_size = entries_start + entry.len() as u32;
        let mut type_chunk = vec![0u8; type_hs as usize];
        type_chunk[0..2].copy_from_slice(&ResChunkType::TableType.to_u16().to_le_bytes());
        type_chunk[2..4].copy_from_slice(&type_hs.to_le_bytes());
        type_chunk[4..8].copy_from_slice(&type_size.to_le_bytes());
        type_chunk[8] = 0x11; // type_id
        type_chunk[9] = 0; // flags
        type_chunk[12..16].copy_from_slice(&1u32.to_le_bytes()); // entryCount
        type_chunk[16..20].copy_from_slice(&entries_start.to_le_bytes());
        type_chunk.extend_from_slice(&entry_offset.to_le_bytes());
        type_chunk.extend_from_slice(&entry);

        let pkg_hs: u16 = 288;
        let pkg_size = pkg_hs as u32 + type_chunk.len() as u32;
        let mut pkg_chunk = vec![0u8; pkg_hs as usize];
        pkg_chunk[0..2].copy_from_slice(&ResChunkType::TablePackage.to_u16().to_le_bytes());
        pkg_chunk[2..4].copy_from_slice(&pkg_hs.to_le_bytes());
        pkg_chunk[4..8].copy_from_slice(&pkg_size.to_le_bytes());
        pkg_chunk[8..12].copy_from_slice(&0x7Fu32.to_le_bytes());
        pkg_chunk.extend_from_slice(&type_chunk);

        let table_hs: u16 = 12;
        let table_size = table_hs as u32 + global_pool.len() as u32 + pkg_chunk.len() as u32;
        let mut arsc = Vec::with_capacity(table_size as usize);
        arsc.extend_from_slice(&ResChunkType::Table.to_u16().to_le_bytes());
        arsc.extend_from_slice(&table_hs.to_le_bytes());
        arsc.extend_from_slice(&table_size.to_le_bytes());
        arsc.extend_from_slice(&1u32.to_le_bytes()); // packageCount
        arsc.extend_from_slice(&global_pool);
        arsc.extend_from_slice(&pkg_chunk);
        arsc
    }

    #[test]
    fn inspects_synthetic_apk() {
        let bytes = build_sample_apk_bytes();
        let meta = inspect_apk_bytes(&bytes).expect("APK sintético válido");
        assert_eq!(meta.manifest.package_name, "com.nativeapk.demo");
        assert_eq!(meta.display_name(), "Demo Game");
        assert_eq!(meta.dex_files, vec!["classes.dex"]);
        assert_eq!(
            meta.abis(),
            vec![&AndroidAbi::Arm64V8a, &AndroidAbi::X86_64]
        );
        assert_eq!(meta.asset_count, 1);
    }

    #[test]
    fn resolves_string_from_resources_arsc() {
        let arsc = build_sample_arsc("Calculator");
        let resolved = resolve_resource_string(&arsc, 0x7F11_0000);
        assert_eq!(resolved.as_deref(), Some("Calculator"));
    }
}
