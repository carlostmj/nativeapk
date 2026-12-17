use std::collections::BTreeMap;
use std::borrow::Cow;
use std::io::{Cursor, Read, Seek};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::abi::AndroidAbi;
use crate::arsc::{resolve_resource_color, resolve_resource_string};
use crate::axml::{parse_axml_tree, AxmlElement};
use crate::axml::{parse_manifest, ManifestInfo};
use crate::error::ApkError;

/// Classificação tipada de cada entrada encontrada dentro do ZIP do `.apk`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApkEntryKind {
    Manifest,
    Dex(String),
    NativeLib { abi: AndroidAbi, lib_name: String },
    ResourcesArsc,
    Asset,
    Other,
}

impl ApkEntryKind {
    pub fn classify(name: &str, is_dir: bool) -> Self {
        if name == "AndroidManifest.xml" {
            Self::Manifest
        } else if is_top_level_dex(name) {
            Self::Dex(name.to_string())
        } else if let Some((abi, lib_name)) = parse_native_lib_path(name) {
            Self::NativeLib {
                abi: AndroidAbi::from_folder(abi),
                lib_name: lib_name.to_string(),
            }
        } else if name == "resources.arsc" {
            Self::ResourcesArsc
        } else if name.starts_with("assets/") && !is_dir {
            Self::Asset
        } else {
            Self::Other
        }
    }
}

/// Metadados completos extraídos de um arquivo APK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApkMetadata {
    pub file_size: u64,
    pub entry_count: usize,
    pub manifest: ManifestInfo,
    pub dex_files: Vec<String>,
    pub native_libs: BTreeMap<AndroidAbi, Vec<String>>,
    pub has_resources_arsc: bool,
    pub asset_count: usize,
}

/// Combines the base APK and native-library configuration splits from an APKM
/// into one runtime-readable APK. Split manifests/resources are intentionally
/// excluded; their package metadata remains in `base.apk`.
pub fn normalize_apkm_bytes(bytes: &[u8]) -> Result<Cow<'_, [u8]>, ApkError> {
    let mut outer = ZipArchive::new(Cursor::new(bytes))?;
    let Ok(mut base_entry) = outer.by_name("base.apk") else {
        return Ok(Cow::Borrowed(bytes));
    };
    let mut base = Vec::with_capacity(base_entry.size() as usize);
    base_entry.read_to_end(&mut base)?;
    drop(base_entry);

    let mut output = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(&mut output);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut copied = std::collections::HashSet::new();
    {
        let mut archive = ZipArchive::new(Cursor::new(base))?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index)?;
            let name = entry.name().to_owned();
            if entry.is_dir() {
                continue;
            }
            writer.start_file(&name, options)?;
            std::io::copy(&mut entry, &mut writer)?;
            copied.insert(name);
        }
    }

    for index in 0..outer.len() {
        let name = outer.file_names().nth(index).unwrap_or_default().to_owned();
        if !name.starts_with("split_config.") || !name.ends_with(".apk") {
            continue;
        }
        let mut split_bytes = Vec::new();
        outer.by_index(index)?.read_to_end(&mut split_bytes)?;
        let mut split = ZipArchive::new(Cursor::new(split_bytes))?;
        for split_index in 0..split.len() {
            let mut entry = split.by_index(split_index)?;
            let entry_name = entry.name().to_owned();
            if entry.is_dir() || !entry_name.starts_with("lib/") || !entry_name.ends_with(".so")
                || copied.contains(&entry_name)
            {
                continue;
            }
            writer.start_file(&entry_name, options)?;
            std::io::copy(&mut entry, &mut writer)?;
            copied.insert(entry_name);
        }
    }
    writer.finish()?;
    Ok(Cow::Owned(output.into_inner()))
}

impl ApkMetadata {
    pub fn abis(&self) -> Vec<&AndroidAbi> {
        self.native_libs.keys().collect()
    }

    pub fn display_name(&self) -> &str {
        self.manifest
            .app_label
            .as_deref()
            .filter(|s| !s.is_empty() && !s.starts_with('@'))
            .unwrap_or_else(|| {
                if self.manifest.package_name.is_empty() {
                    "NativeAPK App"
                } else {
                    self.manifest.package_name.as_str()
                }
            })
    }
}

/// Lê e inspeciona um arquivo `.apk` no disco.
pub fn inspect_apk_file(path: impl AsRef<Path>) -> Result<ApkMetadata, ApkError> {
    let bytes = std::fs::read(path)?;
    inspect_apk_bytes(&bytes)
}

