use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use na_apk::{inspect_normalized_apk_bytes, normalize_apkm_bytes};

use crate::error::PackError;
use crate::manifest::StubManifest;

pub const TRAILER_MAGIC: &[u8; 8] = b"NATVAPK1";
pub const TRAILER_SIZE: u64 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackTargetOs {
    WindowsPe,
    LinuxElf,
}

impl PackTargetOs {
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::WindowsPe
        } else {
            Self::LinuxElf
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::WindowsPe => ".exe",
            Self::LinuxElf => "",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PackResult {
    pub output_exe: PathBuf,
    pub target_os: PackTargetOs,
    pub manifest: StubManifest,
    pub total_output_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct EmbeddedPayload {
    pub manifest: StubManifest,
    pub apk_offset: u64,
    pub apk_len: u64,
}

/// Sugere um nome de arquivo seguro para o executável gerado a partir do APK.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "NativeAPKApp".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Gera um executável standalone combinando `stub_exe` + metadados + `.apk` + trailer `NATVAPK1`.
pub fn pack_apk_to_executable(
    apk_path: impl AsRef<Path>,
    stub_exe_path: impl AsRef<Path>,
    output_exe_path: impl AsRef<Path>,
) -> Result<PackResult, PackError> {
    let raw_bytes = fs::read(apk_path.as_ref())?;
    let apk_bytes = normalize_apkm_bytes(&raw_bytes)?;
    let meta = inspect_normalized_apk_bytes(apk_bytes.as_ref())?;
    let manifest = StubManifest::from_apk(&meta);
    let meta_bytes = manifest.encode();

    let out_path = output_exe_path.as_ref().to_path_buf();
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    fs::copy(stub_exe_path.as_ref(), &out_path)?;
    let mut out_file = fs::OpenOptions::new().append(true).open(&out_path)?;
    out_file.write_all(&meta_bytes)?;
    out_file.write_all(apk_bytes.as_ref())?;
    out_file.write_all(&(meta_bytes.len() as u64).to_le_bytes())?;
    out_file.write_all(&(apk_bytes.len() as u64).to_le_bytes())?;
    out_file.write_all(TRAILER_MAGIC)?;
    out_file.flush()?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&out_path)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&out_path, perms)?;
    }

    let total_output_bytes = fs::metadata(&out_path)?.len();
    Ok(PackResult {
        output_exe: out_path,
        target_os: PackTargetOs::current(),
        manifest,
        total_output_bytes,
    })
}

/// Lê o trailer `NATVAPK1` e os metadados embutidos ao final de um executável empacotado.
pub fn read_embedded_payload(exe_path: impl AsRef<Path>) -> Result<Option<EmbeddedPayload>, PackError> {
    let mut file = File::open(exe_path)?;
    let total_len = file.metadata()?.len();
    if total_len < TRAILER_SIZE {
        return Ok(None);
    }

    file.seek(SeekFrom::End(-(TRAILER_SIZE as i64)))?;
    let mut trailer = [0u8; 24];
    file.read_exact(&mut trailer)?;
    if &trailer[16..24] != TRAILER_MAGIC {
        return Ok(None);
    }

    let meta_len = u64::from_le_bytes(trailer[0..8].try_into().unwrap());
    let apk_len = u64::from_le_bytes(trailer[8..16].try_into().unwrap());
    let payload_total = meta_len
        .checked_add(apk_len)
        .and_then(|s| s.checked_add(TRAILER_SIZE))
        .ok_or_else(|| PackError::InvalidPayload("overflow no tamanho do trailer".into()))?;

    if payload_total > total_len {
        return Err(PackError::InvalidPayload(
            "tamanhos do trailer excedem o arquivo".into(),
        ));
    }

    let meta_offset = total_len - payload_total;
    let apk_offset = meta_offset + meta_len;

    file.seek(SeekFrom::Start(meta_offset))?;
    let mut meta_buf = vec![0u8; meta_len as usize];
    file.read_exact(&mut meta_buf)?;
    let manifest = StubManifest::decode(&meta_buf)?;

    Ok(Some(EmbeddedPayload {
        manifest,
        apk_offset,
        apk_len,
    }))
}
