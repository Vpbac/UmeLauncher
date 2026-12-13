use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionManifest {
    pub id: String,
    #[serde(rename = "mainClass")]
    pub main_class: String,
    #[serde(rename = "minecraftArguments")]
    pub minecraft_arguments: Option<String>,
    pub arguments: Option<ArgumentsSection>,
    #[serde(rename = "assetIndex")]
    pub asset_index: Option<AssetIndexInfo>,
    pub assets: Option<String>,
    pub downloads: Option<VersionDownloads>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(rename = "javaVersion")]
    pub java_version: Option<JavaVersionRequirement>,
    #[serde(rename = "inheritsFrom")]
    pub inherits_from: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaVersionRequirement {
    #[serde(rename = "majorVersion")]
    pub major_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetIndexInfo {
    pub id: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionDownloads {
    pub client: Option<DownloadArtifact>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadArtifact {
    pub path: Option<String>,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ArgumentsSection {
    #[serde(default)]
    pub game: Vec<ArgumentItem>,
    #[serde(default)]
    pub jvm: Vec<ArgumentItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ArgumentItem {
    Simple(String),
    Conditional {
        #[serde(default)]
        rules: Vec<Rule>,
        value: StringOrVec,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StringOrVec {
    Single(String),
    Multiple(Vec<String>),
}

impl StringOrVec {
    pub fn into_vec(self) -> Vec<String> {
        match self {
            StringOrVec::Single(s) => vec![s],
            StringOrVec::Multiple(v) => v,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    pub action: String,
    pub os: Option<OsRule>,
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OsRule {
    pub name: Option<String>,
    pub arch: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Library {
    pub name: String,
    pub downloads: Option<LibraryDownloads>,
    pub url: Option<String>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    pub natives: Option<HashMap<String, String>>,
    pub extract: Option<ExtractRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryDownloads {
    pub artifact: Option<DownloadArtifact>,
    pub classifiers: Option<HashMap<String, DownloadArtifact>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractRule {
    #[serde(default)]
    pub exclude: Vec<String>,
}

/// Asset index JSON (`assets/indexes/<id>.json`).
#[derive(Debug, Clone, Deserialize)]
pub struct AssetIndexFile {
    pub objects: HashMap<String, AssetObject>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

/// Returns the Mojang OS identifier for the current platform.
pub fn current_mojang_os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

/// Returns the Mojang arch identifier for the current platform.
pub fn current_mojang_arch() -> &'static str {
    if cfg!(target_arch = "x86") {
        "x86"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    }
}

/// Returns true if a native artifact path/name matches the host OS and CPU architecture.
/// In MC 1.19+, Mojang includes `natives-windows`, `natives-windows-x86`, and `natives-windows-arm64`
/// all with `os.name == "windows"` and NO `os.arch` rule, so we must filter by classifier arch
/// to prevent 32-bit x86 or ARM64 DLLs from overwriting 64-bit x64 DLLs.
pub fn is_native_matching_host_arch(name_or_path: &str) -> bool {
    is_native_matching_arch(name_or_path, current_mojang_os(), current_mojang_arch())
}

pub fn is_native_matching_arch(name_or_path: &str, os_name: &str, os_arch: &str) -> bool {
    let lower = name_or_path.to_lowercase();
    let Some(idx) = lower.find("natives-") else {
        return true; // Not a native artifact
    };
    let tail = &lower[idx + "natives-".len()..];
    // Trim extension (`.jar`) or trailing path components
    let classifier = tail
        .split(['.', '/', '\\'])
        .next()
        .unwrap_or(tail);

    // Check OS match
    let os_ok = match os_name {
        "windows" => classifier.starts_with("windows"),
        "osx" => classifier.starts_with("macos") || classifier.starts_with("osx"),
        "linux" => classifier.starts_with("linux"),
        _ => true,
    };
    if !os_ok {
        return false;
    }

    // Check arch suffix
    let is_x86 = classifier.ends_with("-x86") || classifier.ends_with("-32");
    let is_arm64 = classifier.ends_with("-arm64") || classifier.ends_with("-aarch64");
    let is_arm32 = classifier.ends_with("-arm32");

    match os_arch {
        "x64" => !is_x86 && !is_arm64 && !is_arm32,
        "x86" => is_x86,
        "arm64" => is_arm64,
        _ => !is_x86 && !is_arm64 && !is_arm32,
    }
}

/// Evaluates a Mojang rule list against the current OS/arch and feature set.
pub fn evaluate_rules(rules: &[Rule]) -> bool {
    evaluate_rules_for(
        rules,
        current_mojang_os(),
        current_mojang_arch(),
        &HashMap::new(),
    )
}

pub fn evaluate_rules_for(
    rules: &[Rule],
    os_name: &str,
    os_arch: &str,
    active_features: &HashMap<String, bool>,
) -> bool {
    if rules.is_empty() {
        return true;
    }

    let mut allowed = false;
    for rule in rules {
        let mut matches = true;

        if let Some(ref os) = rule.os {
            if let Some(ref name) = os.name {
                if name != os_name {
                    matches = false;
                }
            }
            if let Some(ref arch) = os.arch {
                // Mojang uses "x86" for 32-bit, "x64"/"amd64" for 64-bit
                let arch_matches = arch == os_arch
                    || (arch == "amd64" && os_arch == "x64")
                    || (arch == "x86_64" && os_arch == "x64");
                if !arch_matches {
                    matches = false;
                }
            }
        }

        if let Some(ref features) = rule.features {
            for (feat_key, required_val) in features {
                let actual = active_features.get(feat_key).copied().unwrap_or(false);
                if actual != *required_val {
                    matches = false;
                    break;
                }
            }
        }

        if matches {
            allowed = rule.action == "allow";
        }
    }

    allowed
}

/// Converts a Maven coordinate `group:artifact:version[:classifier][@ext]` into a relative repository path.
pub fn maven_coord_to_path(coord: &str) -> Option<String> {
    let trimmed = coord.trim().trim_start_matches('[').trim_end_matches(']');
    let (base_coord, ext) = match trimmed.split_once('@') {
        Some((c, e)) if !e.is_empty() => (c, e),
        _ => (trimmed, "jar"),
    };

    let parts: Vec<&str> = base_coord.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group_path = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts.get(3).copied();

    let filename = match classifier {
        Some(cls) if !cls.is_empty() => format!("{}-{}-{}.{}", artifact, version, cls, ext),
        _ => format!("{}-{}.{}", artifact, version, ext),
    };

    Some(format!("{}/{}/{}/{}", group_path, artifact, version, filename))
}

/// Extracts `group:artifact[:classifier]` key for library deduplication (so loader overrides win).
pub fn library_dedup_key(coord: &str) -> String {
    let base = coord.split('@').next().unwrap_or(coord);
    let parts: Vec<&str> = base.split(':').collect();
    if parts.len() >= 4 {
        format!("{}:{}:{}", parts[0], parts[1], parts[3])
    } else if parts.len() >= 2 {
        format!("{}:{}", parts[0], parts[1])
    } else {
        coord.to_string()
    }
}

/// Resolves a library's downloadable `(relative_path, url, sha1)` if it has a main artifact.
/// Note: `url` may be empty for installer-generated/bundled Forge libraries that already exist on disk.
pub fn resolve_library_artifact(lib: &Library) -> Option<(String, String, Option<String>)> {
    if let Some(ref downloads) = lib.downloads {
        if let Some(ref artifact) = downloads.artifact {
            let rel_path = artifact
                .path
                .clone()
                .or_else(|| maven_coord_to_path(&lib.name))?;
            return Some((rel_path, artifact.url.clone(), artifact.sha1.clone()));
        }
    }

    // Fabric / Quilt / Forge / third-party Maven libraries often specify `name` + `url` without `downloads`
    let rel_path = maven_coord_to_path(&lib.name)?;
    let base_url = lib
        .url
        .as_deref()
        .unwrap_or("https://libraries.minecraft.net/");
    let base = base_url.trim_end_matches('/');
    let full_url = format!("{}/{}", base, rel_path);
    Some((rel_path, full_url, None))
}

/// Resolves a legacy native classifier artifact for the current OS if present.
pub fn resolve_library_native(lib: &Library) -> Option<(String, String, Option<String>)> {
    let os_key = current_mojang_os();
    let natives_map = lib.natives.as_ref()?;
    let raw_classifier = natives_map.get(os_key)?;
    let arch_bits = if cfg!(target_pointer_width = "64") {
        "64"
    } else {
        "32"
    };
    let classifier = raw_classifier.replace("${arch}", arch_bits);

    let classifiers = lib.downloads.as_ref()?.classifiers.as_ref()?;
    let artifact = classifiers.get(&classifier)?;
    let rel_path = artifact
        .path
        .clone()
        .or_else(|| maven_coord_to_path(&format!("{}:{}", lib.name, classifier)))?;
    Some((rel_path, artifact.url.clone(), artifact.sha1.clone()))
}

/// Merges a Fabric/Quilt/Forge/NeoForge child profile manifest onto a base Vanilla manifest.
pub fn merge_loader_manifest(base: &mut VersionManifest, loader_profile: VersionManifest) {
    if !loader_profile.id.is_empty() {
        base.id = loader_profile.id;
    }
    if !loader_profile.main_class.is_empty() {
        base.main_class = loader_profile.main_class;
    }

    // Prepend loader libraries so deduplication favors loader versions over older Vanilla versions
    let mut combined_libs = loader_profile.libraries;
    combined_libs.append(&mut base.libraries);
    base.libraries = combined_libs;

    if let Some(loader_args) = loader_profile.arguments {
        let base_args = base.arguments.get_or_insert_with(ArgumentsSection::default);
        base_args.jvm.extend(loader_args.jvm);
        base_args.game.extend(loader_args.game);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_evaluate_rules_windows() {
        let rules = vec![Rule {
            action: "allow".to_string(),
            os: Some(OsRule {
                name: Some("windows".to_string()),
                arch: None,
                version: None,
            }),
            features: None,
        }];
        assert!(evaluate_rules_for(&rules, "windows", "x64", &HashMap::new()));
        assert!(!evaluate_rules_for(&rules, "linux", "x64", &HashMap::new()));

        let disallow_osx = vec![
            Rule {
                action: "allow".to_string(),
                os: None,
                features: None,
            },
            Rule {
                action: "disallow".to_string(),
                os: Some(OsRule {
                    name: Some("osx".to_string()),
                    arch: None,
                    version: None,
                }),
                features: None,
            },
        ];
        assert!(evaluate_rules_for(
            &disallow_osx,
            "windows",
            "x64",
            &HashMap::new()
        ));
        assert!(!evaluate_rules_for(
            &disallow_osx,
            "osx",
            "x64",
            &HashMap::new()
        ));
    }

    #[test]
    fn test_evaluate_rules_features() {
        let mut demo_feat = HashMap::new();
        demo_feat.insert("is_demo_user".to_string(), true);
        let rules = vec![Rule {
            action: "allow".to_string(),
            os: None,
            features: Some(demo_feat),
        }];
        assert!(!evaluate_rules_for(&rules, "windows", "x64", &HashMap::new()));
    }

    #[test]
    fn test_native_arch_filtering() {
        // On Windows x64: accept natives-windows, reject x86 and arm64
        assert!(is_native_matching_arch(
            "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows.jar",
            "windows",
            "x64"
        ));
        assert!(!is_native_matching_arch(
            "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows-x86.jar",
            "windows",
            "x64"
        ));
        assert!(!is_native_matching_arch(
            "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows-arm64.jar",
            "windows",
            "x64"
        ));
        assert!(!is_native_matching_arch(
            "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-linux.jar",
            "windows",
            "x64"
        ));
        // Non-native library always passes
        assert!(is_native_matching_arch(
            "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1.jar",
            "windows",
            "x64"
        ));
    }

    #[test]
    fn test_maven_coord_to_path() {
        assert_eq!(
            maven_coord_to_path("net.fabricmc:fabric-loader:0.16.9"),
            Some("net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar".to_string())
        );
        assert_eq!(
            maven_coord_to_path("org.lwjgl:lwjgl:3.3.3:natives-windows"),
            Some("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar".to_string())
        );
        assert_eq!(
            maven_coord_to_path("[net.minecraft:client:1.20.1-20230612.114412:mappings@txt]"),
            Some(
                "net/minecraft/client/1.20.1-20230612.114412/client-1.20.1-20230612.114412-mappings.txt"
                    .to_string()
            )
        );
    }
}
