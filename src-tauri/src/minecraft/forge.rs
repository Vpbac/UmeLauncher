use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use zip::ZipArchive;

use crate::minecraft::downloader::{download_files_parallel, is_file_valid, DownloadTask};
use crate::minecraft::manifest::{
    maven_coord_to_path, resolve_library_artifact, Library, VersionManifest,
};
use crate::models::ModLoader;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LoaderInstallProgress {
    task_id: String,
    stage: String,
    file: String,
    completed: usize,
    total: usize,
    percent: f64,
}

#[derive(Debug, Deserialize)]
struct InstallProfile {
    #[serde(default)]
    data: HashMap<String, DataEntry>,
    #[serde(default)]
    processors: Vec<Processor>,
    #[serde(default)]
    libraries: Vec<Library>,
}

#[derive(Debug, Deserialize)]
struct DataEntry {
    client: String,
    #[allow(dead_code)]
    server: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Processor {
    sides: Option<Vec<String>>,
    jar: String,
    #[serde(default)]
    classpath: Vec<String>,
    #[serde(default)]
    args: Vec<String>,
    outputs: Option<HashMap<String, String>>,
}

/// Ensures Forge or NeoForge is installed (installer downloaded, libraries fetched, processors run)
/// and returns its parsed `VersionManifest` (cached per loader version).
pub async fn ensure_forge_or_neoforge_installed(
    app: Option<&AppHandle>,
    http_client: &reqwest::Client,
    loader: ModLoader,
    mc_version: &str,
    loader_version: &str,
    java_path: &str,
    client_jar_path: &Path,
    versions_dir: &Path,
    libraries_dir: &Path,
    cache_dir: &Path,
    concurrency: u32,
    task_id: &str,
) -> Result<VersionManifest> {
    let (loader_slug, installer_url) = match loader {
        ModLoader::Forge => (
            format!("forge-{}-{}", mc_version, loader_version),
            format!(
                "https://maven.minecraftforge.net/net/minecraftforge/forge/{mc}-{ver}/forge-{mc}-{ver}-installer.jar",
                mc = mc_version,
                ver = loader_version
            ),
        ),
        ModLoader::NeoForge => (
            format!("neoforge-{}", loader_version),
            format!(
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/{ver}/neoforge-{ver}-installer.jar",
                ver = loader_version
            ),
        ),
        _ => anyhow::bail!("ensure_forge_or_neoforge_installed called with {:?}", loader),
    };

    let install_dir = versions_dir.join(&loader_slug);
    let cached_version_json = install_dir.join("version.json");
    let installed_marker = install_dir.join("installed.ok");

    // Fast path: already installed & cached
    if installed_marker.is_file() && cached_version_json.is_file() {
        let text = fs::read_to_string(&cached_version_json)
            .with_context(|| format!("Failed to read cached {}", cached_version_json.display()))?;
        let manifest: VersionManifest = serde_json::from_str(&text)
            .context("Failed to parse cached Forge/NeoForge version.json")?;
        return Ok(manifest);
    }

    fs::create_dir_all(&install_dir)?;
    let work_dir = cache_dir.join("loader-install").join(&loader_slug);
    fs::create_dir_all(&work_dir)?;
    let installer_jar = work_dir.join("installer.jar");

    emit_loader_progress(
        app,
        task_id,
        "downloading-installer",
        &format!("Downloading {} installer...", loader_slug),
        0,
        1,
    );

    // 1. Download installer JAR
    download_files_parallel(
        app,
        http_client,
        vec![DownloadTask {
            url: installer_url.clone(),
            dest_path: installer_jar.clone(),
            expected_sha1: None,
            expected_size: None,
            label: format!("{}-installer.jar", loader_slug),
        }],
        1,
        task_id,
        "downloading-installer",
    )
    .await
    .with_context(|| format!("Failed to download installer from {}", installer_url))?;

    // 2. Extract install_profile.json, version.json, and embedded maven/ artifacts from installer JAR
    let installer_clone = installer_jar.clone();
    let libraries_clone = libraries_dir.to_path_buf();
    let work_clone = work_dir.clone();
    let (profile, version_json_text) = tokio::task::spawn_blocking(move || {
        extract_installer_contents(&installer_clone, &libraries_clone, &work_clone)
    })
    .await
    .context("Installer extraction task panicked")??;

    let loader_manifest: VersionManifest = serde_json::from_str(&version_json_text)
        .context("Failed to parse version.json from Forge/NeoForge installer")?;

    // 3. Download all libraries required by install_profile.json AND version.json
    let mut dl_tasks: Vec<DownloadTask> = Vec::new();
    for lib in profile
        .libraries
        .iter()
        .chain(loader_manifest.libraries.iter())
    {
        if let Some((rel_path, url, sha1)) = resolve_library_artifact(lib) {
            let dest = libraries_dir.join(&rel_path);
            if dest.is_file() || url.is_empty() {
                continue;
            }
            dl_tasks.push(DownloadTask {
                url,
                dest_path: dest,
                expected_sha1: sha1,
                expected_size: None,
                label: lib.name.clone(),
            });
        }
    }

    if !dl_tasks.is_empty() {
        download_files_parallel(
            app,
            http_client,
            dl_tasks,
            concurrency,
            task_id,
            "installer-libraries",
        )
        .await?;
    }

    // 4. Build data variable map for processor substitution
    let mut vars: HashMap<String, String> = HashMap::new();
    vars.insert("SIDE".to_string(), "client".to_string());
    vars.insert(
        "MINECRAFT_JAR".to_string(),
        client_jar_path.to_string_lossy().to_string(),
    );
    vars.insert("MINECRAFT_VERSION".to_string(), mc_version.to_string());
    vars.insert(
        "ROOT".to_string(),
        versions_dir
            .parent()
            .unwrap_or(versions_dir)
            .to_string_lossy()
            .to_string(),
    );
    vars.insert(
        "INSTALLER".to_string(),
        installer_jar.to_string_lossy().to_string(),
    );
    vars.insert(
        "LIBRARY_DIR".to_string(),
        libraries_dir.to_string_lossy().to_string(),
    );

    for (key, entry) in &profile.data {
        let resolved = resolve_data_value(&entry.client, &work_dir, libraries_dir)?;
        vars.insert(key.clone(), resolved);
    }

    // 5. Execute client-side processors sequentially
    let client_processors: Vec<&Processor> = profile
        .processors
        .iter()
        .filter(|p| match &p.sides {
            None => true,
            Some(sides) => sides.iter().any(|s| s.eq_ignore_ascii_case("client")),
        })
        .collect();

    let total_procs = client_processors.len();
    for (idx, proc_def) in client_processors.into_iter().enumerate() {
        let proc_name = proc_def
            .jar
            .split(':')
            .nth(1)
            .unwrap_or(&proc_def.jar)
            .to_string();

        emit_loader_progress(
            app,
            task_id,
            "running-processors",
            &format!("Running {} processor ({}/{})...", proc_name, idx + 1, total_procs),
            idx,
            total_procs.max(1),
        );

        // Check if all expected outputs already exist with matching SHA-1
        if let Some(ref outputs) = proc_def.outputs {
            if !outputs.is_empty() {
                let mut all_valid = true;
                for (raw_path, raw_sha1) in outputs {
                    let out_path = resolve_processor_token(raw_path, &vars, libraries_dir)?;
                    let expected_sha = resolve_processor_token(raw_sha1, &vars, libraries_dir)?;
                    let clean_sha = expected_sha.trim_matches('\'');
                    if !is_file_valid(Path::new(&out_path), Some(clean_sha)) {
                        all_valid = false;
                        break;
                    }
                }
                if all_valid {
                    continue;
                }
            }
        }

        // Resolve processor jar + classpath + args
        let jar_rel = maven_coord_to_path(&proc_def.jar)
            .with_context(|| format!("Invalid processor jar coord: {}", proc_def.jar))?;
        let jar_path = libraries_dir.join(&jar_rel);
        if !jar_path.is_file() {
            anyhow::bail!("Missing processor JAR: {}", jar_path.display());
        }

        let main_class = read_jar_main_class(&jar_path).with_context(|| {
            format!(
                "Failed to read Main-Class from processor JAR {}",
                jar_path.display()
            )
        })?;

        let mut cp_paths: Vec<String> = vec![jar_path.to_string_lossy().to_string()];
        for cp_coord in &proc_def.classpath {
            if let Some(rel) = maven_coord_to_path(cp_coord) {
                cp_paths.push(libraries_dir.join(rel).to_string_lossy().to_string());
            }
        }

        let cp_sep = if cfg!(target_os = "windows") { ";" } else { ":" };
        let classpath = cp_paths.join(cp_sep);

        let mut resolved_args: Vec<String> = Vec::with_capacity(proc_def.args.len());
        for raw_arg in &proc_def.args {
            resolved_args.push(resolve_processor_token(raw_arg, &vars, libraries_dir)?);
        }

        let java_owned = java_path.to_string();
        let main_owned = main_class.clone();
        let cp_owned = classpath.clone();
        let args_owned = resolved_args.clone();
        let proc_label = proc_name.clone();

        tokio::task::spawn_blocking(move || -> Result<()> {
            let mut cmd = Command::new(&java_owned);
            cmd.arg("-cp")
                .arg(&cp_owned)
                .arg(&main_owned)
                .args(&args_owned);
            #[cfg(target_os = "windows")]
            {
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
            let output = cmd.output().with_context(|| {
                format!("Failed to execute Forge processor '{}'", proc_label)
            })?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stdout = String::from_utf8_lossy(&output.stdout);
                anyhow::bail!(
                    "Forge processor '{}' failed (exit {:?}):\n{}\n{}",
                    proc_label,
                    output.status.code(),
                    stderr.chars().take(600).collect::<String>(),
                    stdout.chars().take(400).collect::<String>()
                );
            }
            Ok(())
        })
        .await
        .context("Processor execution task panicked")??;
    }

    // 6. Save version.json and mark installation complete
    fs::write(&cached_version_json, &version_json_text)?;
    fs::write(&installed_marker, format!("installed:{}\n", loader_slug))?;

    emit_loader_progress(
        app,
        task_id,
        "complete",
        &format!("{} ready", loader_slug),
        total_procs.max(1),
        total_procs.max(1),
    );

    Ok(loader_manifest)
}

fn extract_installer_contents(
    installer_jar: &Path,
    libraries_dir: &Path,
    work_dir: &Path,
) -> Result<(InstallProfile, String)> {
    let file = File::open(installer_jar)
        .with_context(|| format!("Failed to open installer JAR: {}", installer_jar.display()))?;
    let mut archive = ZipArchive::new(file).context("Failed to read installer JAR as ZIP")?;

    let mut install_profile_str: Option<String> = None;
    let mut version_json_str: Option<String> = None;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let rel_str = enclosed.to_string_lossy().replace('\\', "/");

        if rel_str == "install_profile.json" {
            let mut buf = String::new();
            entry.read_to_string(&mut buf)?;
            install_profile_str = Some(buf);
        } else if rel_str == "version.json" {
            let mut buf = String::new();
            entry.read_to_string(&mut buf)?;
            version_json_str = Some(buf);
        } else if let Some(maven_rel) = rel_str.strip_prefix("maven/") {
            // Extract bundled maven libraries directly into libraries_dir
            let out_path = libraries_dir.join(maven_rel);
            if !out_path.is_file() {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out_file = File::create(&out_path)?;
                std::io::copy(&mut entry, &mut out_file)?;
            }
        } else if rel_str.starts_with("data/") {
            // Extract installer data files (e.g. data/client.lzma) into work_dir
            let out_path = work_dir.join(&rel_str);
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_file = File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
        }
    }

