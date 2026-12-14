use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use futures_util::StreamExt;
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use walkdir::WalkDir;
use zip::ZipArchive;

use crate::models::JavaInstallation;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadProgressEvent {
    task_id: String,
    stage: String,
    file: String,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    percent: f64,
}

/// Recommends the required Java major version for a given Minecraft version string.
pub fn recommended_java_major_for_mc(mc_version: &str) -> u32 {
    let cleaned = mc_version
        .split(['-', '+'])
        .next()
        .unwrap_or(mc_version);
    let parts: Vec<u32> = cleaned
        .split('.')
        .filter_map(|p| p.parse::<u32>().ok())
        .collect();

    if parts.len() >= 2 && parts[0] == 1 {
        let minor = parts[1];
        let patch = parts.get(2).copied().unwrap_or(0);
        if minor >= 21 || (minor == 20 && patch >= 5) {
            return 21;
        }
        if minor >= 18 {
            return 17;
        }
        if minor == 17 {
            return 17;
        }
        return 8;
    }

    // Default to modern LTS for snapshots or newer versioning schemes
    21
}

/// Scans standard system paths, JAVA_HOME, PATH, and launcher-managed runtimes dir.
pub fn detect_java_installations_sync(runtime_dir: Option<&Path>) -> Vec<JavaInstallation> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let java_bin_name = if cfg!(target_os = "windows") {
        "java.exe"
    } else {
        "java"
    };

    // 1. Launcher-managed runtimes directory
    if let Some(rt_dir) = runtime_dir {
        if rt_dir.exists() {
            collect_java_binaries_in_dir(rt_dir, java_bin_name, 5, &mut candidates);
        }
    }

    // 2. JAVA_HOME
    if let Ok(java_home) = std::env::var("JAVA_HOME") {
        let p = PathBuf::from(java_home).join("bin").join(java_bin_name);
        if p.is_file() {
            candidates.push(p);
        }
    }

    // 3. PATH entries
    if let Ok(path_var) = std::env::var("PATH") {
        for entry in std::env::split_paths(&path_var) {
            let p = entry.join(java_bin_name);
            if p.is_file() {
                candidates.push(p);
            }
        }
    }

    // 4. Platform-specific standard installation directories
    #[cfg(target_os = "windows")]
    {
        let standard_roots = [
            r"C:\Program Files\Eclipse Adoptium",
            r"C:\Program Files\Java",
            r"C:\Program Files\Zulu",
            r"C:\Program Files\Microsoft",
            r"C:\Program Files\BellSoft",
            r"C:\Program Files\Amazon Corretto",
            r"C:\Program Files\AdoptOpenJDK",
            r"C:\Program Files (x86)\Java",
        ];
        for root in &standard_roots {
            let p = Path::new(root);
            if p.exists() {
                collect_java_binaries_in_dir(p, java_bin_name, 4, &mut candidates);
            }
        }

        // Official Minecraft Launcher bundled runtimes if present
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let mc_rt = PathBuf::from(local_app_data)
                .join(r"Packages\Microsoft.4297127D64EC6_8wekyb3d8bbwe\LocalCache\Local\runtime");
            if mc_rt.exists() {
                collect_java_binaries_in_dir(&mc_rt, java_bin_name, 5, &mut candidates);
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let standard_roots = [
            "/usr/lib/jvm",
            "/Library/Java/JavaVirtualMachines",
            "/opt/java",
        ];
        for root in &standard_roots {
            let p = Path::new(root);
            if p.exists() {
                collect_java_binaries_in_dir(p, java_bin_name, 5, &mut candidates);
            }
        }
    }

    // Deduplicate by canonical path
    let mut seen: HashSet<String> = HashSet::new();
    let mut results: Vec<JavaInstallation> = Vec::new();

    for candidate in candidates {
        let canonical = fs::canonicalize(&candidate).unwrap_or(candidate);
        // Strip Windows verbatim prefix `\\?\` for cleaner display & CLI compatibility
        let display_path = strip_windows_verbatim_prefix(&canonical);
        let key = if cfg!(target_os = "windows") {
            display_path.to_lowercase()
        } else {
            display_path.clone()
        };

        if !seen.insert(key) {
            continue;
        }

        if let Some(info) = probe_java_binary(Path::new(&display_path)) {
            results.push(info);
        }
    }

    // Sort: 64-bit first, then highest major version first
    results.sort_by(|a, b| {
        b.is_64bit
            .cmp(&a.is_64bit)
            .then_with(|| b.major_version.cmp(&a.major_version))
            .then_with(|| a.path.cmp(&b.path))
    });

    results
}

fn collect_java_binaries_in_dir(
    root: &Path,
    bin_name: &str,
    max_depth: usize,
    out: &mut Vec<PathBuf>,
) {
    for entry in WalkDir::new(root)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let matches = entry
            .file_name()
            .to_str()
            .map(|n| n.eq_ignore_ascii_case(bin_name))
            .unwrap_or(false);
        if matches {
            out.push(entry.into_path());
        }
    }
}

