use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use anyhow::{bail, Context, Result};
use zip::ZipArchive;

use crate::models::InstalledMod;
use crate::storage::Storage;

/// Validates that `filename` is a single normal path component with no directory traversal.
pub fn validate_mod_filename(filename: &str) -> Result<&str> {
    let trimmed = filename.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        bail!("Invalid mod filename");
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        bail!("Mod filename must not contain path separators: {}", trimmed);
    }
    let path = Path::new(trimmed);
    let mut comps = path.components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(trimmed),
        _ => bail!("Invalid mod filename: {}", trimmed),
    }
}

/// Ensures `target` resolves strictly inside `mods_dir`.
fn ensure_inside_mods_dir(mods_dir: &Path, target: &Path) -> Result<()> {
    let canonical_mods = fs::canonicalize(mods_dir)
        .with_context(|| format!("Failed to resolve mods directory: {}", mods_dir.display()))?;
    let canonical_target = fs::canonicalize(target)
        .with_context(|| format!("Mod file not found: {}", target.display()))?;

    if !canonical_target.starts_with(&canonical_mods) || canonical_target == canonical_mods {
        bail!(
            "Refusing to access path outside mods directory: {}",
            target.display()
        );
    }
    Ok(())
}

/// Lists all `.jar` and `.jar.disabled` mods in an instance's `mods/` directory.
pub fn list_instance_mods(storage: &Storage, instance_id: &str) -> Result<Vec<InstalledMod>> {
    let instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;

    let mods_dir = PathBuf::from(&instance.game_dir).join("mods");
    if !mods_dir.exists() {
        return Ok(Vec::new());
    }

    let mut mods = Vec::new();
    let entries = fs::read_dir(&mods_dir)
        .with_context(|| format!("Failed to read mods directory: {}", mods_dir.display()))?;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = fname.to_ascii_lowercase();
        if !lower.ends_with(".jar") && !lower.ends_with(".jar.disabled") {
            continue;
        }
        if let Ok(info) = inspect_mod_file(&path) {
            mods.push(info);
        }
    }

    mods.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(mods)
}

/// Enables or disables a mod by renaming between `.jar` and `.jar.disabled`.
pub fn toggle_instance_mod(
    storage: &Storage,
    instance_id: &str,
    filename: &str,
    enabled: bool,
) -> Result<InstalledMod> {
    let safe_name = validate_mod_filename(filename)?;
    let instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;

    let mods_dir = PathBuf::from(&instance.game_dir).join("mods");
    let current_path = mods_dir.join(safe_name);
    ensure_inside_mods_dir(&mods_dir, &current_path)?;

    let target_name = if enabled {
        if let Some(stripped) = safe_name.strip_suffix(".disabled") {
            stripped.to_string()
        } else if safe_name.to_ascii_lowercase().ends_with(".jar") {
            safe_name.to_string()
        } else {
            bail!("Unsupported mod file extension: {}", safe_name);
        }
    } else if safe_name.to_ascii_lowercase().ends_with(".jar.disabled") {
        safe_name.to_string()
    } else if safe_name.to_ascii_lowercase().ends_with(".jar") {
        format!("{}.disabled", safe_name)
    } else {
        bail!("Unsupported mod file extension: {}", safe_name);
    };

    let target_path = mods_dir.join(&target_name);
    if current_path != target_path {
        if target_path.exists() {
            bail!(
                "Cannot toggle mod: target file '{}' already exists",
                target_name
            );
        }
        fs::rename(&current_path, &target_path).with_context(|| {
            format!(
                "Failed to rename '{}' to '{}'",
                current_path.display(),
                target_path.display()
            )
        })?;
    }

    inspect_mod_file(&target_path)
}

/// Safely deletes a mod file after verifying it lives inside `<instance.game_dir>/mods/`.
pub fn remove_instance_mod(storage: &Storage, instance_id: &str, filename: &str) -> Result<()> {
    let safe_name = validate_mod_filename(filename)?;
    let instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;

    let mods_dir = PathBuf::from(&instance.game_dir).join("mods");
    let target_path = mods_dir.join(safe_name);
    ensure_inside_mods_dir(&mods_dir, &target_path)?;

    fs::remove_file(&target_path)
        .with_context(|| format!("Failed to remove mod file: {}", target_path.display()))?;
    Ok(())
}