/// Lê e inspeciona um `.apk` a partir de bytes em memória.
pub fn inspect_apk_bytes(bytes: &[u8]) -> Result<ApkMetadata, ApkError> {
    let normalized = normalize_apkm_bytes(bytes)?;
    inspect_normalized_apk_bytes(normalized.as_ref())
}

/// Inspects a regular APK that has already been normalized from any container.
pub fn inspect_normalized_apk_bytes(bytes: &[u8]) -> Result<ApkMetadata, ApkError> {
    inspect_apk_reader(Cursor::new(bytes), bytes.len() as u64)
}

fn inspect_apk_reader<R: Read + Seek>(reader: R, file_size: u64) -> Result<ApkMetadata, ApkError> {
    let mut archive = ZipArchive::new(reader)?;
    let entry_count = archive.len();

    let mut manifest_bytes: Option<Vec<u8>> = None;
    let mut arsc_bytes: Option<Vec<u8>> = None;
    let mut dex_files = Vec::new();
    let mut native_libs: BTreeMap<AndroidAbi, Vec<String>> = BTreeMap::new();
    let mut has_resources_arsc = false;
    let mut asset_count = 0usize;

    for idx in 0..entry_count {
        let mut entry = archive.by_index(idx)?;
        let kind = ApkEntryKind::classify(entry.name(), entry.is_dir());

        match kind {
            ApkEntryKind::Manifest => {
                let mut buf = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut buf)?;
                manifest_bytes = Some(buf);
            }
            ApkEntryKind::Dex(name) => dex_files.push(name),
            ApkEntryKind::NativeLib { abi, lib_name } => {
                native_libs.entry(abi).or_default().push(lib_name);
            }
            ApkEntryKind::ResourcesArsc => {
                has_resources_arsc = true;
                let mut buf = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut buf)?;
                arsc_bytes = Some(buf);
            }
            ApkEntryKind::Asset => asset_count += 1,
            ApkEntryKind::Other => {}
        }
    }

    dex_files.sort();
    for libs in native_libs.values_mut() {
        libs.sort();
    }

    let manifest_raw = manifest_bytes.ok_or(ApkError::MissingManifest)?;
    let mut manifest = parse_manifest(&manifest_raw)?;

    if let (Some(res_id), Some(arsc)) = (manifest.app_label_res_id, arsc_bytes.as_deref()) {
        if let Some(resolved_label) = resolve_resource_string(arsc, res_id) {
            manifest.app_label = Some(resolved_label);
        }
    }

    Ok(ApkMetadata {
        file_size,
        entry_count,
        manifest,
        dex_files,
        native_libs,
        has_resources_arsc,
        asset_count,
    })
}

/// Extrai os blobs brutos `classes*.dex` ordenados de um arquivo `.apk`.
pub fn read_apk_dex_blobs(path: impl AsRef<Path>) -> Result<Vec<(String, Vec<u8>)>, ApkError> {
    let bytes = std::fs::read(path)?;
    read_apk_dex_blobs_from_bytes(&bytes)
}

