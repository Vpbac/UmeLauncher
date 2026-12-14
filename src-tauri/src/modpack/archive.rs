use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use chrono::Utc;
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use sha1::{Digest as Sha1Digest, Sha1};
use sha2::Sha512;
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;
use zip::ZipArchive;

use crate::models::{Instance, ModLoader, ModpackFormat, ModpackImportResult};
use crate::storage::Storage;

const METADATA_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_RETRIES: usize = 3;
const CFWIDGET_MAX_CONCURRENCY: usize = 8;
const CFWIDGET_MAX_ATTEMPTS: usize = 4;

// ============================================================================
// Progress Event Contract (`import-progress`)
// ============================================================================

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgressEvent {
    pub stage: String,
    pub current: usize,
    pub total: usize,
    pub message: String,
    pub bytes_downloaded: u64,
}

#[derive(Clone)]
pub struct ProgressReporter {
    app: Option<AppHandle>,
    sink: Option<Arc<Mutex<Option<ImportProgressEvent>>>>,
    bytes_downloaded: Arc<AtomicU64>,
    last_throttled_emit: Arc<Mutex<Instant>>,
}

impl ProgressReporter {
    pub fn new(app: Option<AppHandle>) -> Self {
        Self {
            app,
            sink: None,
            bytes_downloaded: Arc::new(AtomicU64::new(0)),
            last_throttled_emit: Arc::new(Mutex::new(
                Instant::now() - Duration::from_secs(1),
            )),
        }
    }

    pub fn with_sink(sink: Arc<Mutex<Option<ImportProgressEvent>>>) -> Self {
        Self {
            app: None,
            sink: Some(sink),
            bytes_downloaded: Arc::new(AtomicU64::new(0)),
            last_throttled_emit: Arc::new(Mutex::new(
                Instant::now() - Duration::from_secs(1),
            )),
        }
    }

    pub fn add_bytes(&self, n: u64) -> u64 {
        self.bytes_downloaded.fetch_add(n, Ordering::Relaxed) + n
    }

    pub fn total_bytes(&self) -> u64 {
        self.bytes_downloaded.load(Ordering::Relaxed)
    }

    pub fn emit(&self, stage: &str, current: usize, total: usize, message: impl Into<String>) {
        if self.app.is_none() && self.sink.is_none() {
            return;
        }
        let payload = ImportProgressEvent {
            stage: stage.to_string(),
            current,
            total,
            message: message.into(),
            bytes_downloaded: self.total_bytes(),
        };
        if let Some(ref sink) = self.sink {
            if let Ok(mut guard) = sink.lock() {
                *guard = Some(payload.clone());
            }
        }
        if let Some(ref app) = self.app {
            let _ = app.emit("import-progress", payload);
        }
    }

    pub fn emit_throttled(
        &self,
        stage: &str,
        current: usize,
        total: usize,
        message: impl Into<String>,
    ) {
        if self.app.is_none() && self.sink.is_none() {
            return;
        }
        let should_emit = {
            let mut last = self.last_throttled_emit.lock().unwrap();
            if last.elapsed() >= Duration::from_millis(120) {
                *last = Instant::now();
                true
            } else {
                false
            }
        };
        if should_emit {
            self.emit(stage, current, total, message);
        }
    }
}

// ============================================================================
// Zip Slip Protection, Hash Verification & Global Mod Cache
// ============================================================================

/// Safely joins a relative archive path onto `base_dir`, preventing Zip Slip
/// path traversal (`..`, absolute paths, drive prefixes, NUL bytes).
pub fn safe_join_relative(base_dir: &Path, raw_rel_path: &str) -> Result<PathBuf> {
    if raw_rel_path.is_empty() || raw_rel_path.contains('\0') {
        bail!("Invalid empty or NUL path in archive");
    }

    let normalized = raw_rel_path.replace('\\', "/");

    if normalized.starts_with('/') || normalized.starts_with("//") {
        bail!("Absolute path not allowed in archive: {}", raw_rel_path);
    }

    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        bail!("Drive prefix not allowed in archive: {}", raw_rel_path);
    }

    let mut clean = PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            bail!(
                "Path traversal ('..') not allowed in archive: {}",
                raw_rel_path
            );
        }
        let comp_path = Path::new(part);
        for comp in comp_path.components() {
            match comp {
                Component::Normal(os) => clean.push(os),
                _ => bail!("Unsafe path component in archive: {}", raw_rel_path),
            }
        }
    }

    if clean.as_os_str().is_empty() {
        bail!("Archive entry resolves to empty path: {}", raw_rel_path);
    }

    Ok(base_dir.join(clean))
}

/// Verifies in-memory bytes against optional SHA-1 and SHA-512 hex digests.
pub fn verify_hashes(
    data: &[u8],
    expected_sha1: Option<&str>,
    expected_sha512: Option<&str>,
) -> Result<()> {
    if let Some(expected) = expected_sha1 {
        if !expected.trim().is_empty() {
            let mut hasher = Sha1::new();
            hasher.update(data);
            let actual = hex::encode(hasher.finalize());
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                bail!("SHA-1 mismatch: expected {}, got {}", expected, actual);
            }
        }
    }
    if let Some(expected) = expected_sha512 {
        if !expected.trim().is_empty() {
            let mut hasher = Sha512::new();
            hasher.update(data);
            let actual = hex::encode(hasher.finalize());
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                bail!("SHA-512 mismatch: expected {}, got {}", expected, actual);
            }
        }
    }
    Ok(())
}

/// Computes the SHA-1 hex digest of an existing file on disk.
pub fn compute_file_sha1(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha1::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Hard-links `src` to `dest`, falling back to `fs::copy` across filesystems.
pub fn link_or_copy(src: &Path, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    if fs::hard_link(src, dest).is_ok() {
        return Ok(());
    }
    fs::copy(src, dest).with_context(|| {
        format!(
            "Failed to copy cached file {} -> {}",
            src.display(),
            dest.display()
        )
    })?;
    Ok(())
}

/// Returns the global SHA-1 mod cache path: `<cache_dir>/mods/<sha1>`.
pub fn sha1_cache_path(cache_dir: &Path, sha1: &str) -> PathBuf {
    cache_dir.join("mods").join(sha1.trim().to_ascii_lowercase())
}

/// Streams a URL directly to disk while computing SHA-1 and SHA-512 on the fly,
/// with global SHA-1 cache lookup/population, timeout, and up to 1 retry.
pub async fn download_file_streaming_cached(
    http_client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_sha1: Option<&str>,
    expected_sha512: Option<&str>,
    cache_dir: Option<&Path>,
    progress: Option<(&ProgressReporter, &str, usize, usize, &str)>,
) -> Result<(u64, String)> {
    let expected_sha1_clean = expected_sha1
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());
    let expected_sha512_clean = expected_sha512
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());

    // 1. Skip if dest already exists with matching SHA-1
    if let Some(ref exp_sha1) = expected_sha1_clean {
        if dest.is_file() {
            let dest_clone = dest.to_path_buf();
            let exp_clone = exp_sha1.clone();
            if let Ok(Ok(actual)) =
                tokio::task::spawn_blocking(move || compute_file_sha1(&dest_clone)).await
            {
                if actual.eq_ignore_ascii_case(&exp_clone) {
                    let size = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                    return Ok((size, actual));
                }
            }
        }
    }

    // 2. Check global SHA-1 cache and hard-link/copy instantly
    if let (Some(cdir), Some(ref exp_sha1)) = (cache_dir, &expected_sha1_clean) {
        let cached = sha1_cache_path(cdir, exp_sha1);
        if cached.is_file() {
            let cached_clone = cached.clone();
            let dest_clone = dest.to_path_buf();
            let size = fs::metadata(&cached).map(|m| m.len()).unwrap_or(0);
            if size > 0 {
                let res = tokio::task::spawn_blocking(move || link_or_copy(&cached_clone, &dest_clone))
                    .await
                    .context("Cache link task panicked")?;
                if res.is_ok() {
                    return Ok((size, exp_sha1.clone()));
                }
            }
        }
    }

    // 3. Stream download with up to MAX_RETRIES retries
    let mut last_err: Option<anyhow::Error> = None;
    for attempt in 0..=MAX_RETRIES {
        match stream_once(
            http_client,
            url,
            dest,
            expected_sha1_clean.as_deref(),
            expected_sha512_clean.as_deref(),
            cache_dir,
            progress,
        )
        .await
        {
            Ok(res) => return Ok(res),
            Err(e) => {
                last_err = Some(e);
                if attempt < MAX_RETRIES {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }
        }
    }

    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("Download failed for {}", url)))
}

