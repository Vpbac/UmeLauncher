use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;

use crate::models::{
    Instance, ModpackUpdateApplyResult, ModpackUpdateCheckResult, ModpackVersionOption,
};
use crate::modpack::archive::{
    self, build_forgecdn_urls, download_file_streaming_cached, ProgressReporter,
};
use crate::modpack::curseforge::resolve_curseforge_api_key;
use crate::modpack::modrinth;
use crate::storage::Storage;

const MODRINTH_API_BASE: &str = "https://api.modrinth.com/v2";
const CF_API_BASE: &str = "https://api.curseforge.com/v1";
const CFWIDGET_API_BASE: &str = "https://api.cfwidget.com";
const API_TIMEOUT: Duration = Duration::from_secs(20);

/// Queries CFWidget for either a numeric Project ID (`"123456"`) or CurseForge path
/// (`"minecraft/modpacks/linggango"`). Retries briefly if CFWidget returns HTTP 202 (indexing).
async fn fetch_cfwidget_by_identifier(
    client: &reqwest::Client,
    identifier: &str,
) -> Result<Value> {
    let url = format!("{}/{}", CFWIDGET_API_BASE, identifier.trim_matches('/'));
    for attempt in 0..3 {
        let resp = client
            .get(&url)
            .timeout(API_TIMEOUT)
            .send()
            .await
            .with_context(|| format!("Không kết nối được CFWidget cho '{}'", identifier))?;
        let status = resp.status();
        if status.as_u16() == 202 && attempt < 2 {
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        }
        if !status.is_success() {
            bail!("CFWidget trả về HTTP {} cho '{}'", status, identifier);
        }
        let body: Value = resp
            .json()
            .await
            .context("CFWidget trả về JSON không hợp lệ")?;
        return Ok(body);
    }
    bail!("CFWidget đang lập chỉ mục cho '{}', vui lòng thử lại sau vài giây.", identifier)
}

/// Top-level files and directories inside an instance's `game_dir` that belong to the user
/// and must NEVER be overwritten or deleted during an in-place modpack update.
const PRESERVED_USER_ENTRIES: &[&str] = &[
    "saves",
    "screenshots",
    "logs",
    "crash-reports",
    "servers.dat",
    "servers.dat_old",
    "options.txt",
    "optionsof.txt",
    "optionsshaders.txt",
    "xaero",
    "xaerowaypoints",
    "xaeroworldmap",
    "journeymap",
    "voxelmap",
    "customskinloader",
    ".ume-modpack-backup",
    "mods",
];

fn is_preserved_user_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    PRESERVED_USER_ENTRIES.iter().any(|p| *p == lower)
}

/// Parses a user-supplied modpack URL, ID, or prefixed reference into `(platform, identifier)`.
pub fn parse_modpack_link_input(input: &str) -> Result<(String, String)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        bail!("Vui lòng nhập link hoặc Project ID của modpack (CurseForge / Modrinth).");
    }

    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Ok(("curseforge".to_string(), trimmed.to_string()));
    }

    let lower = trimmed.to_ascii_lowercase();

    if let Some(rest) = lower
        .strip_prefix("curseforge:")
        .or_else(|| lower.strip_prefix("cf:"))
    {
        let clean = rest.trim().trim_matches('/');
        if !clean.is_empty() {
            return Ok(("curseforge".to_string(), clean.to_string()));
        }
    }

    if let Some(rest) = lower
        .strip_prefix("modrinth:")
        .or_else(|| lower.strip_prefix("mr:"))
    {
        let clean = rest.trim().trim_matches('/');
        if !clean.is_empty() {
            return Ok(("modrinth".to_string(), clean.to_string()));
        }
    }

    if let Some(pos) = lower.find("curseforge.com/") {
        let after = &trimmed[pos + "curseforge.com/".len()..];
        let without_query = after.split(&['?', '#'][..]).next().unwrap_or(after);
        let parts: Vec<&str> = without_query
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() >= 3 {
            return Ok((
                "curseforge".to_string(),
                format!("{}/{}/{}", parts[0], parts[1], parts[2]),
            ));
        }
    }

    if let Some(pos) = lower.find("modrinth.com/") {
        let after = &trimmed[pos + "modrinth.com/".len()..];
        let without_query = after.split(&['?', '#'][..]).next().unwrap_or(after);
        let parts: Vec<&str> = without_query
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() >= 2 {
            return Ok(("modrinth".to_string(), parts[1].to_string()));
        }
    }

    bail!(
        "Không nhận diện được nguồn modpack '{}'. Hãy dán link CurseForge/Modrinth (ví dụ https://www.curseforge.com/minecraft/modpacks/... hoặc https://modrinth.com/modpack/...) hoặc CurseForge Project ID.",
        trimmed
    )
}