/// Inspects a `.jar` or `.jar.disabled` mod file to extract metadata.
pub fn inspect_mod_file(path: &Path) -> Result<InstalledMod> {
    let metadata = fs::metadata(path)
        .with_context(|| format!("Failed to read metadata for {}", path.display()))?;
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown.jar")
        .to_string();

    let enabled = !filename.to_ascii_lowercase().ends_with(".disabled");
    let fallback_name = filename
        .trim_end_matches(".disabled")
        .trim_end_matches(".jar")
        .to_string();

    let mut name = fallback_name;
    let mut mod_id: Option<String> = None;
    let mut version: Option<String> = None;

    if let Ok(file) = File::open(path) {
        if let Ok(mut archive) = ZipArchive::new(file) {
            if let Some(parsed) = parse_fabric_mod_json(&mut archive)
                .or_else(|| parse_quilt_mod_json(&mut archive))
                .or_else(|| parse_forge_mods_toml(&mut archive))
            {
                if let Some(n) = parsed.name {
                    if !n.trim().is_empty() {
                        name = n.trim().to_string();
                    }
                }
                mod_id = parsed.mod_id;
                version = parsed.version;
            }
        }
    }

    Ok(InstalledMod {
        filename,
        name,
        enabled,
        size_bytes: metadata.len(),
        path: path.to_string_lossy().to_string(),
        mod_id,
        version,
    })
}

struct ParsedJarMetadata {
    name: Option<String>,
    mod_id: Option<String>,
    version: Option<String>,
}

fn read_zip_text(archive: &mut ZipArchive<File>, entry_name: &str) -> Option<String> {
    let mut entry = archive.by_name(entry_name).ok()?;
    let mut content = String::new();
    entry.read_to_string(&mut content).ok()?;
    Some(content)
}

fn parse_fabric_mod_json(archive: &mut ZipArchive<File>) -> Option<ParsedJarMetadata> {
    let raw = read_zip_text(archive, "fabric.mod.json")?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let mod_id = val.get("id").and_then(|v| v.as_str()).map(str::to_string);
    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| mod_id.clone());
    let version = val
        .get("version")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    Some(ParsedJarMetadata {
        name,
        mod_id,
        version,
    })
}

fn parse_quilt_mod_json(archive: &mut ZipArchive<File>) -> Option<ParsedJarMetadata> {
    let raw = read_zip_text(archive, "quilt.mod.json")?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let loader = val.get("quilt_loader")?;
    let mod_id = loader
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let name = loader
        .get("metadata")
        .and_then(|m| m.get("name"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| mod_id.clone());
    let version = loader
        .get("version")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    Some(ParsedJarMetadata {
        name,
        mod_id,
        version,
    })
}

fn parse_forge_mods_toml(archive: &mut ZipArchive<File>) -> Option<ParsedJarMetadata> {
    let raw = read_zip_text(archive, "META-INF/neoforge.mods.toml")
        .or_else(|| read_zip_text(archive, "META-INF/mods.toml"))?;

    let mut in_mods_section = false;
    let mut mod_id: Option<String> = None;
    let mut display_name: Option<String> = None;
    let mut version: Option<String> = None;

    for raw_line in raw.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("[[") && line.ends_with("]]") {
            let section = line.trim_start_matches('[').trim_end_matches(']').trim();
            if section == "mods" {
                if in_mods_section && (mod_id.is_some() || display_name.is_some()) {
                    // Already parsed the first [[mods]] block
                    break;
                }
                in_mods_section = true;
            } else if in_mods_section {
                break;
            }
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if in_mods_section {
                break;
            }
            continue;
        }

        if in_mods_section {
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                let val = unquote_toml_value(value.trim());
                match key {
                    "modId" => mod_id = Some(val),
                    "displayName" => display_name = Some(val),
                    "version" => version = Some(val),
                    _ => {}
                }
            }
        }
    }

    // Resolve ${file.jarVersion} from META-INF/MANIFEST.MF if present
    if let Some(ref v) = version {
        if v.contains("${file.jarVersion}") {
            if let Some(manifest) = read_zip_text(archive, "META-INF/MANIFEST.MF") {
                for mline in manifest.lines() {
                    if let Some(rest) = mline.strip_prefix("Implementation-Version:") {
                        let impl_ver = rest.trim();
                        if !impl_ver.is_empty() {
                            version = Some(impl_ver.to_string());
                            break;
                        }
                    }
                }
            }
        }
    }

    if mod_id.is_none() && display_name.is_none() {
        return None;
    }

    Some(ParsedJarMetadata {
        name: display_name.or_else(|| mod_id.clone()),
        mod_id,
        version,
    })
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_single && !in_double => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn unquote_toml_value(raw: &str) -> String {
    if (raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2)
        || (raw.starts_with('\'') && raw.ends_with('\'') && raw.len() >= 2)
    {
        raw[1..raw.len() - 1].to_string()
    } else {
        raw.to_string()
    }
}