    let profile_text = install_profile_str
        .context("Forge/NeoForge installer JAR is missing install_profile.json")?;
    let version_text = version_json_str
        .context("Forge/NeoForge installer JAR is missing version.json")?;

    let profile: InstallProfile =
        serde_json::from_str(&profile_text).context("Failed to parse install_profile.json")?;

    Ok((profile, version_text))
}

fn resolve_data_value(raw: &str, work_dir: &Path, libraries_dir: &Path) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        let rel = maven_coord_to_path(trimmed)
            .with_context(|| format!("Invalid Maven data coordinate: {}", trimmed))?;
        return Ok(libraries_dir.join(rel).to_string_lossy().to_string());
    }
    if trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2 {
        return Ok(trimmed[1..trimmed.len() - 1].to_string());
    }
    if let Some(rel) = trimmed.strip_prefix('/') {
        return Ok(work_dir.join(rel).to_string_lossy().to_string());
    }
    Ok(trimmed.to_string())
}

pub fn resolve_processor_token(
    raw: &str,
    vars: &HashMap<String, String>,
    libraries_dir: &Path,
) -> Result<String> {
    let mut out = raw.to_string();
    // Replace {KEY} placeholders
    for (k, v) in vars {
        let placeholder = format!("{{{}}}", k);
        if out.contains(&placeholder) {
            out = out.replace(&placeholder, v);
        }
    }
    let trimmed = out.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        let rel = maven_coord_to_path(trimmed)
            .with_context(|| format!("Invalid Maven processor arg: {}", trimmed))?;
        return Ok(libraries_dir.join(rel).to_string_lossy().to_string());
    }
    Ok(out)
}