async fn stream_once(
    http_client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_sha1: Option<&str>,
    expected_sha512: Option<&str>,
    cache_dir: Option<&Path>,
    progress: Option<(&ProgressReporter, &str, usize, usize, &str)>,
) -> Result<(u64, String)> {
    let resp = http_client
        .get(url)
        .timeout(DOWNLOAD_TIMEOUT)
        .send()
        .await
        .with_context(|| format!("HTTP request failed for {}", url))?;

    if !resp.status().is_success() {
        bail!("HTTP {} while downloading {}", resp.status(), url);
    }

    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let tmp_path = dest.with_extension(format!("part-{}", &Uuid::new_v4().to_string()[..8]));
    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .with_context(|| format!("Failed to create temp file: {}", tmp_path.display()))?;

    let mut sha1_hasher = Sha1::new();
    let mut sha512_hasher = expected_sha512.map(|_| Sha512::new());
    let mut total_written: u64 = 0;

    let mut stream = resp.bytes_stream();
    let write_result: Result<()> = async {
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.with_context(|| format!("Stream error while reading {}", url))?;
            file.write_all(&chunk).await?;
            sha1_hasher.update(&chunk);
            if let Some(ref mut h512) = sha512_hasher {
                h512.update(&chunk);
            }
            let len = chunk.len() as u64;
            total_written += len;
            if let Some((rep, stage, cur, tot, label)) = progress {
                rep.add_bytes(len);
                rep.emit_throttled(stage, cur, tot, label);
            }
        }
        file.flush().await?;
        Ok(())
    }
    .await;

    drop(file);

    if let Err(e) = write_result {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(e);
    }

    let actual_sha1 = hex::encode(sha1_hasher.finalize());
    if let Some(exp) = expected_sha1 {
        if !actual_sha1.eq_ignore_ascii_case(exp) {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            bail!("SHA-1 mismatch: expected {}, got {}", exp, actual_sha1);
        }
    }
    if let (Some(exp), Some(h512)) = (expected_sha512, sha512_hasher) {
        let actual_sha512 = hex::encode(h512.finalize());
        if !actual_sha512.eq_ignore_ascii_case(exp) {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            bail!("SHA-512 mismatch: expected {}, got {}", exp, actual_sha512);
        }
    }

    // Move temp file into final destination (and populate global SHA-1 cache)
    if let Some(cdir) = cache_dir {
        let cached = sha1_cache_path(cdir, &actual_sha1);
        if let Some(parent) = cached.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        if !cached.exists() {
            // Move into cache first, then hard-link/copy into dest
            if tokio::fs::rename(&tmp_path, &cached).await.is_ok() {
                let c = cached.clone();
                let d = dest.to_path_buf();
                tokio::task::spawn_blocking(move || link_or_copy(&c, &d))
                    .await
                    .context("Cache link task panicked")??;
                return Ok((total_written, actual_sha1));
            }
        }
    }

    // Fallback: move directly to dest
    if dest.exists() {
        let _ = tokio::fs::remove_file(dest).await;
    }
    tokio::fs::rename(&tmp_path, dest)
        .await
        .with_context(|| format!("Failed to finalize file: {}", dest.display()))?;

    Ok((total_written, actual_sha1))
}

/// Convenience wrapper for simple verified downloads without cache/progress.
pub async fn download_file_verified(
    http_client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_sha1: Option<&str>,
    expected_sha512: Option<&str>,
) -> Result<u64> {
    let (size, _) = download_file_streaming_cached(
        http_client,
        url,
        dest,
        expected_sha1,
        expected_sha512,
        None,
        None,
    )
    .await?;
    Ok(size)
}

// ============================================================================
// Format Detection
// ============================================================================

/// Detects the modpack format from the file path and archive entry names.
pub fn detect_modpack_format(file_path: &Path, entry_names: &[String]) -> (ModpackFormat, String) {
    let normalized: Vec<String> = entry_names
        .iter()
        .map(|s| s.replace('\\', "/").trim_start_matches("./").to_string())
        .collect();

    let root_prefix = detect_single_root_prefix(&normalized);

    let has_entry = |name: &str| -> bool {
        normalized.iter().any(|e| {
            e.eq_ignore_ascii_case(name)
                || (!root_prefix.is_empty()
                    && e.strip_prefix(&root_prefix)
                        .map(|rest| rest.eq_ignore_ascii_case(name))
                        .unwrap_or(false))
        })
    };

    let has_dir_prefix = |dir: &str| -> bool {
        let dir_slash = format!("{}/", dir.trim_end_matches('/'));
        normalized.iter().any(|e| {
            let lower = e.to_ascii_lowercase();
            lower.starts_with(&dir_slash)
                || (!root_prefix.is_empty()
                    && e.strip_prefix(&root_prefix)
                        .map(|rest| rest.to_ascii_lowercase().starts_with(&dir_slash))
                        .unwrap_or(false))
        })
    };

    let use_prefix = |target: &str| -> String {
        if normalized.iter().any(|e| e.eq_ignore_ascii_case(target)) {
            String::new()
        } else {
            root_prefix.clone()
        }
    };

    if has_entry("modrinth.index.json")
        || file_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("mrpack"))
            .unwrap_or(false)
    {
        return (ModpackFormat::Modrinth, use_prefix("modrinth.index.json"));
    }

    if has_entry("manifest.json") {
        return (ModpackFormat::CurseForge, use_prefix("manifest.json"));
    }

    if has_entry("mmc-pack.json") || has_entry("instance.cfg") {
        let prefix = if normalized.iter().any(|e| {
            e.eq_ignore_ascii_case("mmc-pack.json") || e.eq_ignore_ascii_case("instance.cfg")
        }) {
            String::new()
        } else {
            root_prefix
        };
        return (ModpackFormat::MultiMc, prefix);
    }

    if has_entry("sklauncher.json")
        || has_entry("profile.json")
        || has_dir_prefix("mods")
        || has_dir_prefix(".minecraft")
        || has_dir_prefix("minecraft")
    {
        let prefix = if normalized.iter().any(|e| {
            let l = e.to_ascii_lowercase();
            l == "sklauncher.json"
                || l == "profile.json"
                || l.starts_with("mods/")
                || l.starts_with(".minecraft/")
                || l.starts_with("minecraft/")
        }) {
            String::new()
        } else {
            root_prefix
        };
        return (ModpackFormat::SkLauncher, prefix);
    }

    (ModpackFormat::Unknown, String::new())
}

fn detect_single_root_prefix(entries: &[String]) -> String {
    let mut first_segment: Option<String> = None;
    for e in entries {
        let trimmed = e.trim_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let Some((seg, _rest)) = trimmed.split_once('/') else {
            return String::new();
        };
        match &first_segment {
            None => first_segment = Some(seg.to_string()),
            Some(existing) if existing == seg => {}
            Some(_) => return String::new(),
        }
    }
    first_segment
        .map(|s| format!("{}/", s))
        .unwrap_or_default()
}