/// Links an existing instance to an online CurseForge or Modrinth modpack project.
pub async fn link_instance_modpack(
    storage: &Storage,
    client: &reqwest::Client,
    instance_id: &str,
    input: &str,
) -> Result<Instance> {
    let _instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;

    let (platform, identifier) = parse_modpack_link_input(input)?;

    match platform.as_str() {
        "curseforge" => {
            let (project_id, title) = resolve_curseforge_project_identity(storage, client, &identifier).await?;
            storage.update_instance_modpack_metadata(
                instance_id,
                None,
                None,
                None,
                Some(format!("curseforge:{}", title)),
                None,
                Some("curseforge".to_string()),
                Some(project_id.to_string()),
                None,
            )
        }
        "modrinth" => {
            let (project_id, title) = resolve_modrinth_project_identity(client, &identifier).await?;
            storage.update_instance_modpack_metadata(
                instance_id,
                None,
                None,
                None,
                Some(format!("modrinth:{}", title)),
                None,
                Some("modrinth".to_string()),
                Some(project_id),
                None,
            )
        }
        other => bail!("Nền tảng modpack không hỗ trợ: {}", other),
    }
}

async fn resolve_curseforge_project_identity(
    storage: &Storage,
    client: &reqwest::Client,
    identifier: &str,
) -> Result<(u64, String)> {
    // If numeric ID and API key is available, query official API first
    if let (Ok(numeric_id), Some(api_key)) = (identifier.parse::<u64>(), resolve_curseforge_api_key(storage)) {
        let resp = client
            .get(format!("{}/mods/{}", CF_API_BASE, numeric_id))
            .header("x-api-key", &api_key)
            .timeout(API_TIMEOUT)
            .send()
            .await;
        if let Ok(r) = resp {
            if r.status().is_success() {
                let body: Value = r.json().await.unwrap_or(Value::Null);
                if let Some(data) = body.get("data") {
                    let name = data
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("CurseForge Modpack")
                        .to_string();
                    return Ok((numeric_id, name));
                }
            }
        }
    }

    // Fallback (and zero-key path): CFWidget supports both numeric IDs and `minecraft/modpacks/<slug>`
    let data = fetch_cfwidget_by_identifier(client, identifier)
        .await
        .with_context(|| format!("Không tra cứu được modpack CurseForge '{}'", identifier))?;
    let id = data
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("CFWidget không trả về Project ID cho '{}'", identifier))?;
    let title = data
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("CurseForge Modpack")
        .to_string();
    Ok((id, title))
}

async fn resolve_modrinth_project_identity(
    client: &reqwest::Client,
    identifier: &str,
) -> Result<(String, String)> {
    let resp = client
        .get(format!("{}/project/{}", MODRINTH_API_BASE, identifier))
        .timeout(API_TIMEOUT)
        .send()
        .await
        .context("Không kết nối được Modrinth API")?;
    if !resp.status().is_success() {
        bail!(
            "Không tìm thấy modpack Modrinth '{}' (HTTP {})",
            identifier,
            resp.status()
        );
    }
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or(identifier)
        .to_string();
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(identifier)
        .to_string();
    Ok((id, title))
}

fn display_modpack_name(instance: &Instance) -> Option<String> {
    instance.modpack_source.as_ref().map(|s| {
        s.split_once(':')
            .map(|(_, rest)| rest.to_string())
            .unwrap_or_else(|| s.clone())
    })
}