/// Extrai os blobs brutos `classes*.dex` de um `.apk` em memória.
pub fn read_apk_dex_blobs_from_bytes(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, ApkError> {
    let normalized = normalize_apkm_bytes(bytes)?;
    read_apk_dex_blobs_reader(Cursor::new(normalized.as_ref()))
}

fn read_apk_dex_blobs_reader<R: Read + Seek>(
    reader: R,
) -> Result<Vec<(String, Vec<u8>)>, ApkError> {
    let mut archive = ZipArchive::new(reader)?;
    let mut out = Vec::new();
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        let name = entry.name().to_string();
        if is_top_level_dex(&name) {
            let mut buf = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut buf)?;
            out.push((name, buf));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// Extrai bibliotecas nativas (`.so`) de um `.apk`, opcionalmente filtradas por `AndroidAbi`.
pub fn read_apk_native_libs(
    path: impl AsRef<Path>,
    filter_abi: Option<&AndroidAbi>,
) -> Result<Vec<(AndroidAbi, String, Vec<u8>)>, ApkError> {
    let bytes = std::fs::read(path)?;
    read_apk_native_libs_from_bytes(&bytes, filter_abi)
}

/// Extrai bibliotecas nativas (`.so`) de um `.apk` em memória.
pub fn read_apk_native_libs_from_bytes(
    bytes: &[u8],
    filter_abi: Option<&AndroidAbi>,
) -> Result<Vec<(AndroidAbi, String, Vec<u8>)>, ApkError> {
    let normalized = normalize_apkm_bytes(bytes)?;
    read_apk_native_libs_reader(Cursor::new(normalized.as_ref()), filter_abi)
}

fn read_apk_native_libs_reader<R: Read + Seek>(
    reader: R,
    filter_abi: Option<&AndroidAbi>,
) -> Result<Vec<(AndroidAbi, String, Vec<u8>)>, ApkError> {
    let mut archive = ZipArchive::new(reader)?;
    let mut out = Vec::new();

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        if let ApkEntryKind::NativeLib { abi, lib_name } =
            ApkEntryKind::classify(entry.name(), entry.is_dir())
        {
            if filter_abi.map(|f| f == &abi).unwrap_or(true) {
                let mut buf = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut buf)?;
                out.push((abi, lib_name, buf));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(out)
}

/// Extrai os arquivos dentro de `assets/` de um `.apk` (chave relativa sem prefixo `assets/`).
pub fn read_apk_assets(path: impl AsRef<Path>) -> Result<Vec<(String, Vec<u8>)>, ApkError> {
    let bytes = std::fs::read(path)?;
    read_apk_assets_from_bytes(&bytes)
}

/// Extrai os arquivos dentro de `assets/` de um `.apk` em memória.
pub fn read_apk_assets_from_bytes(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, ApkError> {
    let normalized = normalize_apkm_bytes(bytes)?;
    read_apk_assets_reader(Cursor::new(normalized.as_ref()))
}

/// Extrai uma representa\u00e7\u00e3o raster do \u00edcone declarado no manifesto.
/// Retorna os bytes originais PNG/WebP; recursos adaptativos XML usam uma imagem
/// raster de mesmo nome quando o APK tamb\u00e9m inclui fallback para vers\u00f5es antigas.
pub fn read_apk_icon_from_bytes(bytes: &[u8]) -> Result<Option<Vec<u8>>, ApkError> {
    let normalized = normalize_apkm_bytes(bytes)?;
    let mut archive = ZipArchive::new(Cursor::new(normalized.as_ref()))?;
    let mut manifest_bytes = None;
    let mut arsc_bytes = None;
    let mut names = Vec::with_capacity(archive.len());
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        let name = entry.name().to_string();
        if entry.is_dir() {
            continue;
        }
        if name == "AndroidManifest.xml" {
            let mut data = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut data)?;
            manifest_bytes = Some(data);
        } else if name == "resources.arsc" {
            let mut data = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut data)?;
            arsc_bytes = Some(data);
        } else {
            names.push(name);
        }
    }
    let Some(manifest_bytes) = manifest_bytes else {
        return Ok(None);
    };
    let manifest = parse_manifest(&manifest_bytes)?;
    let resolved_path = manifest.app_icon_res_id.and_then(|id| {
        arsc_bytes
            .as_deref()
            .and_then(|arsc| resolve_resource_string(arsc, id))
    });

    let mut candidates = Vec::new();
    if let Some(path) = resolved_path {
        let normalized = path.trim_start_matches('/');
        if is_raster_icon(normalized) {
            candidates.push(normalized.to_string());
        } else if normalized.starts_with("res/") && normalized.ends_with(".xml") {
            let xml = if let Ok(mut entry) = archive.by_name(normalized) {
                let mut xml = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut xml)?;
                Some(xml)
            } else {
                None
            };
            if let Some(xml) = xml {
                if let Some(png) =
                    render_android_vector_icon(&xml, &mut archive, arsc_bytes.as_deref())
                {
                    return Ok(Some(png));
                }
            }
        } else if let Some(base) = normalized
            .rsplit('/')
            .next()
            .and_then(|n| n.rsplit_once('.').map(|x| x.0))
        {
            candidates.extend(
                names
                    .iter()
                    .filter(|n| {
                        is_raster_icon(n)
                            && n.rsplit('/').next().is_some_and(|leaf| {
                                leaf.rsplit_once('.').is_some_and(|(stem, _)| stem == base)
                            })
                    })
                    .cloned(),
            );
        }
    }

    // AAPT commonly ships density-qualified fallbacks alongside adaptive XML.
    if candidates.is_empty() {
        for preferred in ["ic_launcher", "app_icon", "icon"] {
            candidates.extend(
                names
                    .iter()
                    .filter(|n| {
                        is_raster_icon(n)
                            && n.rsplit('/').next().is_some_and(|leaf| {
                                leaf.rsplit_once('.').is_some_and(|(stem, _)| {
                                    stem == preferred || stem == format!("{preferred}_round")
                                })
                            })
                    })
                    .cloned(),
            );
            if !candidates.is_empty() {
                break;
            }
        }
    }
    candidates.sort_by_key(|name| std::cmp::Reverse(name.len()));
    for candidate in candidates {
        if let Ok(mut entry) = archive.by_name(&candidate) {
            let mut data = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut data)?;
            return Ok(Some(data));
        }
    }
    Ok(None)
}

