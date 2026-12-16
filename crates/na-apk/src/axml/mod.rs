//! Decodificador modular de Android Binary XML (`AXML`).

pub mod manifest;
pub mod parser;
pub mod types;

#[cfg(test)]
pub(crate) mod test_helpers;

pub use manifest::{parse_manifest, ManifestInfo, ManifestTag};
pub use parser::parse_axml_tree;
pub use types::{
    AxmlAttribute, AxmlChunkType, AxmlElement, AxmlError, AxmlValue, ResValueType,
};

#[cfg(test)]
mod tests {
    use super::test_helpers::build_sample_manifest_axml;
    use super::*;

    #[test]
    fn parses_utf8_and_utf16_manifest_axml() {
        for utf8 in [true, false] {
            let bytes = build_sample_manifest_axml(utf8);
            let info = parse_manifest(&bytes).expect("manifest AXML válido");
            assert_eq!(info.package_name, "com.nativeapk.demo");
            assert_eq!(info.version_code, Some(12));
            assert_eq!(info.version_name.as_deref(), Some("1.2.0"));
            assert_eq!(info.min_sdk, Some(24));
            assert_eq!(info.target_sdk, Some(34));
            assert_eq!(info.app_label.as_deref(), Some("Demo Game"));
            assert_eq!(info.permissions, vec!["android.permission.INTERNET"]);
            assert_eq!(
                info.main_activity.as_deref(),
                Some("com.nativeapk.demo.MainActivity")
            );
        }
    }
}