/// Checks whether the linked CurseForge or Modrinth modpack has newer releases available.
pub async fn check_modpack_update(
    storage: &Storage,
    client: &reqwest::Client,
    instance_id: &str,
) -> Result<ModpackUpdateCheckResult> {
    let instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;

    let modpack_name = display_modpack_name(&instance);
    let current_version = instance.modpack_version.clone();
    let current_file_id = instance.modpack_file_id.clone();

    let (Some(platform), Some(project_id)) = (
        instance.modpack_platform.clone(),
        instance.modpack_project_id.clone(),
    ) else {
        return Ok(ModpackUpdateCheckResult {
            linked: false,
            platform: instance.modpack_platform.clone(),
            project_id: None,
            modpack_name,
            current_version,
            current_file_id,
            latest_version: None,
            latest_file_id: None,
            has_update: false,
            available_versions: Vec::new(),
            warning: Some(
                "Instance này chưa liên kết với Project ID online của Modpack. Hãy dán link CurseForge/Modrinth để kiểm tra tự động hoặc chọn file .zip/.mrpack bản mới."
                    .to_string(),
            ),
        });
    };

    let available_versions = match platform.as_str() {
        "modrinth" => fetch_modrinth_modpack_versions(client, &project_id).await?,
        "curseforge" => fetch_curseforge_modpack_versions(storage, client, &project_id).await?,
        other => bail!("Nền tảng modpack không hỗ trợ: {}", other),
    };

    let latest = available_versions.first();
    let latest_version = latest.map(|v| v.version_name.clone());
    let latest_file_id = latest.map(|v| v.version_id.clone());

    let has_update = match latest {
        None => false,
        Some(top) => {
            if let Some(ref cur_fid) = current_file_id {
                !cur_fid.trim().is_empty() && cur_fid.trim() != top.version_id
            } else if let Some(ref cur_ver) = current_version {
                let c = cur_ver.trim().to_ascii_lowercase();
                if c.is_empty() {
                    true
                } else {
                    let top_name = top.version_name.to_ascii_lowercase();
                    let top_file = top
                        .file_name
                        .as_deref()
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    !(top_name == c || top_name.contains(&c) || top_file.contains(&c))
                }
            } else {
                true
            }
        }
    };

    Ok(ModpackUpdateCheckResult {
        linked: true,
        platform: Some(platform),
        project_id: Some(project_id),
        modpack_name,
        current_version,
        current_file_id,
        latest_version,
        latest_file_id,
        has_update,
        available_versions,
        warning: None,
    })
}

async fn fetch_modrinth_modpack_versions(
    client: &reqwest::Client,
    project_id: &str,
) -> Result<Vec<ModpackVersionOption>> {
    let versions = modrinth::get_modrinth_versions(client, project_id, None, None).await?;
    Ok(versions
        .into_iter()
        .take(25)
        .map(|v| {
            let file_name = v
                .files
                .iter()
                .find(|f| f.filename.to_ascii_lowercase().ends_with(".mrpack"))
                .or_else(|| v.files.iter().find(|f| f.primary))
                .or_else(|| v.files.first())
                .map(|f| f.filename.clone());
            ModpackVersionOption {
                version_id: v.id,
                version_name: if v.version_number.trim().is_empty() {
                    v.name
                } else {
                    v.version_number
                },
                file_name,
                mc_versions: v.game_versions,
                loaders: v.loaders,
                published_at: Some(v.date_published),
                release_type: v.version_type,
            }
        })
        .collect())
}