fn render_android_vector_icon(
    xml: &[u8],
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    arsc: Option<&[u8]>,
) -> Option<Vec<u8>> {
    let root = parse_axml_tree(xml).ok()?;
    let (vector, background) = if root.name == "vector" {
        (root, "#3657a6".to_string())
    } else {
        let background = root
            .children
            .iter()
            .find(|child| child.name == "background")
            .and_then(|child| child.attr("drawable"))
            .and_then(|value| {
                if let Some(color) = value.as_str() {
                    Some(color.to_string())
                } else {
                    let id = value.as_reference()?;
                    let raw = resolve_resource_color(arsc?, id)?;
                    Some(format!("#{:06x}", raw & 0x00ff_ffff))
                }
            })
            .unwrap_or_else(|| "#3657a6".into());
        let foreground = root
            .children
            .iter()
            .find(|child| child.name == "foreground")?;
        let id = foreground.attr("drawable")?.as_reference()?;
        let path = resolve_resource_string(arsc?, id)?;
        let mut entry = archive.by_name(path.trim_start_matches('/')).ok()?;
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes).ok()?;
        (parse_axml_tree(&bytes).ok()?, background)
    };
    if vector.name != "vector" {
        return None;
    }
    let viewport_w = vector.attr_str("viewportWidth").unwrap_or("108");
    let viewport_h = vector.attr_str("viewportHeight").unwrap_or("108");
    let mut paths = String::new();
    append_vector_paths(&vector, &mut paths);
    if paths.is_empty() {
        return None;
    }
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"256\" height=\"256\" viewBox=\"0 0 {viewport_w} {viewport_h}\"><rect width=\"100%\" height=\"100%\" rx=\"20\" fill=\"{}\"/>{paths}</svg>",
        escape_xml(&background)
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(256, 256)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().ok()
}

fn append_vector_paths(element: &AxmlElement, output: &mut String) {
    if element.name == "path" {
        if let Some(data) = element.attr_str("pathData") {
            let fill = element.attr_str("fillColor").unwrap_or("#ffffff");
            let stroke = element.attr_str("strokeColor");
            let stroke_width = element.attr_str("strokeWidth").unwrap_or("0");
            output.push_str(&format!(
                "<path d=\"{}\" fill=\"{}\"",
                escape_xml(data),
                escape_xml(fill)
            ));
            if let Some(stroke) = stroke {
                output.push_str(&format!(
                    " stroke=\"{}\" stroke-width=\"{}\"",
                    escape_xml(stroke),
                    escape_xml(stroke_width)
                ));
            }
            output.push_str("/>");
        }
    }
    for child in &element.children {
        append_vector_paths(child, output);
    }
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn is_raster_icon(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.starts_with("res/") && (path.ends_with(".png") || path.ends_with(".webp"))
}

fn read_apk_assets_reader<R: Read + Seek>(reader: R) -> Result<Vec<(String, Vec<u8>)>, ApkError> {
    let mut archive = ZipArchive::new(reader)?;
    let mut out = Vec::new();

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        if let Some(rel) = entry.name().strip_prefix("assets/").map(str::to_string) {
            if !entry.is_dir() && !rel.is_empty() {
                let mut buf = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut buf)?;
                out.push((rel, buf));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn is_top_level_dex(name: &str) -> bool {
    !name.contains('/') && name.starts_with("classes") && name.ends_with(".dex")
}

fn parse_native_lib_path(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix("lib/")?;
    let (abi, file) = rest.split_once('/')?;
    if !abi.is_empty() && file.ends_with(".so") && !file.contains('/') {
        Some((abi, file))
    } else {
        None
    }
}