fn strip_windows_verbatim_prefix(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    #[cfg(target_os = "windows")]
    {
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return stripped.to_string();
        }
    }
    s
}

/// Runs `java -version` and parses version, major version, vendor, arch, and 64-bit status.
pub fn probe_java_binary(java_path: &Path) -> Option<JavaInstallation> {
    let mut cmd = Command::new(java_path);
    cmd.arg("-version");
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );

    parse_java_version_output(java_path, &combined)
}

pub fn parse_java_version_output(java_path: &Path, output: &str) -> Option<JavaInstallation> {
    // Extract quoted version string, e.g. `openjdk version "21.0.5" 2024-10-15 LTS`
    let version = extract_quoted_token(output)?;
    let major_version = parse_major_version(&version)?;

    let lower = output.to_lowercase();
    let is_64bit = lower.contains("64-bit") || lower.contains("amd64") || lower.contains("aarch64");
    let arch = if lower.contains("aarch64") || lower.contains("arm64") {
        "aarch64".to_string()
    } else if is_64bit {
        "x64".to_string()
    } else {
        "x86".to_string()
    };

    let vendor = detect_vendor(&lower, java_path);

    Some(JavaInstallation {
        path: strip_windows_verbatim_prefix(java_path),
        version,
        major_version,
        vendor,
        arch,
        is_64bit,
    })
}

fn extract_quoted_token(text: &str) -> Option<String> {
    let start = text.find('"')?;
    let rest = &text[start + 1..];
    let end = rest.find('"')?;
    let token = rest[..end].trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

pub fn parse_major_version(version: &str) -> Option<u32> {
    let parts: Vec<&str> = version.split(['.', '_', '-', '+']).collect();
    if parts.is_empty() {
        return None;
    }
    let first: u32 = parts[0].parse().ok()?;
    if first == 1 {
        // Legacy versioning: 1.8.0_432 -> major 8
        parts.get(1).and_then(|s| s.parse::<u32>().ok())
    } else {
        Some(first)
    }
}

fn detect_vendor(lower_output: &str, java_path: &Path) -> String {
    let path_lower = java_path.to_string_lossy().to_lowercase();
    if lower_output.contains("temurin")
        || lower_output.contains("adoptium")
        || path_lower.contains("adoptium")
        || path_lower.contains("temurin")
    {
        "Eclipse Adoptium (Temurin)".to_string()
    } else if lower_output.contains("zulu") || path_lower.contains("zulu") {
        "Azul Zulu".to_string()
    } else if lower_output.contains("microsoft") || path_lower.contains("microsoft") {
        "Microsoft OpenJDK".to_string()
    } else if lower_output.contains("corretto") || path_lower.contains("corretto") {
        "Amazon Corretto".to_string()
    } else if lower_output.contains("graalvm") || path_lower.contains("graalvm") {
        "GraalVM".to_string()
    } else if lower_output.contains("liberica") || path_lower.contains("bellsoft") {
        "BellSoft Liberica".to_string()
    } else if lower_output.contains("java(tm) se") || lower_output.contains("oracle") {
        "Oracle JDK".to_string()
    } else {
        "OpenJDK".to_string()
    }
}

/// Downloads and extracts Adoptium Temurin JDK (8 / 17 / 21) into `<runtime_dir>/temurin-<major>`.
pub async fn install_adoptium_java_impl(
    app: Option<&AppHandle>,
    http_client: &reqwest::Client,
    runtime_dir: &Path,
    major_version: u32,
) -> Result<JavaInstallation> {
    if ![8, 11, 17, 21, 25].contains(&major_version) {
        anyhow::bail!(
            "Unsupported Adoptium JDK major version: {} (supported: 8, 11, 17, 21, 25)",
            major_version
        );
    }

    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x64"
    };

    let url = format!(
        "https://api.adoptium.net/v3/binary/latest/{}/ga/{}/{}/jdk/hotspot/normal/eclipse",
        major_version, os, arch
    );

    fs::create_dir_all(runtime_dir).context("Failed to create runtimes directory")?;
    let target_dir = runtime_dir.join(format!("temurin-{}", major_version));
    let tmp_zip = runtime_dir.join(format!("adoptium-temurin-{}.zip.tmp", major_version));
    let task_id = format!("adoptium-jdk-{}", major_version);

    let response = http_client
        .get(&url)
        .send()
        .await
        .with_context(|| format!("Failed to request Adoptium JDK {}", major_version))?
        .error_for_status()
        .with_context(|| format!("Adoptium API returned error for JDK {}", major_version))?;

    let total_bytes = response.content_length();
    let mut stream = response.bytes_stream();
    let mut file = File::create(&tmp_zip)
        .with_context(|| format!("Failed to create temp archive: {}", tmp_zip.display()))?;

    let mut downloaded: u64 = 0;
    let mut last_emitted: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.context("Error while downloading Adoptium JDK archive")?;
        file.write_all(&bytes)
            .context("Failed to write Adoptium JDK chunk to disk")?;
        downloaded += bytes.len() as u64;

        // Emit progress every ~512 KB
        if downloaded - last_emitted >= 512 * 1024 {
            last_emitted = downloaded;
            emit_progress(
                app,
                &task_id,
                "downloading",
                &format!("Temurin JDK {}", major_version),
                downloaded,
                total_bytes,
            );
        }
    }
    file.flush()?;
    drop(file);

    emit_progress(
        app,
        &task_id,
        "extracting",
        &format!("Temurin JDK {}", major_version),
        downloaded,
        total_bytes,
    );

    // Clean existing target directory before extracting
    if target_dir.exists() {
        let _ = fs::remove_dir_all(&target_dir);
    }
    fs::create_dir_all(&target_dir)?;

    let tmp_zip_clone = tmp_zip.clone();
    let target_dir_clone = target_dir.clone();
    tokio::task::spawn_blocking(move || extract_zip_safe(&tmp_zip_clone, &target_dir_clone))
        .await
        .context("Extraction task panicked")??;

    let _ = fs::remove_file(&tmp_zip);

    let bin_name = if cfg!(target_os = "windows") {
        "java.exe"
    } else {
        "java"
    };
    let mut found = Vec::new();
    collect_java_binaries_in_dir(&target_dir, bin_name, 5, &mut found);

    let java_exe = found
        .into_iter()
        .find(|p| p.parent().and_then(|d| d.file_name()).and_then(|n| n.to_str()) == Some("bin"))
        .with_context(|| {
            format!(
                "Extracted Adoptium JDK {} but could not locate bin/{}",
                major_version, bin_name
            )
        })?;

    emit_progress(
        app,
        &task_id,
        "complete",
        &format!("Temurin JDK {}", major_version),
        downloaded,
        total_bytes.or(Some(downloaded)),
    );

    let probed = probe_java_binary(&java_exe).with_context(|| {
        format!(
            "Installed Java binary failed verification: {}",
            java_exe.display()
        )
    })?;

    Ok(probed)
}