// ============================================================================
// Metadata Parsers
// ============================================================================

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthIndex {
    pub format_version: Option<u32>,
    pub game: Option<String>,
    pub version_id: Option<String>,
    pub name: String,
    pub summary: Option<String>,
    #[serde(default)]
    pub files: Vec<ModrinthIndexFile>,
    #[serde(default)]
    pub dependencies: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthIndexFile {
    pub path: String,
    #[serde(default)]
    pub hashes: ModrinthHashes,
    pub env: Option<ModrinthEnv>,
    #[serde(default)]
    pub downloads: Vec<String>,
    pub file_size: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ModrinthHashes {
    pub sha1: Option<String>,
    pub sha512: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthEnv {
    pub client: Option<String>,
    pub server: Option<String>,
}

pub fn parse_modrinth_index(json_str: &str) -> Result<ModrinthIndex> {
    serde_json::from_str(json_str).context("Failed to parse modrinth.index.json")
}

pub fn extract_modrinth_loader(
    deps: &HashMap<String, String>,
) -> (String, ModLoader, Option<String>) {
    let mc_version = deps
        .get("minecraft")
        .cloned()
        .unwrap_or_else(|| "1.20.4".to_string());

    if let Some(v) = deps.get("fabric-loader") {
        return (mc_version, ModLoader::Fabric, Some(v.clone()));
    }
    if let Some(v) = deps.get("quilt-loader") {
        return (mc_version, ModLoader::Quilt, Some(v.clone()));
    }
    if let Some(v) = deps.get("neoforge") {
        return (mc_version, ModLoader::NeoForge, Some(v.clone()));
    }
    if let Some(v) = deps.get("forge") {
        return (mc_version, ModLoader::Forge, Some(v.clone()));
    }

    (mc_version, ModLoader::Vanilla, None)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurseForgeManifest {
    pub minecraft: CurseForgeMinecraft,
    pub manifest_type: Option<String>,
    pub manifest_version: Option<u32>,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    #[serde(default)]
    pub files: Vec<CurseForgeFile>,
    #[serde(default = "default_overrides_dir")]
    pub overrides: String,
}

fn default_overrides_dir() -> String {
    "overrides".to_string()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurseForgeMinecraft {
    pub version: String,
    #[serde(default)]
    pub mod_loaders: Vec<CurseForgeModLoader>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CurseForgeModLoader {
    pub id: String,
    #[serde(default)]
    pub primary: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CurseForgeFile {
    #[serde(rename = "projectID")]
    pub project_id: u64,
    #[serde(rename = "fileID")]
    pub file_id: u64,
    #[serde(default = "default_true")]
    pub required: bool,
}

fn default_true() -> bool {
    true
}

pub fn parse_curseforge_manifest(json_str: &str) -> Result<CurseForgeManifest> {
    serde_json::from_str(json_str).context("Failed to parse CurseForge manifest.json")
}

pub fn extract_curseforge_loader(mod_loaders: &[CurseForgeModLoader]) -> (ModLoader, Option<String>) {
    let chosen = mod_loaders
        .iter()
        .find(|m| m.primary)
        .or_else(|| mod_loaders.first());

    let Some(loader) = chosen else {
        return (ModLoader::Vanilla, None);
    };

    parse_loader_id_string(&loader.id)
}

fn parse_loader_id_string(id: &str) -> (ModLoader, Option<String>) {
    let lower = id.trim().to_ascii_lowercase();
    if let Some(ver) = lower.strip_prefix("neoforge-") {
        (ModLoader::NeoForge, Some(ver.to_string()))
    } else if let Some(ver) = lower.strip_prefix("forge-") {
        (ModLoader::Forge, Some(ver.to_string()))
    } else if let Some(ver) = lower.strip_prefix("fabric-") {
        (ModLoader::Fabric, Some(ver.to_string()))
    } else if let Some(ver) = lower.strip_prefix("quilt-") {
        (ModLoader::Quilt, Some(ver.to_string()))
    } else if lower.contains("neoforge") {
        (ModLoader::NeoForge, None)
    } else if lower.contains("forge") {
        (ModLoader::Forge, None)
    } else if lower.contains("fabric") {
        (ModLoader::Fabric, None)
    } else if lower.contains("quilt") {
        (ModLoader::Quilt, None)
    } else {
        (ModLoader::Vanilla, None)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MmcPack {
    pub format_version: Option<u32>,
    #[serde(default)]
    pub components: Vec<MmcComponent>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MmcComponent {
    pub uid: String,
    pub version: Option<String>,
    pub cached_name: Option<String>,
}

pub fn parse_mmc_pack(json_str: &str) -> Result<MmcPack> {
    serde_json::from_str(json_str).context("Failed to parse mmc-pack.json")
}

pub fn extract_mmc_loader(pack: &MmcPack) -> (String, ModLoader, Option<String>) {
    let mut mc_version = "1.20.4".to_string();
    let mut loader = ModLoader::Vanilla;
    let mut loader_version: Option<String> = None;

    for comp in &pack.components {
        match comp.uid.as_str() {
            "net.minecraft" => {
                if let Some(ref v) = comp.version {
                    mc_version = v.clone();
                }
            }
            "net.fabricmc.fabric-loader" => {
                loader = ModLoader::Fabric;
                loader_version = comp.version.clone();
            }
            "org.quiltmc.quilt-loader" => {
                loader = ModLoader::Quilt;
                loader_version = comp.version.clone();
            }
            "net.neoforged" | "net.neoforged.neoforge" => {
                loader = ModLoader::NeoForge;
                loader_version = comp.version.clone();
            }
            "net.minecraftforge" => {
                loader = ModLoader::Forge;
                loader_version = comp.version.clone();
            }
            _ => {}
        }
    }

    (mc_version, loader, loader_version)
}

#[derive(Debug, Clone, Default)]
pub struct InstanceCfg {
    pub name: Option<String>,
    pub jvm_args: Vec<String>,
    pub min_memory_mb: Option<u32>,
    pub max_memory_mb: Option<u32>,
}

pub fn parse_instance_cfg(text: &str) -> InstanceCfg {
    let mut cfg = InstanceCfg::default();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            match key {
                "name" => cfg.name = Some(val.to_string()),
                "JvmArgs" => {
                    cfg.jvm_args = val.split_whitespace().map(str::to_string).collect();
                }
                "MinMemAlloc" => {
                    cfg.min_memory_mb = val.parse::<u32>().ok();
                }
                "MaxMemAlloc" => {
                    cfg.max_memory_mb = val.parse::<u32>().ok();
                }
                _ => {}
            }
        }
    }
    cfg
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkLauncherProfile {
    pub name: Option<String>,
    pub version: Option<String>,
    pub mc_version: Option<String>,
    pub game_version: Option<String>,
    pub last_version_id: Option<String>,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    pub java_args: Option<String>,
}

pub fn parse_sklauncher_profile(json_str: &str) -> Result<SkLauncherProfile> {
    serde_json::from_str(json_str).context("Failed to parse SKlauncher profile JSON")
}

// ============================================================================
// Main Archive Importer
// ============================================================================

pub async fn import_modpack_archive(
    storage: &Storage,
    http_client: &reqwest::Client,
    file_path: &Path,
    instance_name_override: Option<String>,
    progress: ProgressReporter,
) -> Result<ModpackImportResult> {
    if !file_path.exists() {
        bail!("Modpack file not found: {}", file_path.display());
    }

    progress.emit("resolving", 0, 1, "Inspecting modpack archive...");

    let fp = file_path.to_path_buf();
    let entry_names = tokio::task::spawn_blocking(move || -> Result<Vec<String>> {
        let file = File::open(&fp)
            .with_context(|| format!("Failed to open archive: {}", fp.display()))?;
        let archive = ZipArchive::new(file)
            .with_context(|| format!("Invalid ZIP/MRPACK archive: {}", fp.display()))?;
        Ok((0..archive.len())
            .filter_map(|i| archive.name_for_index(i).map(str::to_string))
            .collect())
    })
    .await
    .context("Archive inspection task panicked")??;

    let (format, root_prefix) = detect_modpack_format(file_path, &entry_names);

    match format {
        ModpackFormat::Modrinth => {
            import_modrinth_mrpack(
                storage,
                http_client,
                file_path,
                &root_prefix,
                instance_name_override,
                progress,
            )
            .await
        }
        ModpackFormat::CurseForge => {
            import_curseforge_zip(
                storage,
                http_client,
                file_path,
                &root_prefix,
                instance_name_override,
                progress,
            )
            .await
        }
        ModpackFormat::MultiMc | ModpackFormat::SkLauncher => {
            import_multimc_or_sklauncher_zip(
                storage,
                file_path,
                format,
                &root_prefix,
                instance_name_override,
                progress,
            )
            .await
        }
        ModpackFormat::Unknown => {
            bail!(
                "Unrecognized modpack format in '{}'. Expected Modrinth (.mrpack), CurseForge (manifest.json), MultiMC/Prism (mmc-pack.json / instance.cfg), or SKlauncher/mods archive.",
                file_path.display()
            );
        }
    }
}

fn allocate_instance_dir(storage: &Storage, name: &str) -> Result<(String, PathBuf)> {
    let settings = storage.get_settings();
    let id = Uuid::new_v4().to_string();
    let safe_slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let slug = if safe_slug.is_empty() {
        "modpack".to_string()
    } else {
        safe_slug
    };
    let folder_name = format!("{}-{}", slug, &id[..8]);
    let game_dir = PathBuf::from(&settings.instances_dir).join(folder_name);
    fs::create_dir_all(game_dir.join("mods"))
        .with_context(|| format!("Failed to create instance directory: {}", game_dir.display()))?;
    Ok((id, game_dir))
}

fn read_archive_entry_string(file_path: &Path, entry_path: &str) -> Result<Option<String>> {
    let file = File::open(file_path)?;
    let mut archive = ZipArchive::new(file)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let norm = entry.name().replace('\\', "/");
        if norm.eq_ignore_ascii_case(entry_path) {
            let mut content = String::new();
            entry.read_to_string(&mut content)?;
            return Ok(Some(content));
        }
    }
    Ok(None)
}

/// Extracts all archive entries matching any of `prefixes` into `dest_root` safely using `safe_join_relative`.
fn extract_prefixed_entries_sync(
    file_path: &Path,
    dest_root: &Path,
    prefixes: &[String],
    progress: &ProgressReporter,
) -> Result<(usize, Vec<String>)> {
    let file = File::open(file_path)?;
    let mut archive = ZipArchive::new(file)?;
    let total_entries = archive.len();
    let mut copied = 0usize;
    let mut warnings = Vec::new();

    for i in 0..total_entries {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let norm = entry.name().replace('\\', "/");
        let norm_lower = norm.to_ascii_lowercase();

        let matched_rel = prefixes.iter().find_map(|prefix| {
            let p_lower = prefix.to_ascii_lowercase();
            if norm_lower.starts_with(&p_lower) {
                Some(&norm[prefix.len()..])
            } else {
                None
            }
        });

        let Some(rel_path) = matched_rel else {
            continue;
        };
        if rel_path.is_empty() {
            continue;
        }

        let target = match safe_join_relative(dest_root, rel_path) {
            Ok(p) => p,
            Err(e) => {
                warnings.push(format!("Skipped unsafe archive entry '{}': {}", norm, e));
                continue;
            }
        };

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)
            .with_context(|| format!("Failed to create extracted file: {}", target.display()))?;
        io::copy(&mut entry, &mut out)?;
        copied += 1;

        progress.emit_throttled(
            "extracting",
            copied,
            total_entries.max(copied),
            format!("Extracting {}", rel_path),
        );
    }

    Ok((copied, warnings))
}

// ============================================================================
// 1. Modrinth (.mrpack) Importer
// ============================================================================

async fn import_modrinth_mrpack(
    storage: &Storage,
    http_client: &reqwest::Client,
    file_path: &Path,
    root_prefix: &str,
    instance_name_override: Option<String>,
    progress: ProgressReporter,
) -> Result<ModpackImportResult> {
    let index_entry = format!("{}modrinth.index.json", root_prefix);
    let fp = file_path.to_path_buf();
    let ie = index_entry.clone();
    let raw_index = tokio::task::spawn_blocking(move || read_archive_entry_string(&fp, &ie))
        .await
        .context("Failed to read modrinth.index.json")??
        .with_context(|| format!("Missing {} in .mrpack archive", index_entry))?;
    let index = parse_modrinth_index(&raw_index)?;

    let (mc_version, loader, loader_version) = extract_modrinth_loader(&index.dependencies);
    let final_name = instance_name_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| index.name.clone());

    let (id, game_dir) = allocate_instance_dir(storage, &final_name)?;
    let settings = storage.get_settings();
    let concurrency = (settings.concurrent_downloads as usize).max(16);
    let cache_dir = storage.cache_dir();

    // Extract overrides/ and client-overrides/ in spawn_blocking
    progress.emit("extracting", 0, 1, "Extracting modpack overrides...");
    let override_prefixes = vec![
        format!("{}overrides/", root_prefix),
        format!("{}client-overrides/", root_prefix),
    ];
    let fp_ext = file_path.to_path_buf();
    let gd_ext = game_dir.clone();
    let prog_ext = progress.clone();
    let (overrides_copied, mut warnings) = tokio::task::spawn_blocking(move || {
        extract_prefixed_entries_sync(&fp_ext, &gd_ext, &override_prefixes, &prog_ext)
    })
    .await
    .context("Override extraction task panicked")??;

    // Filter out server-only files where env.client == "unsupported"
    let client_files: Vec<ModrinthIndexFile> = index
        .files
        .into_iter()
        .filter(|f| {
            f.env
                .as_ref()
                .and_then(|e| e.client.as_deref())
                .map(|c| !c.eq_ignore_ascii_case("unsupported"))
                .unwrap_or(true)
        })
        .collect();

    let total_files = client_files.len();
    let completed = Arc::new(AtomicUsize::new(0));
    progress.emit(
        "downloading",
        0,
        total_files,
        format!("Downloading {} modpack files...", total_files),
    );

    let download_results = stream::iter(client_files)
        .map(|file_entry| {
            let client = http_client.clone();
            let game_dir = game_dir.clone();
            let cache_dir = cache_dir.clone();
            let progress = progress.clone();
            let completed = completed.clone();
            async move {
                let display_name = Path::new(&file_entry.path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&file_entry.path)
                    .to_string();

                let dest = match safe_join_relative(&game_dir, &file_entry.path) {
                    Ok(p) => p,
                    Err(e) => {
                        let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                        progress.emit("downloading", done, total_files, &display_name);
                        return Err(format!(
                            "Skipped unsafe file path '{}': {}",
                            file_entry.path, e
                        ));
                    }
                };

                if file_entry.downloads.is_empty() {
                    let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                    progress.emit("downloading", done, total_files, &display_name);
                    return Err(format!(
                        "No download URLs provided for '{}'",
                        file_entry.path
                    ));
                }

                let mut last_err = String::new();
                for url in &file_entry.downloads {
                    let cur_done = completed.load(Ordering::Relaxed);
                    match download_file_streaming_cached(
                        &client,
                        url,
                        &dest,
                        file_entry.hashes.sha1.as_deref(),
                        file_entry.hashes.sha512.as_deref(),
                        Some(&cache_dir),
                        Some((&progress, "downloading", cur_done, total_files, &display_name)),
                    )
                    .await
                    {
                        Ok(_) => {
                            let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                            progress.emit("downloading", done, total_files, &display_name);
                            return Ok(());
                        }
                        Err(e) => last_err = e.to_string(),
                    }
                }

                let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                progress.emit("downloading", done, total_files, &display_name);
                Err(format!(
                    "Failed to download '{}': {}",
                    file_entry.path, last_err
                ))
            }
        })
        .buffer_unordered(concurrency)
        .collect::<Vec<_>>()
        .await;

    let mut mods_installed = 0usize;
    for res in download_results {
        match res {
            Ok(()) => mods_installed += 1,
            Err(warn) => warnings.push(warn),
        }
    }

    progress.emit("finalizing", 0, 1, "Saving instance configuration...");

    let instance = Instance {
        id,
        name: final_name,
        mc_version,
        loader,
        loader_version,
        icon_path: None,
        game_dir: game_dir.to_string_lossy().to_string(),
        java_path: None,
        min_memory_mb: None,
        // Auto mode: the launch-time RAM Guard sizes heavy packs from installed mod count.
        max_memory_mb: None,
        jvm_args: Vec::new(),
        gc_profile: settings.default_gc_profile,
        use_hypercraft_agent: settings.enable_hypercraft_agent,
        resolution_width: None,
        resolution_height: None,
        fullscreen: false,
        modpack_source: Some(format!("modrinth:{}", index.name)),
        modpack_version: index.version_id,
        modpack_platform: Some("modrinth".to_string()),
        modpack_project_id: None,
        modpack_file_id: None,
        play_time_seconds: 0,
        created_at: Utc::now().to_rfc3339(),
        last_played_at: None,
    };

    let saved = storage.add_instance(instance)?;
    progress.emit(
        "done",
        total_files,
        total_files,
        format!("Imported {} ({} mods)", saved.name, mods_installed),
    );

    Ok(ModpackImportResult {
        instance: saved,
        format: ModpackFormat::Modrinth,
        mods_installed,
        overrides_copied,
        warnings,
    })
}

// ============================================================================
// 2. CurseForge (.zip with manifest.json) Importer
// ============================================================================

#[derive(Debug, Clone)]
struct ResolvedCfMeta {
    filename: Option<String>,
    candidate_urls: Vec<String>,
    mod_title_hint: Option<String>,
    target_subdir: &'static str,
}

/// Maps a CurseForge Core API `classId` to the target instance subdirectory.
pub fn curseforge_class_id_to_subdir(class_id: u64) -> &'static str {
    match class_id {
        12 => "resourcepacks",
        6552 => "shaderpacks",
        6945 => "datapacks",
        6 => "mods",
        _ => "mods",
    }
}

/// Maps CFWidget project JSON (`type` and `urls.curseforge`) to the target instance subdirectory.
pub fn cfwidget_meta_to_subdir(json: &serde_json::Value) -> &'static str {
    if let Some(t) = json.get("type").and_then(|v| v.as_str()) {
        let lower = t.trim().to_ascii_lowercase();
        if lower.contains("resource pack") || lower.contains("texture pack") {
            return "resourcepacks";
        }
        if lower.contains("shader") {
            return "shaderpacks";
        }
        if lower.contains("data pack") || lower.contains("datapack") {
            return "datapacks";
        }
        if lower == "mods" || lower == "mod" {
            return "mods";
        }
    }

    if let Some(url) = json
        .get("urls")
        .and_then(|u| u.get("curseforge"))
        .and_then(|v| v.as_str())
    {
        let lower = url.to_ascii_lowercase();
        if lower.contains("/texture-packs/") || lower.contains("/resource-packs/") {
            return "resourcepacks";
        }
        if lower.contains("/shaders/") {
            return "shaderpacks";
        }
        if lower.contains("/data-packs/") {
            return "datapacks";
        }
    }

    "mods"
}

/// Inspects a `.zip` archive's entries to classify non-mod assets (resourcepacks, shaderpacks, datapacks).
/// Returns `None` if the ZIP contains a mod descriptor or cannot be classified as a non-mod asset.
/// Precedence: `pack.mcmeta` + `assets/` (`resourcepacks`) takes precedence over `shaders/` because
/// UI resourcepacks like CoffeeGUI bundle vanilla core shaders under `assets/minecraft/shaders/`.
pub fn classify_zip_asset(path: &Path) -> Option<&'static str> {
    let file = File::open(path).ok()?;
    let archive = ZipArchive::new(file).ok()?;

    let mut has_pack_mcmeta = false;
    let mut has_assets = false;
    let mut has_data = false;
    let mut has_shaders = false;

    for i in 0..archive.len() {
        let Some(raw_name) = archive.name_for_index(i) else {
            continue;
        };
        let norm = raw_name
            .replace('\\', "/")
            .trim_start_matches("./")
            .to_ascii_lowercase();

        // If any mod descriptor exists, it is a real mod — never move it out of mods/
        if norm == "meta-inf/mods.toml"
            || norm == "meta-inf/neoforge.mods.toml"
            || norm == "fabric.mod.json"
            || norm == "quilt.mod.json"
        {
            return None;
        }

        if norm == "pack.mcmeta"
            || (norm.ends_with("/pack.mcmeta") && norm.matches('/').count() == 1)
        {
            has_pack_mcmeta = true;
        }

        if norm.starts_with("assets/")
            || (norm.contains("/assets/") && norm.split('/').nth(1) == Some("assets"))
        {
            has_assets = true;
        }

        if norm.starts_with("data/")
            || (norm.contains("/data/") && norm.split('/').nth(1) == Some("data"))
        {
            has_data = true;
        }

        if norm.starts_with("shaders/")
            || (norm.contains("/shaders/")
                && !norm.starts_with("assets/")
                && norm.split('/').nth(1) == Some("shaders"))
            || norm.ends_with(".fsh")
            || norm.ends_with(".vsh")
            || norm.ends_with(".gsh")
        {
            has_shaders = true;
        }
    }

    if has_pack_mcmeta && has_assets {
        Some("resourcepacks")
    } else if has_shaders {
        Some("shaderpacks")
    } else if has_pack_mcmeta && has_data {
        Some("datapacks")
    } else if has_pack_mcmeta {
        Some("resourcepacks")
    } else {
        None
    }
}

fn move_file_safe(src: &Path, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    if fs::rename(src, dest).is_ok() {
        return Ok(());
    }
    fs::copy(src, dest).with_context(|| {
        format!(
            "Failed to copy file {} -> {}",
            src.display(),
            dest.display()
        )
    })?;
    let _ = fs::remove_file(src);
    Ok(())
}

/// Auto-heals misplaced CurseForge resourcepacks, shaderpacks, and datapacks inside `<game_dir>/mods/*.zip`.
/// If any resourcepacks were moved and `<game_dir>/config/defaultoptions/options.txt` exists,
/// restores its `resourcePacks:[...]` entries (in exact order) into `<game_dir>/options.txt`.
pub fn repair_instance_assets(game_dir: &Path) -> Result<Vec<String>> {
    let mut actions = Vec::new();
    let mods_dir = game_dir.join("mods");
    if !mods_dir.is_dir() {
        return Ok(actions);
    }

    let mut moved_resourcepacks = 0usize;

    let entries = fs::read_dir(&mods_dir)
        .with_context(|| format!("Failed to scan mods dir: {}", mods_dir.display()))?;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()).map(str::to_string) else {
            continue;
        };
        if !fname.to_ascii_lowercase().ends_with(".zip") {
            continue;
        }

        if let Some(target_subdir) = classify_zip_asset(&path) {
            let dest_dir = game_dir.join(target_subdir);
            let dest = safe_join_relative(&dest_dir, &fname)?;
            move_file_safe(&path, &dest)?;
            if target_subdir == "resourcepacks" {
                moved_resourcepacks += 1;
            }
            actions.push(format!(
                "Moved '{}' from mods/ to {}/",
                fname, target_subdir
            ));
        }
    }

    // If resourcepacks were moved, restore resourcePacks:[...] from config/defaultoptions/options.txt
    if moved_resourcepacks > 0 {
        let default_opts_path = game_dir
            .join("config")
            .join("defaultoptions")
            .join("options.txt");
        let user_opts_path = game_dir.join("options.txt");

        if default_opts_path.is_file() && user_opts_path.is_file() {
            if let Ok(restored) =
                restore_resource_packs_in_options(game_dir, &default_opts_path, &user_opts_path)
            {
                if restored {
                    actions.push(
                        "Restored resourcePacks order in options.txt from config/defaultoptions/options.txt"
                            .to_string(),
                    );
                }
            }
        }
    }

    Ok(actions)
}

fn parse_resource_packs_line(content: &str) -> Option<Vec<String>> {
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("resourcePacks:") {
            let trimmed = rest.trim();
            if let Ok(list) = serde_json::from_str::<Vec<String>>(trimmed) {
                return Some(list);
            }
        }
    }
    None
}