async fn fetch_curseforge_modpack_versions(
    storage: &Storage,
    client: &reqwest::Client,
    project_id: &str,
) -> Result<Vec<ModpackVersionOption>> {
    // 1. Official CurseForge API when API key is configured
    if let (Ok(numeric_id), Some(api_key)) = (project_id.parse::<u64>(), resolve_curseforge_api_key(storage)) {
        let resp = client
            .get(format!("{}/mods/{}/files", CF_API_BASE, numeric_id))
            .header("x-api-key", &api_key)
            .query(&[("pageSize", "25")])
            .timeout(API_TIMEOUT)
            .send()
            .await;

        if let Ok(r) = resp {
            if r.status().is_success() {
                let body: Value = r.json().await.unwrap_or(Value::Null);
                if let Some(arr) = body.get("data").and_then(Value::as_array) {
                    let mut out: Vec<(u64, ModpackVersionOption)> = arr
                        .iter()
                        .filter_map(|f| {
                            let id = f.get("id").and_then(Value::as_u64)?;
                            let display_name = f
                                .get("displayName")
                                .and_then(Value::as_str)
                                .unwrap_or("Unknown")
                                .to_string();
                            let file_name = f
                                .get("fileName")
                                .and_then(Value::as_str)
                                .map(str::to_string);
                            let mc_versions: Vec<String> = f
                                .get("gameVersions")
                                .and_then(Value::as_array)
                                .map(|vs| {
                                    vs.iter()
                                        .filter_map(Value::as_str)
                                        .filter(|s| s.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false))
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default();
                            let loaders: Vec<String> = f
                                .get("gameVersions")
                                .and_then(Value::as_array)
                                .map(|vs| {
                                    vs.iter()
                                        .filter_map(Value::as_str)
                                        .filter(|s| !s.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false))
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default();
                            let published_at = f
                                .get("fileDate")
                                .and_then(Value::as_str)
                                .map(str::to_string);
                            let release_type = match f.get("releaseType").and_then(Value::as_u64) {
                                Some(1) => "release",
                                Some(2) => "beta",
                                _ => "alpha",
                            }
                            .to_string();
                            Some((
                                id,
                                ModpackVersionOption {
                                    version_id: id.to_string(),
                                    version_name: display_name,
                                    file_name,
                                    mc_versions,
                                    loaders,
                                    published_at,
                                    release_type,
                                },
                            ))
                        })
                        .collect();
                    out.sort_by(|a, b| b.0.cmp(&a.0));
                    return Ok(out.into_iter().map(|(_, v)| v).take(25).collect());
                }
            }
        }
    }

    // 2. Zero-key fallback via CFWidget
    let data = fetch_cfwidget_by_identifier(client, project_id)
        .await
        .with_context(|| format!("Không lấy được danh sách phiên bản CurseForge #{}", project_id))?;
    let files = data
        .get("files")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut out: Vec<(u64, ModpackVersionOption)> = files
        .iter()
        .filter_map(|f| {
            let id = f.get("id").and_then(Value::as_u64)?;
            let display_name = f
                .get("display")
                .or_else(|| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("Unknown")
                .to_string();
            let file_name = f.get("name").and_then(Value::as_str).map(str::to_string);
            let mc_versions: Vec<String> = f
                .get("versions")
                .and_then(Value::as_array)
                .map(|vs| {
                    vs.iter()
                        .filter_map(Value::as_str)
                        .filter(|s| s.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false))
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let loaders: Vec<String> = f
                .get("versions")
                .and_then(Value::as_array)
                .map(|vs| {
                    vs.iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !s.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false))
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let published_at = f
                .get("uploaded_at")
                .and_then(Value::as_str)
                .map(str::to_string);
            let release_type = f
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("release")
                .to_ascii_lowercase();
            Some((
                id,
                ModpackVersionOption {
                    version_id: id.to_string(),
                    version_name: display_name,
                    file_name,
                    mc_versions,
                    loaders,
                    published_at,
                    release_type,
                },
            ))
        })
        .collect();

    out.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(out.into_iter().map(|(_, v)| v).take(25).collect())
}

/// Downloads a specific online modpack version (or latest) and updates the instance in-place.
pub async fn update_instance_modpack_online(
    storage: &Storage,
    client: &reqwest::Client,
    instance_id: &str,
    version_id: Option<String>,
    progress: ProgressReporter,
) -> Result<ModpackUpdateApplyResult> {
    let instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;

    let platform = instance
        .modpack_platform
        .clone()
        .context("Instance chưa liên kết nền tảng Modpack (CurseForge / Modrinth)")?;
    let project_id = instance
        .modpack_project_id
        .clone()
        .context("Instance chưa liên kết Project ID của Modpack")?;

    let cache_dir = storage.cache_dir();
    let dl_dir = cache_dir.join("modpack_updates");
    fs::create_dir_all(&dl_dir)?;

    match platform.as_str() {
        "modrinth" => {
            progress.emit(
                "resolving",
                0,
                1,
                format!("Đang lấy phiên bản modpack Modrinth '{}'...", project_id),
            );
            let versions = modrinth::get_modrinth_versions(client, &project_id, None, None).await?;
            let chosen = if let Some(ref vid) = version_id {
                versions
                    .into_iter()
                    .find(|v| v.id == *vid || v.version_number == *vid)
                    .with_context(|| format!("Không tìm thấy phiên bản Modrinth '{}'", vid))?
            } else {
                versions
                    .into_iter()
                    .next()
                    .context("Modpack Modrinth không có phiên bản nào")?
            };

            let mrpack_file = chosen
                .files
                .iter()
                .find(|f| f.filename.to_ascii_lowercase().ends_with(".mrpack"))
                .or_else(|| chosen.files.iter().find(|f| f.primary))
                .or_else(|| chosen.files.first())
                .context("Phiên bản Modrinth không có file .mrpack để tải")?;

            let safe_fname = PathBuf::from(&mrpack_file.filename)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("pack.mrpack")
                .to_string();
            let pack_path = dl_dir.join(format!(
                "mr-{}-{}-{}",
                chosen.id,
                uuid::Uuid::new_v4().simple(),
                safe_fname
            ));

            progress.emit(
                "downloading",
                0,
                1,
                format!("Đang tải gói modpack {}...", safe_fname),
            );
            download_file_streaming_cached(
                client,
                &mrpack_file.url,
                &pack_path,
                mrpack_file.sha1.as_deref(),
                mrpack_file.sha512.as_deref(),
                Some(cache_dir.as_path()),
                Some((&progress, "downloading", 0, 1, &safe_fname)),
            )
            .await?;

            let res = update_instance_modpack_from_file_inner(
                storage,
                client,
                instance_id,
                &pack_path,
                Some(("modrinth".to_string(), project_id, chosen.id, Some(chosen.version_number))),
                progress,
            )
            .await;
            let _ = fs::remove_file(&pack_path);
            res
        }
        "curseforge" => {
            let numeric_pid: u64 = project_id
                .parse()
                .with_context(|| format!("CurseForge Project ID không hợp lệ: {}", project_id))?;
            let requested_fid: Option<u64> = match version_id {
                Some(ref s) if !s.trim().is_empty() => Some(
                    s.trim()
                        .parse::<u64>()
                        .with_context(|| format!("CurseForge File ID không hợp lệ: {}", s))?,
                ),
                _ => None,
            };

            progress.emit(
                "resolving",
                0,
                1,
                format!("Đang tìm file modpack CurseForge #{}...", numeric_pid),
            );

            let (file_id, file_name, display_name, urls) =
                resolve_curseforge_modpack_download(storage, client, numeric_pid, requested_fid)
                    .await?;

            let pack_path = dl_dir.join(format!(
                "cf-{}-{}-{}-{}",
                numeric_pid,
                file_id,
                uuid::Uuid::new_v4().simple(),
                file_name
            ));
            progress.emit(
                "downloading",
                0,
                1,
                format!("Đang tải gói modpack {}...", file_name),
            );

            let mut downloaded = false;
            let mut last_err = String::new();
            for url in &urls {
                match download_file_streaming_cached(
                    client,
                    url,
                    &pack_path,
                    None,
                    None,
                    Some(cache_dir.as_path()),
                    Some((&progress, "downloading", 0, 1, &file_name)),
                )
                .await
                {
                    Ok(_) => {
                        downloaded = true;
                        break;
                    }
                    Err(e) => last_err = e.to_string(),
                }
            }
            if !downloaded {
                let _ = fs::remove_file(&pack_path);
                bail!(
                    "Không tải được gói modpack CurseForge #{} ({}): {}",
                    numeric_pid,
                    file_name,
                    last_err
                );
            }

            let res = update_instance_modpack_from_file_inner(
                storage,
                client,
                instance_id,
                &pack_path,
                Some((
                    "curseforge".to_string(),
                    numeric_pid.to_string(),
                    file_id.to_string(),
                    display_name,
                )),
                progress,
            )
            .await;
            let _ = fs::remove_file(&pack_path);
            res
        }
        other => bail!("Nền tảng modpack không hỗ trợ: {}", other),
    }
}

async fn resolve_curseforge_modpack_download(
    storage: &Storage,
    client: &reqwest::Client,
    project_id: u64,
    requested_file_id: Option<u64>,
) -> Result<(u64, String, Option<String>, Vec<String>)> {
    // 1. Official CurseForge API if key is set
    if let Some(api_key) = resolve_curseforge_api_key(storage) {
        let chosen = if let Some(fid) = requested_file_id {
            let resp = client
                .get(format!("{}/mods/{}/files/{}", CF_API_BASE, project_id, fid))
                .header("x-api-key", &api_key)
                .timeout(API_TIMEOUT)
                .send()
                .await;
            if let Ok(r) = resp {
                if r.status().is_success() {
                    let body: Value = r.json().await.unwrap_or(Value::Null);
                    body.get("data").cloned()
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            let resp = client
                .get(format!("{}/mods/{}/files", CF_API_BASE, project_id))
                .header("x-api-key", &api_key)
                .query(&[("pageSize", "10")])
                .timeout(API_TIMEOUT)
                .send()
                .await;
            if let Ok(r) = resp {
                if r.status().is_success() {
                    let body: Value = r.json().await.unwrap_or(Value::Null);
                    body.get("data")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.iter().max_by_key(|f| f.get("id").and_then(Value::as_u64).unwrap_or(0)))
                        .cloned()
                } else {
                    None
                }
            } else {
                None
            }
        };

        if let Some(f) = chosen {
            if let (Some(fid), Some(fname)) = (
                f.get("id").and_then(Value::as_u64),
                f.get("fileName").and_then(Value::as_str),
            ) {
                let mut urls = Vec::new();
                if let Some(dl) = f.get("downloadUrl").and_then(Value::as_str) {
                    if !dl.is_empty() {
                        urls.push(dl.to_string());
                    }
                }
                urls.extend(build_forgecdn_urls(fid, fname));
                let display = f.get("displayName").and_then(Value::as_str).map(str::to_string);
                return Ok((fid, fname.to_string(), display, urls));
            }
        }
    }

    // 2. Zero-key fallback via CFWidget + ForgeCDN
    let data = fetch_cfwidget_by_identifier(client, &project_id.to_string()).await?;
    let files = data
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("CFWidget không có danh sách file cho modpack #{}", project_id))?;

    let chosen = if let Some(fid) = requested_file_id {
        files
            .iter()
            .find(|f| f.get("id").and_then(Value::as_u64) == Some(fid))
    } else {
        files
            .iter()
            .max_by_key(|f| f.get("id").and_then(Value::as_u64).unwrap_or(0))
    }
    .ok_or_else(|| anyhow!("Không tìm thấy file modpack CurseForge #{}", project_id))?;

    let fid = chosen
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("File CurseForge thiếu ID"))?;
    let fname = chosen
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("File CurseForge thiếu tên file"))?
        .to_string();
    let display = chosen
        .get("display")
        .and_then(Value::as_str)
        .map(str::to_string);
    let urls = build_forgecdn_urls(fid, &fname);
    Ok((fid, fname, display, urls))
}

/// Updates an existing instance in-place from a local `.zip` or `.mrpack` modpack archive.
pub async fn update_instance_modpack_from_file(
    storage: &Storage,
    client: &reqwest::Client,
    instance_id: &str,
    file_path: &Path,
    progress: ProgressReporter,
) -> Result<ModpackUpdateApplyResult> {
    update_instance_modpack_from_file_inner(storage, client, instance_id, file_path, None, progress)
        .await
}

async fn update_instance_modpack_from_file_inner(
    storage: &Storage,
    client: &reqwest::Client,
    instance_id: &str,
    file_path: &Path,
    linked_meta: Option<(String, String, String, Option<String>)>,
    progress: ProgressReporter,
) -> Result<ModpackUpdateApplyResult> {
    let target = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;
    let target_dir = PathBuf::from(&target.game_dir);
    if !target_dir.exists() {
        fs::create_dir_all(&target_dir)?;
    }

    // 1. Stage the new modpack into a temporary instance using the battle-tested archive importer
    //    (reuses global SHA-1 cache, Forge/Fabric/NeoForge detection, and parallel downloads).
    let staging_name = format!("__ume_staging_{}", uuid::Uuid::new_v4().simple());
    let imported = archive::import_modpack_archive(
        storage,
        client,
        file_path,
        Some(staging_name),
        progress.clone(),
    )
    .await?;

    let staging_id = imported.instance.id.clone();
    let staging_dir = PathBuf::from(&imported.instance.game_dir);

    progress.emit(
        "syncing",
        0,
        1,
        "Đang đồng bộ mod và giữ nguyên saves / cấu hình người dùng...".to_string(),
    );

    // 2. Sync staging -> target on a blocking thread (instant rename on same drive)
    //    while preserving user saves/options/minimap and backing up old mods
    let staging_dir_clone = staging_dir.clone();
    let target_dir_clone = target_dir.clone();
    let sync_result = tokio::task::spawn_blocking(move || {
        sync_staging_to_target_instance(&staging_dir_clone, &target_dir_clone)
    })
    .await
    .map_err(|e| anyhow!("Lỗi luồng đồng bộ modpack: {}", e))?;

    // Always clean up staging instance from storage and disk
    let _ = storage.delete_instance(&staging_id);

    let (backup_path, overrides_applied, sync_warnings) = sync_result?;

    // 3. Update target instance metadata (MC version, loader, loader_version, modpack version)
    let (platform, project_id, file_id, version_override) = match linked_meta {
        Some((p, pid, fid, v)) => (Some(p), Some(pid), Some(fid), v),
        None => (
            imported.instance.modpack_platform.or(target.modpack_platform),
            target.modpack_project_id,
            None,
            None,
        ),
    };

    let final_version = version_override.or(imported.instance.modpack_version);

    let updated_instance = storage.update_instance_modpack_metadata(
        instance_id,
        Some(imported.instance.mc_version),
        Some(imported.instance.loader),
        Some(imported.instance.loader_version),
        imported.instance.modpack_source,
        final_version,
        platform,
        project_id,
        file_id,
    )?;

    progress.emit("done", 1, 1, "Cập nhật Modpack hoàn tất!".to_string());

    let mut all_warnings = imported.warnings;
    all_warnings.extend(sync_warnings);

    Ok(ModpackUpdateApplyResult {
        instance: updated_instance,
        mods_installed: imported.mods_installed,
        mods_failed: 0,
        overrides_applied,
        backup_path: backup_path.map(|p| p.to_string_lossy().to_string()),
        warnings: all_warnings,
    })
}

/// Retries a filesystem operation briefly to survive transient Windows Defender / indexer locks (os error 32).
fn retry_fs_op<T, F>(mut op: F) -> std::io::Result<T>
where
    F: FnMut() -> std::io::Result<T>,
{
    let mut last_err = None;
    for attempt in 0..8 {
        match op() {
            Ok(v) => return Ok(v),
            Err(e) => {
                let raw = e.raw_os_error();
                let is_transient = matches!(raw, Some(32) | Some(33) | Some(5));
                last_err = Some(e);
                if !is_transient || attempt == 7 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250 * (attempt as u64 + 1)));
            }
        }
    }
    Err(last_err.unwrap())
}