fn emit_progress(
    app: Option<&AppHandle>,
    task_id: &str,
    stage: &str,
    file: &str,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
) {
    if let Some(handle) = app {
        let percent = match total_bytes {
            Some(total) if total > 0 => ((downloaded_bytes as f64 / total as f64) * 100.0).min(100.0),
            _ => 0.0,
        };
        let _ = handle.emit(
            "download-progress",
            DownloadProgressEvent {
                task_id: task_id.to_string(),
                stage: stage.to_string(),
                file: file.to_string(),
                downloaded_bytes,
                total_bytes,
                percent,
            },
        );
    }
}

fn extract_zip_safe(zip_path: &Path, dest_dir: &Path) -> Result<()> {
    let file = File::open(zip_path)
        .with_context(|| format!("Failed to open zip archive: {}", zip_path.display()))?;
    let mut archive = ZipArchive::new(file).context("Failed to read zip archive")?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = dest_dir.join(rel_path);

        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_file = File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_java_version_outputs() {
        let temurin21 = r#"openjdk version "21.0.5" 2024-10-15 LTS
OpenJDK Runtime Environment Temurin-21.0.5+11 (build 21.0.5+11-LTS)
OpenJDK 64-Bit Server VM Temurin-21.0.5+11 (build 21.0.5+11-LTS, mixed mode, sharing)"#;
        let info = parse_java_version_output(
            Path::new(r"C:\Program Files\Eclipse Adoptium\jdk-21\bin\java.exe"),
            temurin21,
        )
        .unwrap();
        assert_eq!(info.version, "21.0.5");
        assert_eq!(info.major_version, 21);
        assert!(info.is_64bit);
        assert_eq!(info.arch, "x64");
        assert!(info.vendor.contains("Adoptium"));

        let java8 = r#"java version "1.8.0_432"
Java(TM) SE Runtime Environment (build 1.8.0_432-b08)
Java HotSpot(TM) 64-Bit Server VM (build 25.432-b08, mixed mode)"#;
        let info8 = parse_java_version_output(
            Path::new(r"C:\Program Files\Java\jre1.8.0_432\bin\java.exe"),
            java8,
        )
        .unwrap();
        assert_eq!(info8.major_version, 8);
        assert!(info8.is_64bit);
    }

    #[test]
    fn test_recommended_java_major_for_mc() {
        assert_eq!(recommended_java_major_for_mc("1.8.9"), 8);
        assert_eq!(recommended_java_major_for_mc("1.12.2"), 8);
        assert_eq!(recommended_java_major_for_mc("1.16.5"), 8);
        assert_eq!(recommended_java_major_for_mc("1.18.2"), 17);
        assert_eq!(recommended_java_major_for_mc("1.20.1"), 17);
        assert_eq!(recommended_java_major_for_mc("1.20.4"), 17);
        assert_eq!(recommended_java_major_for_mc("1.20.5"), 21);
        assert_eq!(recommended_java_major_for_mc("1.21.4"), 21);
    }
}