fn restore_resource_packs_in_options(
    game_dir: &Path,
    default_opts_path: &Path,
    user_opts_path: &Path,
) -> Result<bool> {
    let default_content = fs::read_to_string(default_opts_path)?;
    let Some(default_packs) = parse_resource_packs_line(&default_content) else {
        return Ok(false);
    };

    let user_content = fs::read_to_string(user_opts_path)?;
    let existing_packs = parse_resource_packs_line(&user_content).unwrap_or_default();
    let rp_dir = game_dir.join("resourcepacks");

    // Preserve exact order from defaultoptions/options.txt (keeping non-file entries and existing files)
    let mut merged: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for pack in default_packs {
        let should_keep = if let Some(fname) = pack.strip_prefix("file/") {
            rp_dir.join(fname).exists()
        } else {
            true
        };
        if should_keep && seen.insert(pack.clone()) {
            merged.push(pack);
        }
    }

    // Append any extra packs the user already had enabled in options.txt
    for pack in existing_packs {
        if seen.insert(pack.clone()) {
            merged.push(pack);
        }
    }

    let serialized = serde_json::to_string(&merged)?;
    let new_line = format!("resourcePacks:{}", serialized);

    let line_ending = if user_content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let mut found = false;
    let mut out_lines: Vec<String> = Vec::new();
    for line in user_content.lines() {
        if line.starts_with("resourcePacks:") {
            out_lines.push(new_line.clone());
            found = true;
        } else {
            out_lines.push(line.to_string());
        }
    }
    if !found {
        out_lines.push(new_line);
    }

    let mut final_text = out_lines.join(line_ending);
    if user_content.ends_with('\n') {
        final_text.push_str(line_ending);
    }

    fs::write(user_opts_path, final_text)?;
    Ok(true)
}