/// Returns `true` if `a` and `b` both exist as files with identical size and SHA-1 hash.
fn files_are_identical(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    if !ma.is_file() || !mb.is_file() || ma.len() != mb.len() {
        return false;
    }
    match (archive::compute_file_sha1(a), archive::compute_file_sha1(b)) {
        (Ok(ha), Ok(hb)) => ha == hb,
        _ => false,
    }
}

/// Copies `src` directory recursively into `dst`, skipping identical files and retrying transient locks.
/// When `soft_warnings` is `Some`, locked files are logged as warnings instead of aborting the update.
fn copy_dir_recursive(
    src: &Path,
    dst: &Path,
    mut soft_warnings: Option<&mut Vec<String>>,
) -> Result<usize> {
    let mut copied = 0usize;
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copied += copy_dir_recursive(&from, &to, soft_warnings.as_deref_mut())?;
        } else if from.is_file() {
            if files_are_identical(&from, &to) {
                continue;
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            match retry_fs_op(|| fs::copy(&from, &to)) {
                Ok(_) => copied += 1,
                Err(err) => {
                    if let Some(ref mut warns) = soft_warnings {
                        warns.push(format!(
                            "Bỏ qua file đang bị khóa {}: {}",
                            to.display(),
                            err
                        ));
                    } else {
                        return Err(err)
                            .with_context(|| format!("Không ghi được file {}", to.display()));
                    }
                }
            }
        }
    }
    Ok(copied)
}

