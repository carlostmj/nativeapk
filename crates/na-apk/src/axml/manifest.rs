use crate::axml::parser::parse_axml_tree;
use crate::axml::types::{AxmlElement, AxmlError, AxmlValue};

/// Tags reconhecidas dentro de `AndroidManifest.xml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestTag {
    Manifest,
    UsesSdk,
    UsesPermission,
    Application,
    Activity,
    ActivityAlias,
    IntentFilter,
    Action,
    Category,
    Other,
}

impl ManifestTag {
    pub fn from_name(name: &str) -> Self {
        match name {
            "manifest" => Self::Manifest,
            "uses-sdk" => Self::UsesSdk,
            "uses-permission" | "uses-permission-sdk-23" => Self::UsesPermission,
            "application" => Self::Application,
            "activity" => Self::Activity,
            "activity-alias" => Self::ActivityAlias,
            "intent-filter" => Self::IntentFilter,
            "action" => Self::Action,
            "category" => Self::Category,
            _ => Self::Other,
        }
    }
}

/// Metadados estruturados extraídos de `AndroidManifest.xml`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ManifestInfo {
    pub package_name: String,
    pub version_name: Option<String>,
    pub version_code: Option<u32>,
    pub min_sdk: Option<u32>,
    pub target_sdk: Option<u32>,
    pub app_label: Option<String>,
    pub app_label_res_id: Option<u32>,
    pub app_icon: Option<String>,
    pub app_icon_res_id: Option<u32>,
    pub main_activity: Option<String>,
    pub permissions: Vec<String>,
    pub activities: Vec<String>,
}

pub fn parse_manifest(bytes: &[u8]) -> Result<ManifestInfo, AxmlError> {
    let root = parse_axml_tree(bytes)?;
    let mut info = ManifestInfo::default();

    if ManifestTag::from_name(&root.name) == ManifestTag::Manifest {
        if let Some(pkg) = root.attr_str("package") {
            info.package_name = pkg.to_string();
        }
        info.version_name = root.attr_str("versionName").map(str::to_string);
        info.version_code = root.attr("versionCode").and_then(AxmlValue::as_u32);
    }

    let pkg_name = info.package_name.clone();
    for child in &root.children {
        match ManifestTag::from_name(&child.name) {
            ManifestTag::UsesSdk => {
                info.min_sdk = child.attr("minSdkVersion").and_then(AxmlValue::as_u32);
                info.target_sdk = child.attr("targetSdkVersion").and_then(AxmlValue::as_u32);
            }
            ManifestTag::UsesPermission => {
                if let Some(perm) = child.attr_str("name") {
                    info.permissions.push(perm.to_string());
                }
            }
            ManifestTag::Application => {
                let label_val = child.attr("label");
                info.app_label = label_val.map(AxmlValue::format_display);
                info.app_label_res_id = label_val.and_then(AxmlValue::as_reference);
                info.app_icon = child.attr("icon").map(AxmlValue::format_display);
                info.app_icon_res_id = child.attr("icon").and_then(AxmlValue::as_reference);
                collect_activities(child, &pkg_name, &mut info);
            }
            _ => {}
        }
    }

    Ok(info)
}

fn resolve_activity_name(package_name: &str, raw: &str) -> String {
    if raw.starts_with('.') && !package_name.is_empty() {
        format!("{package_name}{raw}")
    } else if !raw.contains('.') && !package_name.is_empty() {
        format!("{package_name}.{raw}")
    } else {
        raw.to_string()
    }
}

fn collect_activities(app: &AxmlElement, package_name: &str, info: &mut ManifestInfo) {
    for child in &app.children {
        let tag = ManifestTag::from_name(&child.name);
        if matches!(tag, ManifestTag::Activity | ManifestTag::ActivityAlias) {
            let raw_name = match tag {
                ManifestTag::ActivityAlias => child
                    .attr_str("targetActivity")
                    .or_else(|| child.attr_str("name")),
                _ => child
                    .attr_str("name")
                    .or_else(|| child.attr_str("targetActivity")),
            };
            if let Some(raw) = raw_name {
                let resolved = resolve_activity_name(package_name, raw);
                info.activities.push(resolved.clone());
                if info.main_activity.is_none() && has_launcher_intent(child) {
                    info.main_activity = Some(resolved);
                }
            }
        }
    }
}

fn has_launcher_intent(activity: &AxmlElement) -> bool {
    for child in &activity.children {
        if ManifestTag::from_name(&child.name) != ManifestTag::IntentFilter {
            continue;
        }
        let mut has_main = false;
        let mut has_launcher = false;
        for item in &child.children {
            match ManifestTag::from_name(&item.name) {
                ManifestTag::Action
                    if item.attr_str("name") == Some("android.intent.action.MAIN") =>
                {
                    has_main = true;
                }
                ManifestTag::Category
                    if item.attr_str("name") == Some("android.intent.category.LAUNCHER")
                        || item.attr_str("name")
                            == Some("android.intent.category.LEANBACK_LAUNCHER") =>
                {
                    has_launcher = true;
                }
                _ => {}
            }
        }
        if has_main && has_launcher {
            return true;
        }
    }
    false
}