fn cf_cache_dir(cache_dir: &Path, project_id: u64, file_id: u64) -> PathBuf {
    cache_dir
        .join("mods")
        .join("cf")
        .join(format!("{}-{}", project_id, file_id))
}

/// Checks if a CurseForge (project_id, file_id) file is already cached locally,
/// returning `(cached_path, filename, target_subdir)`.
fn find_cached_cf_mod(
    cache_dir: &Path,
    project_id: u64,
    file_id: u64,
) -> Option<(PathBuf, String, &'static str)> {
    let base = cf_cache_dir(cache_dir, project_id, file_id);

    // 1. Check subdir-aware cache layout: cf/<project>-<file>/<subdir>/<filename>
    for subdir in &["resourcepacks", "shaderpacks", "datapacks", "mods"] {
        let sub_path = base.join(subdir);
        if let Ok(entries) = fs::read_dir(&sub_path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    let fname_opt = p.file_name().and_then(|s| s.to_str()).map(str::to_string);
                    if let Some(fname) = fname_opt {
                        if fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false) {
                            let resolved_sub = if *subdir == "mods"
                                && fname.to_ascii_lowercase().ends_with(".zip")
                            {
                                classify_zip_asset(&p).unwrap_or("mods")
                            } else {
                                *subdir
                            };
                            return Some((p, fname, resolved_sub));
                        }
                    }
                }
            }
        }
    }

    // 2. Backwards-compatible flat cache layout: cf/<project>-<file>/<filename>
    let entries = fs::read_dir(&base).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            let fname_opt = p.file_name().and_then(|s| s.to_str()).map(str::to_string);
            if let Some(fname) = fname_opt {
                if fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false) {
                    let subdir = if fname.to_ascii_lowercase().ends_with(".zip") {
                        classify_zip_asset(&p).unwrap_or("mods")
                    } else {
                        "mods"
                    };
                    return Some((p, fname, subdir));
                }
            }
        }
    }
    None
}

