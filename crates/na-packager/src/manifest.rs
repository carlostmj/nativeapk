use na_apk::{AndroidAbi, ApkMetadata};

use crate::error::PackError;

/// Campos serializados no trailer de metadados do executável empacotado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestField {
    AppName,
    PackageName,
    VersionName,
    MainActivity,
    Abis,
    DexCount,
    AssetCount,
    ApkSize,
}

impl ManifestField {
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "app_name" => Some(Self::AppName),
            "package_name" => Some(Self::PackageName),
            "version_name" => Some(Self::VersionName),
            "main_activity" => Some(Self::MainActivity),
            "abis" => Some(Self::Abis),
            "dex_count" => Some(Self::DexCount),
            "asset_count" => Some(Self::AssetCount),
            "apk_size" => Some(Self::ApkSize),
            _ => None,
        }
    }

    pub const fn as_key(self) -> &'static str {
        match self {
            Self::AppName => "app_name",
            Self::PackageName => "package_name",
            Self::VersionName => "version_name",
            Self::MainActivity => "main_activity",
            Self::Abis => "abis",
            Self::DexCount => "dex_count",
            Self::AssetCount => "asset_count",
            Self::ApkSize => "apk_size",
        }
    }
}

/// Metadados resumidos gravados no trailer do executável gerado.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StubManifest {
    pub app_name: String,
    pub package_name: String,
    pub version_name: String,
    pub main_activity: String,
    pub abis: String,
    pub dex_count: usize,
    pub asset_count: usize,
    pub apk_size: u64,
}

impl StubManifest {
    pub fn from_apk(meta: &ApkMetadata) -> Self {
        let abis = if meta.abis().is_empty() {
            "none (Java/Kotlin puro)".to_string()
        } else {
            meta.abis()
                .iter()
                .map(|a| AndroidAbi::as_str(a))
                .collect::<Vec<_>>()
                .join(", ")
        };

        Self {
            app_name: sanitize_line(meta.display_name()),
            package_name: sanitize_line(&meta.manifest.package_name),
            version_name: sanitize_line(meta.manifest.version_name.as_deref().unwrap_or("0.0.0")),
            main_activity: sanitize_line(
                meta.manifest
                    .main_activity
                    .as_deref()
                    .unwrap_or("<não declarada>"),
            ),
            abis,
            dex_count: meta.dex_files.len(),
            asset_count: meta.asset_count,
            apk_size: meta.file_size,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        format!(
            "{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n",
            ManifestField::AppName.as_key(),
            self.app_name,
            ManifestField::PackageName.as_key(),
            self.package_name,
            ManifestField::VersionName.as_key(),
            self.version_name,
            ManifestField::MainActivity.as_key(),
            self.main_activity,
            ManifestField::Abis.as_key(),
            self.abis,
            ManifestField::DexCount.as_key(),
            self.dex_count,
            ManifestField::AssetCount.as_key(),
            self.asset_count,
            ManifestField::ApkSize.as_key(),
            self.apk_size
        )
        .into_bytes()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, PackError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| PackError::InvalidPayload("metadados não são UTF-8 válido".into()))?;
        let mut out = Self::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let Some(field) = ManifestField::from_key(k) else {
                continue;
            };
            match field {
                ManifestField::AppName => out.app_name = v.to_string(),
                ManifestField::PackageName => out.package_name = v.to_string(),
                ManifestField::VersionName => out.version_name = v.to_string(),
                ManifestField::MainActivity => out.main_activity = v.to_string(),
                ManifestField::Abis => out.abis = v.to_string(),
                ManifestField::DexCount => out.dex_count = v.parse().unwrap_or(0),
                ManifestField::AssetCount => out.asset_count = v.parse().unwrap_or(0),
                ManifestField::ApkSize => out.apk_size = v.parse().unwrap_or(0),
            }
        }
        if out.package_name.is_empty() && out.app_name.is_empty() {
            return Err(PackError::InvalidPayload("metadados vazios".into()));
        }
        Ok(out)
    }
}

fn sanitize_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}