/// Synchronizes a freshly imported staging modpack directory into an existing target instance:
/// - Backs up `<target>/mods` to `<target>/.ume-modpack-backup/mods`
/// - Syncs `<target>/mods` file-by-file (skipping unchanged JARs; immune to Windows Explorer folder locks)
/// - Copies all other pack files/overrides while strictly preserving user data (`saves`, `options.txt`, etc.)
pub fn sync_staging_to_target_instance(
    staging_dir: &Path,
    target_dir: &Path,
) -> Result<(Option<PathBuf>, usize, Vec<String>)> {
    let target_mods = target_dir.join("mods");
    let staging_mods = staging_dir.join("mods");
    let backup_root = target_dir.join(".ume-modpack-backup");
    let backup_mods = backup_root.join("mods");
    let mut warnings = Vec::new();

    // 1. Backup existing mods folder (copy file-by-file so open Explorer handles never fail with os error 32)
    let backup_created = if target_mods.is_dir() {
        fs::create_dir_all(&backup_root)?;
        if backup_mods.exists() {
            let _ = retry_fs_op(|| fs::remove_dir_all(&backup_mods));
        }
        copy_dir_recursive(&target_mods, &backup_mods, Some(&mut warnings))?;
        Some(backup_mods)
    } else {
        None
    };

    // 2. Sync staging/mods -> target/mods file-by-file (never deletes/renames the mods directory handle itself)
    if staging_mods.is_dir() {
        fs::create_dir_all(&target_mods)?;

        // Collect all entry names present in staging/mods
        let mut staging_names = std::collections::HashSet::new();
        for entry in fs::read_dir(&staging_mods)? {
            let entry = entry?;
            staging_names.insert(entry.file_name());
        }

        // Remove stale files/dirs in target/mods that are no longer in the new modpack
        for entry in fs::read_dir(&target_mods)? {
            let entry = entry?;
            if !staging_names.contains(&entry.file_name()) {
                let path = entry.path();
                if path.is_dir() {
                    let _ = retry_fs_op(|| fs::remove_dir_all(&path));
                } else {
                    retry_fs_op(|| fs::remove_file(&path))
                        .with_context(|| format!("Không xóa được mod cũ {}", path.display()))?;
                }
            }
        }

        // Move or copy every changed file from staging/mods into target/mods
        for entry in fs::read_dir(&staging_mods)? {
            let entry = entry?;
            let from = entry.path();
            let to = target_mods.join(entry.file_name());
            if from.is_dir() {
                copy_dir_recursive(&from, &to, Some(&mut warnings))?;
            } else if from.is_file() {
                if files_are_identical(&from, &to) {
                    continue;
                }
                if to.exists() {
                    let _ = retry_fs_op(|| fs::remove_file(&to));
                }
                if retry_fs_op(|| fs::rename(&from, &to)).is_err() {
                    retry_fs_op(|| fs::copy(&from, &to))
                        .with_context(|| format!("Không cập nhật được mod {}", to.display()))?;
                }
            }
        }
    }

    // 3. Merge pack overrides (config, defaultconfigs, kubejs, scripts, resourcepacks, shaderpacks...)
    //    while skipping preserved user files/directories
    let mut overrides_applied = 0usize;
    if staging_dir.is_dir() {
        for entry in fs::read_dir(staging_dir)? {
            let entry = entry?;
            let fname = entry.file_name();
            let Some(name_str) = fname.to_str() else {
                continue;
            };
            if is_preserved_user_entry(name_str) {
                continue;
            }
            let from = entry.path();
            let to = target_dir.join(&fname);
            if from.is_dir() {
                overrides_applied += copy_dir_recursive(&from, &to, Some(&mut warnings))?;
            } else if from.is_file() {
                if files_are_identical(&from, &to) {
                    continue;
                }
                match retry_fs_op(|| fs::copy(&from, &to)) {
                    Ok(_) => overrides_applied += 1,
                    Err(err) => warnings.push(format!(
                        "Bỏ qua file đang bị khóa {}: {}",
                        to.display(),
                        err
                    )),
                }
            }
        }
    }

    Ok((backup_created, overrides_applied, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_modpack_link_input() {
        assert_eq!(
            parse_modpack_link_input("123456").unwrap(),
            ("curseforge".to_string(), "123456".to_string())
        );
        assert_eq!(
            parse_modpack_link_input("https://www.curseforge.com/minecraft/modpacks/linggango/files/999").unwrap(),
            (
                "curseforge".to_string(),
                "minecraft/modpacks/linggango".to_string()
            )
        );
        assert_eq!(
            parse_modpack_link_input("https://modrinth.com/modpack/fabulously-optimized/version/1.0").unwrap(),
            ("modrinth".to_string(), "fabulously-optimized".to_string())
        );
        assert_eq!(
            parse_modpack_link_input("mr:fabulously-optimized").unwrap(),
            ("modrinth".to_string(), "fabulously-optimized".to_string())
        );
        assert!(parse_modpack_link_input("random text").is_err());
    }

    #[test]
    fn test_sync_staging_preserves_user_data_and_swaps_mods() {
        let base = std::env::temp_dir().join(format!(
            "ume_pack_update_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        let target = base.join("target");
        let staging = base.join("staging");

        fs::create_dir_all(target.join("mods")).unwrap();
        fs::create_dir_all(target.join("saves/MyWorld")).unwrap();
        fs::create_dir_all(target.join("xaero")).unwrap();
        fs::write(target.join("mods/old-dropped.jar"), b"old").unwrap();
        fs::write(target.join("mods/shared.jar"), b"v1").unwrap();
        fs::write(target.join("saves/MyWorld/level.dat"), b"my-world").unwrap();
        fs::write(target.join("options.txt"), b"fov:90").unwrap();
        fs::write(target.join("servers.dat"), b"my-server").unwrap();
        fs::write(target.join("xaero/waypoints.txt"), b"home").unwrap();

        fs::create_dir_all(staging.join("mods")).unwrap();
        fs::create_dir_all(staging.join("config")).unwrap();
        fs::write(staging.join("mods/shared.jar"), b"v2").unwrap();
        fs::write(staging.join("mods/new-required.jar"), b"new").unwrap();
        fs::write(staging.join("config/pack.toml"), b"updated=true").unwrap();
        fs::write(staging.join("options.txt"), b"fov:70").unwrap();

        let (backup, overrides, warnings) = sync_staging_to_target_instance(&staging, &target).unwrap();
        assert!(warnings.is_empty());

        // Mods swapped cleanly
        assert!(!target.join("mods/old-dropped.jar").exists());
        assert_eq!(fs::read(target.join("mods/shared.jar")).unwrap(), b"v2");
        assert_eq!(
            fs::read(target.join("mods/new-required.jar")).unwrap(),
            b"new"
        );

        // Old mods backed up
        let backup_dir = backup.expect("backup should exist");
        assert_eq!(fs::read(backup_dir.join("old-dropped.jar")).unwrap(), b"old");

        // Pack config applied
        assert_eq!(overrides, 1);
        assert_eq!(
            fs::read(target.join("config/pack.toml")).unwrap(),
            b"updated=true"
        );

        // User data strictly preserved
        assert_eq!(
            fs::read(target.join("saves/MyWorld/level.dat")).unwrap(),
            b"my-world"
        );
        assert_eq!(fs::read(target.join("options.txt")).unwrap(), b"fov:90");
        assert_eq!(
            fs::read(target.join("servers.dat")).unwrap(),
            b"my-server"
        );
        assert_eq!(
            fs::read(target.join("xaero/waypoints.txt")).unwrap(),
            b"home"
        );

        let _ = fs::remove_dir_all(&base);
    }
}