async fn import_curseforge_zip(
    storage: &Storage,
    http_client: &reqwest::Client,
    file_path: &Path,
    root_prefix: &str,
    instance_name_override: Option<String>,
    progress: ProgressReporter,
) -> Result<ModpackImportResult> {
    let manifest_entry = format!("{}manifest.json", root_prefix);
    let fp = file_path.to_path_buf();
    let me = manifest_entry.clone();
    let raw_manifest = tokio::task::spawn_blocking(move || read_archive_entry_string(&fp, &me))
        .await
        .context("Failed to read CurseForge manifest.json")??
        .with_context(|| format!("Missing {} in CurseForge archive", manifest_entry))?;
    let manifest = parse_curseforge_manifest(&raw_manifest)?;

    let (loader, loader_version) = extract_curseforge_loader(&manifest.minecraft.mod_loaders);
    let final_name = instance_name_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| manifest.name.clone());

    let (id, game_dir) = allocate_instance_dir(storage, &final_name)?;
    let settings = storage.get_settings();
    let concurrency = (settings.concurrent_downloads as usize).max(16);
    let cache_dir = storage.cache_dir();

    // Extract overrides folder in spawn_blocking
    progress.emit("extracting", 0, 1, "Extracting CurseForge overrides...");
    let overrides_folder = manifest.overrides.trim_matches('/');
    let override_prefix = if overrides_folder.is_empty() {
        format!("{}overrides/", root_prefix)
    } else {
        format!("{}{}/", root_prefix, overrides_folder)
    };
    let fp_ext = file_path.to_path_buf();
    let gd_ext = game_dir.clone();
    let prog_ext = progress.clone();
    let (overrides_copied, mut warnings) = tokio::task::spawn_blocking(move || {
        extract_prefixed_entries_sync(&fp_ext, &gd_ext, &[override_prefix], &prog_ext)
    })
    .await
    .context("Override extraction task panicked")??;

    let cf_api_key = crate::modpack::curseforge::resolve_curseforge_api_key(storage);

    let total_files = manifest.files.len();
    let mc_version = manifest.minecraft.version.clone();

    // Partition into already-cached vs uncached files
    let mut cached_hits: Vec<(PathBuf, String, &'static str)> = Vec::new();
    let mut uncached_files: Vec<CurseForgeFile> = Vec::new();
    for cf_file in manifest.files {
        if let Some(hit) = find_cached_cf_mod(&cache_dir, cf_file.project_id, cf_file.file_id) {
            cached_hits.push(hit);
        } else {
            uncached_files.push(cf_file);
        }
    }

    // Link/copy cached CurseForge files into their proper subdirectories in spawn_blocking
    let mut mods_installed = 0usize;
    if !cached_hits.is_empty() {
        let gd = game_dir.clone();
        let linked = tokio::task::spawn_blocking(move || -> usize {
            let mut count = 0usize;
            for (src, fname, subdir) in cached_hits {
                let target_dir = gd.join(subdir);
                if let Ok(dest) = safe_join_relative(&target_dir, &fname) {
                    if link_or_copy(&src, &dest).is_ok() {
                        count += 1;
                    }
                }
            }
            count
        })
        .await
        .unwrap_or(0);
        mods_installed += linked;
    }

    // Batch-resolve uncached CurseForge metadata in parallel
    let mut resolved_map: HashMap<u64, ResolvedCfMeta> = HashMap::new();
    if !uncached_files.is_empty() {
        progress.emit(
            "resolving",
            0,
            uncached_files.len(),
            format!("Resolving {} CurseForge files...", uncached_files.len()),
        );

        // 1. Batch POST /v1/mods/files + /v1/mods (for classId) if CURSEFORGE_API_KEY is present
        if let Some(ref key) = cf_api_key {
            let file_ids: Vec<u64> = uncached_files.iter().map(|f| f.file_id).collect();
            let project_ids: Vec<u64> = uncached_files
                .iter()
                .map(|f| f.project_id)
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            if let Ok(batch) =
                batch_resolve_curseforge_api(http_client, key, &file_ids, &project_ids).await
            {
                resolved_map.extend(batch);
            }
        }

        // 2. For any remaining unresolved files, resolve unique projectIDs in parallel via CFWidget
        let unresolved_projects: Vec<u64> = uncached_files
            .iter()
            .filter(|f| !resolved_map.contains_key(&f.file_id))
            .map(|f| f.project_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        if !unresolved_projects.is_empty() {
            let total_proj = unresolved_projects.len();
            let resolved_proj_count = Arc::new(AtomicUsize::new(0));
            let project_jsons: HashMap<u64, serde_json::Value> = stream::iter(unresolved_projects)
                .map(|pid| {
                    let client = http_client.clone();
                    let prog = progress.clone();
                    let counter = resolved_proj_count.clone();
                    async move {
                        let val = fetch_cfwidget_project(&client, pid).await;
                        let done = counter.fetch_add(1, Ordering::Relaxed) + 1;
                        prog.emit_throttled(
                            "resolving",
                            done,
                            total_proj,
                            format!("Resolved {}/{} CurseForge projects", done, total_proj),
                        );
                        (pid, val)
                    }
                })
                .buffer_unordered(concurrency.min(CFWIDGET_MAX_CONCURRENCY))
                .filter_map(|(pid, opt)| async move { opt.map(|v| (pid, v)) })
                .collect()
                .await;

            for cf_file in &uncached_files {
                if resolved_map.contains_key(&cf_file.file_id) {
                    continue;
                }
                if let Some(json) = project_jsons.get(&cf_file.project_id) {
                    let mod_title_hint = json
                        .get("title")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    let target_subdir = cfwidget_meta_to_subdir(json);

                    let mut filename: Option<String> = None;
                    let mut candidate_urls: Vec<String> = Vec::new();
                    if let Some(files) = json.get("files").and_then(|v| v.as_array()) {
                        for f in files {
                            if f.get("id").and_then(|v| v.as_u64()) == Some(cf_file.file_id) {
                                if let Some(fname) = f.get("name").and_then(|v| v.as_str()) {
                                    filename = Some(fname.to_string());
                                    candidate_urls
                                        .extend(build_forgecdn_urls(cf_file.file_id, fname));
                                }
                                break;
                            }
                        }
                    }

                    resolved_map.insert(
                        cf_file.file_id,
                        ResolvedCfMeta {
                            filename,
                            candidate_urls,
                            mod_title_hint,
                            target_subdir,
                        },
                    );
                }
            }
        }
    }

    // Download all uncached files concurrently
    let completed = Arc::new(AtomicUsize::new(mods_installed));
    progress.emit(
        "downloading",
        mods_installed,
        total_files,
        format!("Downloading {} CurseForge files...", uncached_files.len()),
    );

    let resolved_arc = Arc::new(resolved_map);
    let download_results = stream::iter(uncached_files)
        .map(|cf_file| {
            let client = http_client.clone();
            let game_dir = game_dir.clone();
            let cache_dir = cache_dir.clone();
            let mc_ver = mc_version.clone();
            let resolved = resolved_arc.clone();
            let progress = progress.clone();
            let completed = completed.clone();
            async move {
                let meta = resolved.get(&cf_file.file_id).cloned();
                let res = download_resolved_curseforge_file(
                    &client,
                    &game_dir,
                    &cache_dir,
                    cf_file.project_id,
                    cf_file.file_id,
                    meta,
                    &mc_ver,
                    loader,
                    &progress,
                    &completed,
                    total_files,
                )
                .await;
                let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                let label = format!("CF {}/{}", cf_file.project_id, cf_file.file_id);
                progress.emit("downloading", done, total_files, label);
                res
            }
        })
        .buffer_unordered(concurrency)
        .collect::<Vec<_>>()
        .await;

    for res in download_results {
        match res {
            Ok(()) => mods_installed += 1,
            Err(warn) => warnings.push(warn),
        }
    }

    progress.emit("finalizing", 0, 1, "Saving instance configuration...");

    let instance = Instance {
        id,
        name: final_name,
        mc_version,
        loader,
        loader_version,
        icon_path: None,
        game_dir: game_dir.to_string_lossy().to_string(),
        java_path: None,
        min_memory_mb: None,
        // Auto mode: the launch-time RAM Guard sizes heavy packs from installed mod count.
        max_memory_mb: None,
        jvm_args: Vec::new(),
        gc_profile: settings.default_gc_profile,
        use_hypercraft_agent: settings.enable_hypercraft_agent,
        resolution_width: None,
        resolution_height: None,
        fullscreen: false,
        modpack_source: Some(format!("curseforge:{}", manifest.name)),
        modpack_version: manifest.version,
        modpack_platform: Some("curseforge".to_string()),
        modpack_project_id: None,
        modpack_file_id: None,
        play_time_seconds: 0,
        created_at: Utc::now().to_rfc3339(),
        last_played_at: None,
    };

    let saved = storage.add_instance(instance)?;
    progress.emit(
        "done",
        total_files,
        total_files,
        format!("Imported {} ({} mods)", saved.name, mods_installed),
    );

    Ok(ModpackImportResult {
        instance: saved,
        format: ModpackFormat::CurseForge,
        mods_installed,
        overrides_copied,
        warnings,
    })
}

/// Batch resolves CurseForge files via `POST /v1/mods/files` and mod `classId` via `POST /v1/mods`.
async fn batch_resolve_curseforge_api(
    http_client: &reqwest::Client,
    api_key: &str,
    file_ids: &[u64],
    project_ids: &[u64],
) -> Result<HashMap<u64, ResolvedCfMeta>> {
    // 1. Fetch classId per modId so resourcepacks (12), shaderpacks (6552), datapacks (6945) route properly
    let mut class_map: HashMap<u64, &'static str> = HashMap::new();
    for chunk in project_ids.chunks(100) {
        let body = serde_json::json!({ "modIds": chunk });
        if let Ok(r) = http_client
            .post("https://api.curseforge.com/v1/mods")
            .header("x-api-key", api_key)
            .timeout(METADATA_TIMEOUT)
            .json(&body)
            .send()
            .await
        {
            if r.status().is_success() {
                if let Ok(json) = r.json::<serde_json::Value>().await {
                    if let Some(arr) = json.get("data").and_then(|v| v.as_array()) {
                        for item in arr {
                            if let (Some(mid), Some(cid)) = (
                                item.get("id").and_then(|v| v.as_u64()),
                                item.get("classId").and_then(|v| v.as_u64()),
                            ) {
                                class_map.insert(mid, curseforge_class_id_to_subdir(cid));
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Batch resolve file metadata
    let mut map = HashMap::new();
    for chunk in file_ids.chunks(100) {
        let body = serde_json::json!({ "fileIds": chunk });
        for attempt in 0..=MAX_RETRIES {
            let resp = http_client
                .post("https://api.curseforge.com/v1/mods/files")
                .header("x-api-key", api_key)
                .timeout(METADATA_TIMEOUT)
                .json(&body)
                .send()
                .await;

            if let Ok(r) = resp {
                if r.status().is_success() {
                    if let Ok(json) = r.json::<serde_json::Value>().await {
                        if let Some(arr) = json.get("data").and_then(|v| v.as_array()) {
                            for item in arr {
                                let Some(fid) = item.get("id").and_then(|v| v.as_u64()) else {
                                    continue;
                                };
                                let mod_id = item.get("modId").and_then(|v| v.as_u64());
                                let target_subdir = mod_id
                                    .and_then(|mid| class_map.get(&mid).copied())
                                    .unwrap_or("mods");

                                let filename = item
                                    .get("fileName")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string);
                                let mut urls = Vec::new();
                                if let Some(dl) = item.get("downloadUrl").and_then(|v| v.as_str()) {
                                    if !dl.trim().is_empty() {
                                        urls.push(dl.to_string());
                                    }
                                }
                                if let Some(ref fname) = filename {
                                    urls.extend(build_forgecdn_urls(fid, fname));
                                }
                                map.insert(
                                    fid,
                                    ResolvedCfMeta {
                                        filename,
                                        candidate_urls: urls,
                                        mod_title_hint: None,
                                        target_subdir,
                                    },
                                );
                            }
                        }
                    }
                    break;
                }
            }
            if attempt < MAX_RETRIES {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
    Ok(map)
}

pub async fn fetch_cfwidget_project(
    http_client: &reqwest::Client,
    project_id: u64,
) -> Option<serde_json::Value> {
    let url = format!("https://api.cfwidget.com/{}", project_id);
    for attempt in 0..CFWIDGET_MAX_ATTEMPTS {
        if let Ok(resp) = http_client.get(&url).timeout(METADATA_TIMEOUT).send().await {
            let status = resp.status();
            // CFWidget returns 202 Accepted (`{"error":"in_queue"}`) while scraping an uncached project.
            // Treat 202, 429, and 5xx as retryable rather than accepting an empty/queued payload.
            if status == reqwest::StatusCode::ACCEPTED
                || status == reqwest::StatusCode::TOO_MANY_REQUESTS
                || status.is_server_error()
            {
                if attempt + 1 < CFWIDGET_MAX_ATTEMPTS {
                    let wait_ms = match attempt {
                        0 => 1500,
                        1 => 2500,
                        _ => 4000,
                    };
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                }
                continue;
            }
            if status.is_success() {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    let has_files = json
                        .get("files")
                        .and_then(|v| v.as_array())
                        .map(|arr| !arr.is_empty())
                        .unwrap_or(false);
                    if has_files {
                        return Some(json);
                    }
                    // Queued or partial response without `files` -> retry after short wait
                    if attempt + 1 < CFWIDGET_MAX_ATTEMPTS {
                        tokio::time::sleep(Duration::from_millis(1500 * (attempt as u64 + 1))).await;
                        continue;
                    }
                    return Some(json);
                }
            }
        }
        if attempt + 1 < CFWIDGET_MAX_ATTEMPTS {
            tokio::time::sleep(Duration::from_millis(800 * (attempt as u64 + 1))).await;
        }
    }
    None
}

fn encode_filename_for_url(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub fn build_forgecdn_urls(file_id: u64, filename: &str) -> Vec<String> {
    let high = file_id / 1000;
    let low = file_id % 1000;
    let encoded = encode_filename_for_url(filename);
    vec![
        format!("https://edge.forgecdn.net/files/{}/{}/{}", high, low, encoded),
        format!(
            "https://mediafilez.forgecdn.net/files/{}/{}/{}",
            high, low, encoded
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
async fn download_resolved_curseforge_file(
    http_client: &reqwest::Client,
    game_dir: &Path,
    cache_dir: &Path,
    project_id: u64,
    file_id: u64,
    meta: Option<ResolvedCfMeta>,
    mc_version: &str,
    loader: ModLoader,
    progress: &ProgressReporter,
    completed: &AtomicUsize,
    total_files: usize,
) -> std::result::Result<(), String> {
    let (candidate_urls, resolved_filename, mod_title_hint, initial_subdir) = match meta {
        Some(m) => (m.candidate_urls, m.filename, m.mod_title_hint, m.target_subdir),
        None => (Vec::new(), None, None, "mods"),
    };

    // Re-imports and packs that ship restricted mods inside `overrides/` already have the exact
    // file in place. Keep it instead of downloading again (or emitting a misleading warning).
    if let Some(ref filename) = resolved_filename {
        if let Ok(existing) = safe_join_relative(&game_dir.join(initial_subdir), filename) {
            if existing
                .metadata()
                .map(|m| m.is_file() && m.len() > 0)
                .unwrap_or(false)
            {
                return Ok(());
            }
        }
    }

    if !candidate_urls.is_empty() {
        let filename = resolved_filename
            .clone()
            .unwrap_or_else(|| format!("cf-{}-{}.jar", project_id, file_id));
        let target_dir = game_dir.join(initial_subdir);
        if let Ok(mut dest) = safe_join_relative(&target_dir, &filename) {
            for url in &candidate_urls {
                let cur = completed.load(Ordering::Relaxed);
                if download_file_streaming_cached(
                    http_client,
                    url,
                    &dest,
                    None,
                    None,
                    Some(cache_dir),
                    Some((progress, "downloading", cur, total_files, &filename)),
                )
                .await
                .is_ok()
                {
                    let mut effective_subdir = initial_subdir;

                    // ZIP content inspection fallback: re-route non-mod .zip assets if landed in mods/
                    if effective_subdir == "mods" && filename.to_ascii_lowercase().ends_with(".zip")
                    {
                        let check_path = dest.clone();
                        if let Ok(Some(detected)) =
                            tokio::task::spawn_blocking(move || classify_zip_asset(&check_path))
                                .await
                        {
                            let new_dir = game_dir.join(detected);
                            if let Ok(new_dest) = safe_join_relative(&new_dir, &filename) {
                                let old_dest = dest.clone();
                                let moved_dest = new_dest.clone();
                                if tokio::task::spawn_blocking(move || {
                                    move_file_safe(&old_dest, &moved_dest)
                                })
                                .await
                                .map(|r| r.is_ok())
                                .unwrap_or(false)
                                {
                                    dest = new_dest;
                                    effective_subdir = detected;
                                }
                            }
                        }
                    }

                    // Cache under cf/<project_id>-<file_id>/<effective_subdir>/<filename>
                    let cf_dir = cf_cache_dir(cache_dir, project_id, file_id).join(effective_subdir);
                    if let Ok(cf_dest) = safe_join_relative(&cf_dir, &filename) {
                        let d_src = dest.clone();
                        let _ = tokio::task::spawn_blocking(move || link_or_copy(&d_src, &cf_dest))
                            .await;
                    }
                    return Ok(());
                }
            }
        }
    }

    // Fallback to Modrinth search when we have a mod title hint
    if let Some(ref title) = mod_title_hint {
        let fallback_dir = game_dir.join(initial_subdir);
        if let Ok(downloaded_dest) = try_modrinth_fallback(
            http_client,
            &fallback_dir,
            cache_dir,
            title,
            mc_version,
            loader,
        )
        .await
        {
            if let Some(fname) = downloaded_dest.file_name().and_then(|s| s.to_str()) {
                let cf_dir = cf_cache_dir(cache_dir, project_id, file_id).join(initial_subdir);
                if let Ok(cf_dest) = safe_join_relative(&cf_dir, fname) {
                    let _ = tokio::task::spawn_blocking(move || {
                        link_or_copy(&downloaded_dest, &cf_dest)
                    })
                    .await;
                }
            }
            return Ok(());
        }
    }

    let label = mod_title_hint
        .map(|t| format!("'{}' (ProjectID: {}, FileID: {})", t, project_id, file_id))
        .unwrap_or_else(|| format!("ProjectID: {}, FileID: {}", project_id, file_id));

    Err(format!(
        "Could not auto-download CurseForge mod {} — distribution may be restricted or requires CURSEFORGE_API_KEY. Download manually: https://www.curseforge.com/projects/{}/files/{}",
        label, project_id, file_id
    ))
}

async fn try_modrinth_fallback(
    http_client: &reqwest::Client,
    mods_dir: &Path,
    cache_dir: &Path,
    title: &str,
    mc_version: &str,
    loader: ModLoader,
) -> Result<PathBuf> {
    let search_res = tokio::time::timeout(
        METADATA_TIMEOUT,
        crate::modpack::modrinth::search_modrinth(
            http_client,
            title,
            Some("mod"),
            Some(mc_version),
            Some(loader),
            Some(3),
            Some(0),
        ),
    )
    .await
    .context("Modrinth fallback search timed out")??;

    let title_lower = title.trim().to_ascii_lowercase();
    let best = search_res.hits.into_iter().find(|hit| {
        let h_title = hit.title.trim().to_ascii_lowercase();
        let h_slug = hit.slug.trim().to_ascii_lowercase();
        h_title == title_lower || h_slug == title_lower.replace(' ', "-")
    });

    let Some(hit) = best else {
        bail!("No high-confidence Modrinth match for {}", title);
    };

    let versions = tokio::time::timeout(
        METADATA_TIMEOUT,
        crate::modpack::modrinth::get_modrinth_versions(
            http_client,
            &hit.project_id,
            Some(mc_version),
            Some(loader),
        ),
    )
    .await
    .context("Modrinth fallback version query timed out")??;

    let ver = versions
        .into_iter()
        .next()
        .context("No compatible Modrinth version found")?;

    let file = ver
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| ver.files.first())
        .context("Modrinth version has no files")?;

    let dest = safe_join_relative(mods_dir, &file.filename)?;
    download_file_streaming_cached(
        http_client,
        &file.url,
        &dest,
        file.sha1.as_deref(),
        file.sha512.as_deref(),
        Some(cache_dir),
        None,
    )
    .await?;

    Ok(dest)
}

// ============================================================================
// 3. MultiMC / Prism / SKlauncher Importer
// ============================================================================

async fn import_multimc_or_sklauncher_zip(
    storage: &Storage,
    file_path: &Path,
    format: ModpackFormat,
    root_prefix: &str,
    instance_name_override: Option<String>,
    progress: ProgressReporter,
) -> Result<ModpackImportResult> {
    let settings = storage.get_settings();
    let fp = file_path.to_path_buf();
    let rp = root_prefix.to_string();
    let prog = progress.clone();

    let (
        final_name,
        mc_version,
        loader,
        loader_version,
        jvm_args,
        min_memory_mb,
        max_memory_mb,
        modpack_version,
    ) = tokio::task::spawn_blocking(move || -> Result<_> {
        let default_name = fp
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported Modpack")
            .to_string();

        let mut name = default_name;
        let mut mc_version = "1.20.4".to_string();
        let mut loader = ModLoader::Vanilla;
        let mut loader_version: Option<String> = None;
        let mut jvm_args: Vec<String> = Vec::new();
        let mut min_memory_mb: Option<u32> = None;
        let mut max_memory_mb: Option<u32> = None;
        let mut modpack_version: Option<String> = None;

        let mmc_entry = format!("{}mmc-pack.json", rp);
        if let Some(raw_mmc) = read_archive_entry_string(&fp, &mmc_entry)? {
            if let Ok(pack) = parse_mmc_pack(&raw_mmc) {
                let (mc, ldr, ldr_ver) = extract_mmc_loader(&pack);
                mc_version = mc;
                loader = ldr;
                loader_version = ldr_ver;
            }
        }

        let cfg_entry = format!("{}instance.cfg", rp);
        if let Some(raw_cfg) = read_archive_entry_string(&fp, &cfg_entry)? {
            let cfg = parse_instance_cfg(&raw_cfg);
            if let Some(n) = cfg.name {
                name = n;
            }
            if !cfg.jvm_args.is_empty() {
                jvm_args = cfg.jvm_args;
            }
            if cfg.min_memory_mb.is_some() {
                min_memory_mb = cfg.min_memory_mb;
            }
            if cfg.max_memory_mb.is_some() {
                max_memory_mb = cfg.max_memory_mb;
            }
        }

        for candidate in &["sklauncher.json", "profile.json"] {
            let entry = format!("{}{}", rp, candidate);
            if let Some(raw_sk) = read_archive_entry_string(&fp, &entry)? {
                if let Ok(profile) = parse_sklauncher_profile(&raw_sk) {
                    if let Some(n) = profile.name {
                        name = n;
                    }
                    if let Some(v) = profile
                        .mc_version
                        .or(profile.game_version)
                        .or(profile.last_version_id)
                    {
                        mc_version = v;
                    }
                    if let Some(l) = profile.loader {
                        let (parsed_loader, parsed_ver) = parse_loader_id_string(&l);
                        loader = parsed_loader;
                        loader_version = profile.loader_version.or(parsed_ver);
                    } else if profile.loader_version.is_some() {
                        loader_version = profile.loader_version;
                    }
                    if let Some(args) = profile.java_args {
                        jvm_args = args.split_whitespace().map(str::to_string).collect();
                    }
                    if profile.version.is_some() {
                        modpack_version = profile.version;
                    }
                }
                break;
            }
        }

        let final_name = instance_name_override
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or(name);

        Ok((
            final_name,
            mc_version,
            loader,
            loader_version,
            jvm_args,
            min_memory_mb,
            max_memory_mb,
            modpack_version,
        ))
    })
    .await
    .context("Metadata parsing task panicked")??;

    let (id, game_dir) = allocate_instance_dir(storage, &final_name)?;

    progress.emit("extracting", 0, 1, "Extracting instance files...");
    let fp2 = file_path.to_path_buf();
    let rp2 = root_prefix.to_string();
    let gd2 = game_dir.clone();
    let (mods_installed, overrides_copied, warnings) =
        tokio::task::spawn_blocking(move || -> Result<(usize, usize, Vec<String>)> {
            let file = File::open(&fp2)?;
            let mut archive = ZipArchive::new(file)?;
            let total_entries = archive.len();
            let mut mods_installed = 0usize;
            let mut overrides_copied = 0usize;
            let mut warnings = Vec::new();

            let mc_dot_prefix = format!("{}.minecraft/", rp2);
            let mc_plain_prefix = format!("{}minecraft/", rp2);

            let allowed_direct_roots = [
                "mods/",
                "config/",
                "defaultconfigs/",
                "shaderpacks/",
                "resourcepacks/",
                "saves/",
                "kubejs/",
                "scripts/",
                "datapacks/",
                "options.txt",
                "optionsof.txt",
                "servers.dat",
            ];

            for i in 0..total_entries {
                let mut entry = archive.by_index(i)?;
                if entry.is_dir() {
                    continue;
                }
                let norm = entry.name().replace('\\', "/");
                let norm_lower = norm.to_ascii_lowercase();

                let rel_opt: Option<&str> =
                    if norm_lower.starts_with(&mc_dot_prefix.to_ascii_lowercase()) {
                        Some(&norm[mc_dot_prefix.len()..])
                    } else if norm_lower.starts_with(&mc_plain_prefix.to_ascii_lowercase()) {
                        Some(&norm[mc_plain_prefix.len()..])
                    } else if let Some(after_root) = norm.strip_prefix(&rp2) {
                        let after_lower = after_root.to_ascii_lowercase();
                        if allowed_direct_roots
                            .iter()
                            .any(|p| after_lower == *p || after_lower.starts_with(p))
                        {
                            Some(after_root)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                let Some(rel_path) = rel_opt else {
                    continue;
                };
                if rel_path.is_empty() {
                    continue;
                }

                let target = match safe_join_relative(&gd2, rel_path) {
                    Ok(p) => p,
                    Err(e) => {
                        warnings.push(format!("Skipped unsafe archive entry '{}': {}", norm, e));
                        continue;
                    }
                };

                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out = File::create(&target)?;
                io::copy(&mut entry, &mut out)?;

                let rel_lower = rel_path.to_ascii_lowercase();
                if rel_lower.starts_with("mods/")
                    && (rel_lower.ends_with(".jar") || rel_lower.ends_with(".jar.disabled"))
                {
                    mods_installed += 1;
                } else {
                    overrides_copied += 1;
                }

                prog.emit_throttled(
                    "extracting",
                    mods_installed + overrides_copied,
                    total_entries,
                    format!("Extracting {}", rel_path),
                );
            }

            Ok((mods_installed, overrides_copied, warnings))
        })
        .await
        .context("Archive extraction task panicked")??;

    progress.emit("finalizing", 0, 1, "Saving instance configuration...");

    let source_prefix = match format {
        ModpackFormat::MultiMc => "multimc",
        ModpackFormat::SkLauncher => "sklauncher",
        _ => "archive",
    };

    let instance = Instance {
        id,
        name: final_name.clone(),
        mc_version,
        loader,
        loader_version,
        icon_path: None,
        game_dir: game_dir.to_string_lossy().to_string(),
        java_path: None,
        min_memory_mb,
        max_memory_mb: max_memory_mb.or(Some(settings.default_max_memory_mb)),
        jvm_args,
        gc_profile: settings.default_gc_profile,
        use_hypercraft_agent: settings.enable_hypercraft_agent,
        resolution_width: None,
        resolution_height: None,
        fullscreen: false,
        modpack_source: Some(format!("{}:{}", source_prefix, final_name)),
        modpack_version,
        modpack_platform: None,
        modpack_project_id: None,
        modpack_file_id: None,
        play_time_seconds: 0,
        created_at: Utc::now().to_rfc3339(),
        last_played_at: None,
    };

    let saved = storage.add_instance(instance)?;
    progress.emit(
        "done",
        mods_installed + overrides_copied,
        mods_installed + overrides_copied,
        format!("Imported {} ({} mods)", saved.name, mods_installed),
    );

    Ok(ModpackImportResult {
        instance: saved,
        format,
        mods_installed,
        overrides_copied,
        warnings,
    })
}
