use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use futures_util::stream::{self, StreamExt};
use serde_json::{json, Value};

use crate::models::{InstalledMod, ModLoader, ModUpdateCheckResult, ModUpdateInfo};
use crate::modpack::archive::{build_forgecdn_urls, compute_file_sha1, download_file_streaming_cached};
use crate::modpack::curseforge::{loader_to_cf_id, resolve_curseforge_api_key};
use crate::modpack::mods::inspect_mod_file;
use crate::storage::Storage;

const MODRINTH_API_BASE: &str = "https://api.modrinth.com/v2";
const CF_API_BASE: &str = "https://api.curseforge.com/v1";
const API_TIMEOUT: Duration = Duration::from_secs(20);

fn safe_mod_filename(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        bail!("Tên file mod không hợp lệ: {}", name);
    }
    Ok(trimmed.to_string())
}

/// CurseForge fingerprints use MurmurHash2 (32-bit, seed 1) over the file bytes with
/// whitespace characters (space, tab, CR, LF) removed.
fn curseforge_fingerprint(path: &Path) -> Result<u32> {
    let bytes = fs::read(path)?;
    let filtered: Vec<u8> = bytes
        .into_iter()
        .filter(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        .collect();
    Ok(murmur2(&filtered, 1))
}

fn murmur2(data: &[u8], seed: u32) -> u32 {
    const M: u32 = 0x5bd1_e995;
    let len = data.len();
    let mut h: u32 = seed ^ (len as u32);
    let mut i = 0usize;

    while len - i >= 4 {
        let mut k = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        k = k.wrapping_mul(M);
        k ^= k >> 24;
        k = k.wrapping_mul(M);
        h = h.wrapping_mul(M);
        h ^= k;
        i += 4;
    }

    match len - i {
        3 => {
            h ^= (data[i + 2] as u32) << 16;
            h ^= (data[i + 1] as u32) << 8;
            h ^= data[i] as u32;
            h = h.wrapping_mul(M);
        }
        2 => {
            h ^= (data[i + 1] as u32) << 8;
            h ^= data[i] as u32;
            h = h.wrapping_mul(M);
        }
        1 => {
            h ^= data[i] as u32;
            h = h.wrapping_mul(M);
        }
        _ => {}
    }

    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^= h >> 15;
    h
}

/// Fetches the latest compatible version for many hashes in a single Modrinth request.
/// `/version_files/update` applies the MC-version & loader filters server-side, so an offered
/// update is always installable on the instance and never silently jumps to an incompatible build.
async fn fetch_modrinth_update_matches(
    client: &reqwest::Client,
    hashes: &[String],
    mc_version: &str,
    loader: ModLoader,
) -> Result<HashMap<String, Value>> {
    if hashes.is_empty() {
        return Ok(HashMap::new());
    }
    let loader_slug = crate::modpack::modrinth::loader_to_modrinth_slug(loader);
    let mut body = json!({ "hashes": hashes, "algorithm": "sha1" });
    if let Some(obj) = body.as_object_mut() {
        if let Some(slug) = loader_slug {
            obj.insert("loaders".to_string(), json!([slug]));
        }
        if !mc_version.trim().is_empty() {
            obj.insert("game_versions".to_string(), json!([mc_version.trim()]));
        }
    }
    let resp = client
        .post(format!("{}/version_files/update", MODRINTH_API_BASE))
        .timeout(API_TIMEOUT)
        .json(&body)
        .send()
        .await
        .context("Không kết nối được Modrinth để kiểm tra cập nhật")?;
    if !resp.status().is_success() {
        bail!(
            "Modrinth update API trả về HTTP {}",
            resp.status()
        );
    }
    let value: Value = resp.json().await.unwrap_or(Value::Null);
    let mut out = HashMap::new();
    if let Some(obj) = value.as_object() {
        for (hash, version) in obj {
            if version.is_object() {
                out.insert(hash.to_ascii_lowercase(), version.clone());
            }
        }
    }
    Ok(out)
}

async fn fetch_modrinth_hash_matches(
    client: &reqwest::Client,
    hashes: &[String],
) -> Result<HashMap<String, Value>> {
    if hashes.is_empty() {
        return Ok(HashMap::new());
    }
    let resp = client
        .post(format!("{}/version_files", MODRINTH_API_BASE))
        .timeout(API_TIMEOUT)
        .json(&json!({ "hashes": hashes, "algorithm": "sha1" }))
        .send()
        .await
        .context("Không kết nối được Modrinth để kiểm tra cập nhật")?;
    if !resp.status().is_success() {
        bail!("Modrinth update API trả về HTTP {}", resp.status());
    }
    let value: Value = resp.json().await.unwrap_or(Value::Null);
    let mut out = HashMap::new();
    if let Some(obj) = value.as_object() {
        for (hash, version) in obj {
            if version.is_object() {
                out.insert(hash.to_ascii_lowercase(), version.clone());
            }
        }
    }
    Ok(out)
}

fn version_from_modrinth_json(
    jar_filename: &str,
    current: &Value,
    latest: &Value,
) -> Option<ModUpdateInfo> {
    let file = latest
        .get("files")
        .and_then(Value::as_array)?
        .iter()
        .find(|f| f.get("primary").and_then(Value::as_bool).unwrap_or(false))
        .or_else(|| latest.get("files").and_then(Value::as_array)?.first())?;

    let url = file.get("url").and_then(Value::as_str)?.to_string();
    let new_filename = file
        .get("filename")
        .and_then(Value::as_str)
        .map(str::to_string)?;
    let sha1 = file
        .get("hashes")
        .and_then(|h| h.get("sha1"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let version_number = latest
        .get("versionNumber")
        .or_else(|| latest.get("version_number"))
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let name = latest
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(jar_filename)
        .to_string();

    Some(ModUpdateInfo {
        filename: jar_filename.to_string(),
        name,
        project_id: latest
            .get("projectId")
            .or_else(|| latest.get("project_id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        current_version: current
            .get("version_number")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        latest_version: version_number,
        new_filename,
        download_urls: vec![url],
        sha1,
        source: "modrinth".to_string(),
        version_type: latest
            .get("versionType")
            .or_else(|| latest.get("version_type"))
            .and_then(Value::as_str)
            .unwrap_or("release")
            .to_string(),
    })
}

/// Checks installed mods for updates using one batched Modrinth hash lookup and one batched
/// CurseForge fingerprint lookup. Only versions matching the instance MC version & loader are
/// offered, so a server pack never silently jumps to an incompatible latest build.
pub async fn check_mod_updates(
    storage: &Storage,
    client: &reqwest::Client,
    instance_id: &str,
) -> Result<ModUpdateCheckResult> {
    let instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;
    let mods_dir = PathBuf::from(&instance.game_dir).join("mods");
    let mut warnings = Vec::new();

    let Ok(entries) = fs::read_dir(&mods_dir) else {
        return Ok(ModUpdateCheckResult {
            updates: Vec::new(),
            checked: 0,
            warnings: vec![format!("Không tìm thấy thư mục mods: {}", mods_dir.display())],
        });
    };

    let jars: Vec<(String, PathBuf, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let filename = path.file_name()?.to_str()?.to_string();
            if !filename.to_ascii_lowercase().ends_with(".jar") {
                return None;
            }
            let sha1 = compute_file_sha1(&path).ok()?;
            Some((filename, path, sha1))
        })
        .collect();

    if jars.is_empty() {
        return Ok(ModUpdateCheckResult {
            updates: Vec::new(),
            checked: 0,
            warnings: vec!["Instance chưa có mod .jar nào đang bật.".to_string()],
        });
    }

    let checked = jars.len();
    let hashes: Vec<String> = jars.iter().map(|(_, _, hash)| hash.clone()).collect();

    // ---- Modrinth: two batched lookups (current versions + latest compatible versions) ----
    let modrinth_matches = match fetch_modrinth_hash_matches(client, &hashes).await {
        Ok(map) => map,
        Err(err) => {
            warnings.push(format!("Modrinth: {}", err));
            HashMap::new()
        }
    };
    let modrinth_latest = if modrinth_matches.is_empty() {
        HashMap::new()
    } else {
        match fetch_modrinth_update_matches(
            client,
            &hashes,
            &instance.mc_version,
            instance.loader,
        )
        .await
        {
            Ok(map) => map,
            Err(err) => {
                warnings.push(format!("Modrinth update API: {}", err));
                HashMap::new()
            }
        }
    };

    let mut updates: Vec<ModUpdateInfo> = Vec::new();
    let mut matched_hashes: Vec<String> = Vec::new();

    for (filename, _, hash) in &jars {
        let key = hash.to_ascii_lowercase();
        let Some(current) = modrinth_matches.get(&key) else {
            continue;
        };
        matched_hashes.push(hash.clone());
        let Some(latest) = modrinth_latest.get(&key) else {
            continue;
        };
        let current_id = current.get("id").and_then(Value::as_str).unwrap_or_default();
        let latest_id = latest.get("id").and_then(Value::as_str).unwrap_or_default();
        if latest_id == current_id {
            continue;
        }
        if let Some(update) = version_from_modrinth_json(filename, current, latest) {
            updates.push(update);
        }
    }

    // ---- CurseForge: single batched fingerprint lookup ----
    let cf_api_key = resolve_curseforge_api_key(storage);
    let unmatched: Vec<&(String, PathBuf, String)> = jars
        .iter()
        .filter(|(_, _, hash)| !matched_hashes.contains(hash))
        .collect();

    if let Some(api_key) = cf_api_key {
        if !unmatched.is_empty() {
            let fingerprints: Vec<(String, u32)> = unmatched
                .iter()
                .filter_map(|(filename, path, _)| {
                    curseforge_fingerprint(path).ok().map(|fp| (filename.clone(), fp))
                })
                .collect();

            if !fingerprints.is_empty() {
                match fetch_curseforge_fingerprints(client, &api_key, &fingerprints).await {
                    Ok(matches) => {
                        let results = stream::iter(matches.into_iter().map(
                            |(filename, (mod_id, current_file_id, current_name))| {
                                let client = client.clone();
                                let api_key = api_key.clone();
                                let mc_version = instance.mc_version.clone();
                                let loader = instance.loader;
                                async move {
                                    let latest = latest_curseforge_file(
                                        &client,
                                        &api_key,
                                        mod_id,
                                        &mc_version,
                                        loader,
                                    )
                                    .await
                                    .ok()?;
                                    let latest_id = latest.get("id").and_then(Value::as_u64)?;
                                    if latest_id == current_file_id {
                                        return None;
                                    }
                                    let new_filename = latest
                                        .get("fileName")
                                        .and_then(Value::as_str)?
                                        .to_string();
                                    let display_name = latest
                                        .get("displayName")
                                        .and_then(Value::as_str)
                                        .unwrap_or(&current_name)
                                        .to_string();
                                    let mut urls = Vec::new();
                                    if let Some(dl) =
                                        latest.get("downloadUrl").and_then(Value::as_str)
                                    {
                                        if !dl.is_empty() {
                                            urls.push(dl.to_string());
                                        }
                                    }
                                    urls.extend(build_forgecdn_urls(latest_id, &new_filename));
                                    Some(ModUpdateInfo {
                                        filename: filename.clone(),
                                        name: display_name,
                                        project_id: mod_id.to_string(),
                                        current_version: current_file_id.to_string(),
                                        latest_version: new_filename.clone(),
                                        new_filename,
                                        download_urls: urls,
                                        sha1: latest
                                            .get("hashes")
                                            .and_then(|h| h.get("sha1"))
                                            .and_then(Value::as_str)
                                            .map(str::to_string),
                                        source: "curseforge".to_string(),
                                        version_type: match latest
                                            .get("releaseType")
                                            .and_then(Value::as_u64)
                                        {
                                            Some(1) => "release".to_string(),
                                            Some(2) => "beta".to_string(),
                                            _ => "alpha".to_string(),
                                        },
                                    })
                                }
                            },
                        ))
                        .buffer_unordered(8)
                        .collect::<Vec<_>>()
                        .await;

                        updates.extend(results.into_iter().flatten());
                    }
                    Err(err) => warnings.push(format!("CurseForge: {}", err)),
                }
            }
        }
    } else if !unmatched.is_empty() {
        warnings.push(
            "Chưa có CurseForge API Key nên bỏ qua kiểm tra cập nhật cho các mod CurseForge. Nhập key trong Settings để kiểm tra đầy đủ."
                .to_string(),
        );
    }

    updates.sort_by(|a, b| a.filename.cmp(&b.filename));
    Ok(ModUpdateCheckResult {
        updates,
        checked,
        warnings,
    })
}

async fn fetch_curseforge_fingerprints(
    client: &reqwest::Client,
    api_key: &str,
    fingerprints: &[(String, u32)],
) -> Result<Vec<(String, (u64, u64, String))>> {
    let values: Vec<u32> = fingerprints.iter().map(|(_, fp)| *fp).collect();
    let resp = client
        .post(format!("{}/fingerprints", CF_API_BASE))
        .header("x-api-key", api_key)
        .timeout(API_TIMEOUT)
        .json(&json!({ "fingerprints": values }))
        .send()
        .await
        .context("Không kết nối được CurseForge fingerprint API")?;
    if !resp.status().is_success() {
        bail!("CurseForge fingerprint API trả về HTTP {}", resp.status());
    }
    let value: Value = resp.json().await.unwrap_or(Value::Null);
    let mut out = Vec::new();
    if let Some(matches) = value
        .pointer("/data/exactMatches")
        .and_then(Value::as_array)
    {
        for m in matches {
            let Some(mod_id) = m.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let file = m.get("file").cloned().unwrap_or(Value::Null);
            let Some(file_id) = file.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let current_name = file
                .get("fileName")
                .and_then(Value::as_str)
                .unwrap_or("mod.jar")
                .to_string();
            // The response does not echo the fingerprint, so correlate by matching file hashes
            // against our local files where possible, otherwise assign in order.
            let matched_filename = fingerprints
                .iter()
                .find(|(_, fp)| {
                    m.get("file")
                        .and_then(|f| f.get("fileFingerprint"))
                        .and_then(Value::as_u64)
                        .map(|f| f as u32 == *fp)
                        .unwrap_or(false)
                })
                .map(|(name, _)| name.clone());
            if let Some(name) = matched_filename {
                out.push((name, (mod_id, file_id, current_name)));
            }
        }
    }

    // If the API did not echo fingerprints, fall back to correlating by file names.
    if out.len() < fingerprints.len() {
        let mut remaining: Vec<String> = fingerprints.iter().map(|(n, _)| n.clone()).collect();
        let mut resolved = Vec::new();
        for m in value
            .pointer("/data/exactMatches")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(mod_id) = m.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let file = m.get("file").cloned().unwrap_or(Value::Null);
            let Some(file_id) = file.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let current_name = file
                .get("fileName")
                .and_then(Value::as_str)
                .unwrap_or("mod.jar")
                .to_string();
            if let Some(pos) = remaining
                .iter()
                .position(|n| n.eq_ignore_ascii_case(&current_name))
            {
                let name = remaining.remove(pos);
                resolved.push((name, (mod_id, file_id, current_name)));
            }
        }
        out.extend(resolved);
    }

    Ok(out)
}

async fn latest_curseforge_file(
    client: &reqwest::Client,
    api_key: &str,
    mod_id: u64,
    mc_version: &str,
    loader: ModLoader,
) -> Result<Value> {
    let mut req = client
        .get(format!("{}/mods/{}/files", CF_API_BASE, mod_id))
        .header("x-api-key", api_key)
        .timeout(API_TIMEOUT)
        .query(&[("gameVersion", mc_version), ("pageSize", "50")]);
    if let Some(loader_id) = loader_to_cf_id(loader) {
        req = req.query(&[("modLoaderType", loader_id.to_string())]);
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        bail!(
            "CurseForge files API trả về HTTP {} cho mod #{}",
            resp.status(),
            mod_id
        );
    }
    let value: Value = resp.json().await.unwrap_or(Value::Null);
    let files = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Không có file CurseForge cho mod #{}", mod_id))?;
    files
        .iter()
        .find(|f| f.get("releaseType").and_then(Value::as_u64) == Some(1))
        .or_else(|| files.first())
        .cloned()
        .ok_or_else(|| anyhow!("Không có file CurseForge tương thích cho mod #{}", mod_id))
}

/// Applies a single user-confirmed update. The old jar is only removed after the new file
/// downloads and (when available) matches the expected SHA-1.
pub async fn apply_mod_update(
    storage: &Storage,
    client: &reqwest::Client,
    instance_id: &str,
    current_filename: &str,
    new_filename: &str,
    download_urls: Vec<String>,
    expected_sha1: Option<String>,
) -> Result<InstalledMod> {
    let instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;
    let current_filename = safe_mod_filename(current_filename)?;
    let new_filename = safe_mod_filename(new_filename)?;
    if !new_filename.to_ascii_lowercase().ends_with(".jar") {
        bail!("File cập nhật không phải mod .jar: {}", new_filename);
    }
    if download_urls.is_empty() {
        bail!("Không có URL tải cho bản cập nhật {}", new_filename);
    }

    let mods_dir = PathBuf::from(&instance.game_dir).join("mods");
    fs::create_dir_all(&mods_dir)?;
    let target = mods_dir.join(&new_filename);
    let cache_dir = storage.cache_dir();
    let temp = cache_dir
        .join("mod-updates")
        .join(format!("{}-{}", uuid::Uuid::new_v4(), new_filename));
    if let Some(parent) = temp.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut last_err = String::new();
    let mut downloaded = false;
    for url in &download_urls {
        match download_file_streaming_cached(
            client,
            url,
            &temp,
            expected_sha1.as_deref(),
            None,
            Some(cache_dir.as_path()),
            None,
        )
        .await
        {
            Ok(_) => {
                downloaded = true;
                break;
            }
            Err(err) => last_err = err.to_string(),
        }
    }
    if !downloaded {
        let _ = fs::remove_file(&temp);
        bail!("Không tải được bản cập nhật {}: {}", new_filename, last_err);
    }

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    if target.exists() {
        fs::remove_file(&target)
            .with_context(|| format!("Không ghi đè được {}", target.display()))?;
    }
    fs::rename(&temp, &target)
        .or_else(|_| fs::copy(&temp, &target).map(|_| ()))
        .with_context(|| format!("Không lưu được bản cập nhật {}", target.display()))?;
    let _ = fs::remove_file(&temp);

    let old_path = mods_dir.join(&current_filename);
    if old_path != target && old_path.exists() {
        fs::remove_file(&old_path).ok();
    }

    inspect_mod_file(&target)
}
