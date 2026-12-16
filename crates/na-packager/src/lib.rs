//! Empacotador responsável por transformar um `.apk` em um executável nativo
//! (Windows `.exe` ou binário Linux) usando um trailer auto-contido (`NATVAPK1`).

pub mod error;
pub mod manifest;
pub mod trailer;

pub use error::PackError;
pub use manifest::{ManifestField, StubManifest};
pub use trailer::{
    pack_apk_to_executable, read_embedded_payload, sanitize_filename, EmbeddedPayload, PackResult,
    PackTargetOs, TRAILER_MAGIC, TRAILER_SIZE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackagerStage {
    StubTrailerV1,
}

/// Retorna o status atual do módulo para diagnóstico.
pub fn module_status() -> &'static str {
    match PackagerStage::StubTrailerV1 {
        PackagerStage::StubTrailerV1 => "active (Etapa 1: APK -> Native Stub EXE/ELF Packager)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;

    #[test]
    fn manifest_roundtrip_preserves_fields() {
        let m = StubManifest {
            app_name: "Demo Game".into(),
            package_name: "com.nativeapk.demo".into(),
            version_name: "1.2.0".into(),
            main_activity: "com.nativeapk.demo.MainActivity".into(),
            abis: "arm64-v8a, x86_64".into(),
            dex_count: 1,
            asset_count: 3,
            apk_size: 4096,
        };
        let encoded = m.encode();
        let decoded = StubManifest::decode(&encoded).unwrap();
        assert_eq!(m, decoded);
    }

    #[test]
    fn packs_and_reads_back_trailer_from_dummy_stub() {
        let tmp = std::env::temp_dir().join("nativeapk_pack_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let stub_path = tmp.join("dummy_stub.bin");
        fs::write(&stub_path, b"MZ_DUMMY_STUB_HEADER").unwrap();

        let apk_path = tmp.join("sample.apk");
        let manifest_axml = build_minimal_axml();
        {
            let mut f = File::create(&apk_path).unwrap();
            f.write_all(&build_test_zip(&manifest_axml)).unwrap();
        }

        let out_exe = tmp.join("Demo.exe");
        let res = pack_apk_to_executable(&apk_path, &stub_path, &out_exe).unwrap();
        assert_eq!(res.manifest.package_name, "com.test.app");

        let read_back = read_embedded_payload(&out_exe)
            .unwrap()
            .expect("trailer presente");
        assert_eq!(read_back.manifest.package_name, "com.test.app");
        assert_eq!(read_back.apk_len, fs::metadata(&apk_path).unwrap().len());

        let _ = fs::remove_dir_all(&tmp);
    }

    fn build_test_zip(manifest_axml: &[u8]) -> Vec<u8> {
        let name = b"AndroidManifest.xml";
        let crc = crc32(manifest_axml);
        let size = manifest_axml.len() as u32;
        let name_len = name.len() as u16;

        let mut out = Vec::new();
        out.extend_from_slice(&0x04034b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(manifest_axml);

        let cd_offset = out.len() as u32;
        out.extend_from_slice(&0x02014b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(name);

        let cd_size = (out.len() as u32) - cd_offset;
        out.extend_from_slice(&0x06054b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    fn build_minimal_axml() -> Vec<u8> {
        let strings = ["manifest", "package", "com.test.app"];
        let mut sdata = Vec::new();
        let mut offsets = Vec::new();
        for s in strings {
            offsets.push(sdata.len() as u32);
            sdata.push(s.len() as u8);
            sdata.push(s.len() as u8);
            sdata.extend_from_slice(s.as_bytes());
            sdata.push(0);
        }
        while sdata.len() % 4 != 0 {
            sdata.push(0);
        }
        let sp_start = 28u32 + (strings.len() as u32) * 4;
        let sp_size = sp_start + sdata.len() as u32;

        let mut body = Vec::new();
        body.extend_from_slice(&0x0001u16.to_le_bytes());
        body.extend_from_slice(&28u16.to_le_bytes());
        body.extend_from_slice(&sp_size.to_le_bytes());
        body.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&(1u32 << 8).to_le_bytes());
        body.extend_from_slice(&sp_start.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        for o in offsets {
            body.extend_from_slice(&o.to_le_bytes());
        }
        body.extend_from_slice(&sdata);

        body.extend_from_slice(&0x0102u16.to_le_bytes());
        body.extend_from_slice(&16u16.to_le_bytes());
        body.extend_from_slice(&56u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&(-1i32).to_le_bytes());
        body.extend_from_slice(&(-1i32).to_le_bytes());
        body.extend_from_slice(&0i32.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&(-1i32).to_le_bytes());
        body.extend_from_slice(&1i32.to_le_bytes());
        body.extend_from_slice(&2i32.to_le_bytes());
        body.extend_from_slice(&8u16.to_le_bytes());
        body.push(0);
        body.push(0x03);
        body.extend_from_slice(&2u32.to_le_bytes());

        body.extend_from_slice(&0x0103u16.to_le_bytes());
        body.extend_from_slice(&16u16.to_le_bytes());
        body.extend_from_slice(&24u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&(-1i32).to_le_bytes());
        body.extend_from_slice(&(-1i32).to_le_bytes());
        body.extend_from_slice(&0i32.to_le_bytes());

        let total = 8 + body.len() as u32;
        let mut doc = Vec::new();
        doc.extend_from_slice(&0x0003u16.to_le_bytes());
        doc.extend_from_slice(&8u16.to_le_bytes());
        doc.extend_from_slice(&total.to_le_bytes());
        doc.extend_from_slice(&body);
        doc
    }
}