fn read_jar_main_class(jar_path: &Path) -> Result<String> {
    let file = File::open(jar_path)?;
    let mut archive = ZipArchive::new(file)?;
    let mut manifest = archive
        .by_name("META-INF/MANIFEST.MF")
        .context("META-INF/MANIFEST.MF not found in processor JAR")?;
    let mut content = String::new();
    manifest.read_to_string(&mut content)?;

    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Main-Class:") {
            let main_cls = rest.trim();
            if !main_cls.is_empty() {
                return Ok(main_cls.to_string());
            }
        }
    }

    anyhow::bail!("No Main-Class entry found in META-INF/MANIFEST.MF")
}

fn emit_loader_progress(
    app: Option<&AppHandle>,
    task_id: &str,
    stage: &str,
    file: &str,
    completed: usize,
    total: usize,
) {
    if let Some(handle) = app {
        let percent = if total > 0 {
            ((completed as f64 / total as f64) * 100.0).min(100.0)
        } else {
            0.0
        };
        let _ = handle.emit(
            "download-progress",
            LoaderInstallProgress {
                task_id: task_id.to_string(),
                stage: stage.to_string(),
                file: file.to_string(),
                completed,
                total,
                percent,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_processor_token() {
        let mut vars = HashMap::new();
        vars.insert("SIDE".to_string(), "client".to_string());
        vars.insert("MINECRAFT_JAR".to_string(), r"C:\mc\1.20.1.jar".to_string());
        let libs = Path::new(r"C:\libs");

        assert_eq!(
            resolve_processor_token("{SIDE}", &vars, libs).unwrap(),
            "client"
        );
        assert_eq!(
            resolve_processor_token("--input={MINECRAFT_JAR}", &vars, libs).unwrap(),
            r"--input=C:\mc\1.20.1.jar"
        );
        let maven_res = resolve_processor_token(
            "[net.minecraft:client:1.20.1-20230612.114412:srg@jar]",
            &vars,
            libs,
        )
        .unwrap();
        assert!(maven_res.ends_with("client-1.20.1-20230612.114412-srg.jar"));
    }
}
