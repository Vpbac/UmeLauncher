use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;

use crate::models::{
    InstalledMod, ModLoader, ModpackImportResult, ModrinthSearchResponse, ModrinthSearchResult,
};
use crate::modpack::archive::{
    self, build_forgecdn_urls, classify_zip_asset, curseforge_class_id_to_subdir,
    cfwidget_meta_to_subdir, download_file_streaming_cached, fetch_cfwidget_project,
    safe_join_relative, ProgressReporter,
};
use crate::modpack::mods;
use crate::storage::Storage;

const CF_API_BASE: &str = "https://api.curseforge.com/v1";
const CF_TIMEOUT: Duration = Duration::from_secs(15);

pub fn resolve_curseforge_api_key(storage: &Storage) -> Option<String> {
    if let Some(k) = storage
        .get_settings()
        .curseforge_api_key
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        return Some(k);
    }
    std::env::var("CURSEFORGE_API_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub(crate) fn loader_to_cf_id(loader: ModLoader) -> Option<u32> {
    match loader {
        ModLoader::Forge => Some(1),
        ModLoader::Fabric => Some(4),
        ModLoader::Quilt => Some(5),
        ModLoader::NeoForge => Some(6),
        ModLoader::Vanilla => None,
    }
}

fn loader_keyword(loader: ModLoader) -> &'static str {
    match loader {
        ModLoader::Forge => "forge",
        ModLoader::Fabric => "fabric",
        ModLoader::Quilt => "quilt",
        ModLoader::NeoForge => "neoforge",
        ModLoader::Vanilla => "vanilla",
    }
}

/// Extracts a CFWidget lookup target (`<numeric_id>` or `minecraft/mc-mods/<slug>`)
/// from a raw CurseForge URL or numeric project ID.
pub fn parse_curseforge_direct_input(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Some(trimmed.to_string());
    }
    if let Ok(url) = reqwest::Url::parse(trimmed) {
        let host = url.host_str().unwrap_or("").to_ascii_lowercase();
        if host == "curseforge.com" || host == "www.curseforge.com" || host == "legacy.curseforge.com"
        {
            let path = url.path().trim_matches('/');
            if path.starts_with("minecraft/") {
                // Strip trailing `/files/...` or `/download/...` if pasted from a file page
                let parts: Vec<&str> = path.split('/').collect();
                if parts.len() >= 3 {
                    return Some(format!("{}/{}/{}", parts[0], parts[1], parts[2]));
                }
            }
        }
    }
    None
}

async fn fetch_cfwidget_by_target(
    client: &reqwest::Client,
    target: &str,
) -> Option<Value> {
    if let Ok(pid) = target.parse::<u64>() {
        return fetch_cfwidget_project(client, pid).await;
    }
    let url = format!("https://api.cfwidget.com/{}", target.trim_start_matches('/'));
    for attempt in 0..3 {
        if let Ok(resp) = client.get(&url).timeout(CF_TIMEOUT).send().await {
            let status = resp.status();
            if status == reqwest::StatusCode::ACCEPTED
                || status == reqwest::StatusCode::TOO_MANY_REQUESTS
                || status.is_server_error()
            {
                tokio::time::sleep(Duration::from_millis(1200 * (attempt as u64 + 1))).await;
                continue;
            }
            if status.is_success() {
                if let Ok(json) = resp.json::<Value>().await {
                    if json.get("id").and_then(|v| v.as_u64()).is_some() {
                        return Some(json);
                    }
                }
            }
        }
        if attempt < 2 {
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
    }
    None
}

fn cfwidget_json_to_search_result(json: &Value, default_type: &str) -> Option<ModrinthSearchResult> {
    let id = json.get("id")?.as_u64()?;
    let title = json
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("CurseForge Project")
        .to_string();
    let summary = json
        .get("summary")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let thumbnail = json
        .get("thumbnail")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let downloads = json
        .get("downloads")
        .and_then(|d| d.get("total"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let author = json
        .get("members")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|m| m.get("username"))
        .and_then(|v| v.as_str())
        .unwrap_or("CurseForge")
        .to_string();
    let categories: Vec<String> = json
        .get("categories")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|c| c.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let project_type = match json
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        s if s.contains("modpack") => "modpack".to_string(),
        s if s.contains("resource") || s.contains("texture") => "resourcepack".to_string(),
        s if s.contains("shader") => "shader".to_string(),
        s if s.contains("mod") => "mod".to_string(),
        _ => default_type.to_string(),
    };

    Some(ModrinthSearchResult {
        project_id: id.to_string(),
        slug: id.to_string(),
        title,
        description: summary,
        author,
        icon_url: thumbnail,
        downloads,
        follows: 0,
        categories,
        versions: Vec::new(),
        project_type,
        date_modified: json
            .get("created_at")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

pub async fn search_curseforge(
    storage: &Storage,
    client: &reqwest::Client,
    query: &str,
    project_type: Option<&str>,
    mc_version: Option<&str>,
    loader: Option<ModLoader>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<ModrinthSearchResponse> {
    let ptype = project_type.unwrap_or("modpack");
    let limit = limit.unwrap_or(20).clamp(1, 50);
    let offset = offset.unwrap_or(0);

    // 1. Direct CurseForge URL or numeric Project ID works even WITHOUT an API key (via CFWidget)
    if let Some(direct_target) = parse_curseforge_direct_input(query) {
        if let Some(json) = fetch_cfwidget_by_target(client, &direct_target).await {
            if let Some(hit) = cfwidget_json_to_search_result(&json, ptype) {
                return Ok(ModrinthSearchResponse {
                    hits: vec![hit],
                    offset: 0,
                    limit: 1,
                    total_hits: 1,
                });
            }
        }
    }

    // 2. Full keyword/browse search via official CurseForge Core API (requires user API key)
    let Some(api_key) = resolve_curseforge_api_key(storage) else {
        bail!(
            "Chưa có CurseForge API Key trong Settings. Bạn có thể dán trực tiếp link CurseForge (ví dụ https://www.curseforge.com/minecraft/mc-mods/jei) hoặc Project ID vào ô tìm kiếm để cài không cần key, hoặc nhập CurseForge API Key miễn phí trong Settings."
        );
    };

    let class_id: u32 = match ptype {
        "modpack" => 4471,
        "resourcepack" => 12,
        "shader" => 6552,
        "datapack" => 6945,
        _ => 6, // Mods
    };

    let mut req = client
        .get(format!("{}/mods/search", CF_API_BASE))
        .header("x-api-key", &api_key)
        .timeout(CF_TIMEOUT)
        .query(&[
            ("gameId", "432"),
            ("classId", &class_id.to_string()),
            ("sortField", "2"), // Popularity
            ("sortOrder", "desc"),
            ("pageSize", &limit.to_string()),
            ("index", &offset.to_string()),
        ]);

    let trimmed = query.trim();
    if !trimmed.is_empty() {
        req = req.query(&[("searchFilter", trimmed)]);
    }
    if let Some(mc) = mc_version.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.query(&[("gameVersion", mc)]);
    }
    let loader_applicable = !matches!(ptype, "resourcepack" | "shader" | "datapack");
    if loader_applicable {
        if let Some(ldr) = loader.and_then(loader_to_cf_id) {
            req = req.query(&[("modLoaderType", &ldr.to_string())]);
        }
    }

    let resp = req
        .send()
        .await
        .context("Failed to connect to CurseForge API")?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        bail!(
            "CurseForge API returned {} ({})",
            status,
            body.chars().take(160).collect::<String>()
        );
    }

    let json: Value = resp.json().await.context("Invalid CurseForge search JSON")?;
    let total_hits = json
        .get("pagination")
        .and_then(|p| p.get("totalCount"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;

    let mut hits = Vec::new();
    if let Some(arr) = json.get("data").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(id) = item.get("id").and_then(|v| v.as_u64()) else {
                continue;
            };
            let title = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown")
                .to_string();
            let slug = item
                .get("slug")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let description = item
                .get("summary")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let author = item
                .get("authors")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|x| x.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("CurseForge")
                .to_string();
            let icon_url = item
                .get("logo")
                .and_then(|l| l.get("thumbnailUrl").or_else(|| l.get("url")))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let downloads = item
                .get("downloadCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let categories: Vec<String> = item
                .get("categories")
                .and_then(|v| v.as_array())
                .map(|c_arr| {
                    c_arr
                        .iter()
                        .filter_map(|c| c.get("name").and_then(|v| v.as_str()).map(str::to_string))
                        .take(5)
                        .collect()
                })
                .unwrap_or_default();
            let date_modified = item
                .get("dateModified")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            hits.push(ModrinthSearchResult {
                project_id: id.to_string(),
                slug,
                title,
                description,
                author,
                icon_url,
                downloads,
                follows: 0,
                categories,
                versions: Vec::new(),
                project_type: ptype.to_string(),
                date_modified,
            });
        }
    }

    Ok(ModrinthSearchResponse {
        hits,
        offset,
        limit,
        total_hits,
    })
}

struct ResolvedCfDownload {
    file_id: u64,
    filename: String,
    urls: Vec<String>,
    subdir: &'static str,
}

async fn resolve_best_cf_file(
    storage: &Storage,
    client: &reqwest::Client,
    project_id: u64,
    file_id: Option<u64>,
    mc_version: Option<&str>,
    loader: Option<ModLoader>,
) -> Result<ResolvedCfDownload> {
    let api_key = resolve_curseforge_api_key(storage);

    // 1. Official CurseForge API path (if API key configured)
    if let Some(ref key) = api_key {
        // Fetch classId for subdir routing
        let mut subdir = "mods";
        if let Ok(r) = client
            .get(format!("{}/mods/{}", CF_API_BASE, project_id))
            .header("x-api-key", key)
            .timeout(CF_TIMEOUT)
            .send()
            .await
        {
            if r.status().is_success() {
                if let Ok(j) = r.json::<Value>().await {
                    if let Some(cid) = j.get("data").and_then(|d| d.get("classId")).and_then(|v| v.as_u64()) {
                        subdir = curseforge_class_id_to_subdir(cid);
                    }
                }
            }
        }

        if let Some(fid) = file_id {
            if let Ok(r) = client
                .get(format!("{}/mods/{}/files/{}", CF_API_BASE, project_id, fid))
                .header("x-api-key", key)
                .timeout(CF_TIMEOUT)
                .send()
                .await
            {
                if r.status().is_success() {
                    if let Ok(j) = r.json::<Value>().await {
                        if let Some(data) = j.get("data") {
                            if let Some(fname) = data.get("fileName").and_then(|v| v.as_str()) {
                                let mut urls = Vec::new();
                                if let Some(dl) = data.get("downloadUrl").and_then(|v| v.as_str()) {
                                    if !dl.is_empty() {
                                        urls.push(dl.to_string());
                                    }
                                }
                                urls.extend(build_forgecdn_urls(fid, fname));
                                return Ok(ResolvedCfDownload {
                                    file_id: fid,
                                    filename: fname.to_string(),
                                    urls,
                                    subdir,
                                });
                            }
                        }
                    }
                }
            }
        } else {
            let mut req = client
                .get(format!("{}/mods/{}/files", CF_API_BASE, project_id))
                .header("x-api-key", key)
                .timeout(CF_TIMEOUT)
                .query(&[("pageSize", "20")]);
            if let Some(mc) = mc_version.filter(|s| !s.is_empty()) {
                req = req.query(&[("gameVersion", mc)]);
            }
            if let Some(ldr) = loader.and_then(loader_to_cf_id) {
                req = req.query(&[("modLoaderType", &ldr.to_string())]);
            }
            if let Ok(r) = req.send().await {
                if r.status().is_success() {
                    if let Ok(j) = r.json::<Value>().await {
                        if let Some(arr) = j.get("data").and_then(|v| v.as_array()) {
                            // Prefer release (releaseType == 1), then first available
                            let chosen = arr
                                .iter()
                                .find(|f| f.get("releaseType").and_then(|v| v.as_u64()) == Some(1))
                                .or_else(|| arr.first());
                            if let Some(data) = chosen {
                                if let (Some(fid), Some(fname)) = (
                                    data.get("id").and_then(|v| v.as_u64()),
                                    data.get("fileName").and_then(|v| v.as_str()),
                                ) {
                                    let mut urls = Vec::new();
                                    if let Some(dl) = data.get("downloadUrl").and_then(|v| v.as_str())
                                    {
                                        if !dl.is_empty() {
                                            urls.push(dl.to_string());
                                        }
                                    }
                                    urls.extend(build_forgecdn_urls(fid, fname));
                                    return Ok(ResolvedCfDownload {
                                        file_id: fid,
                                        filename: fname.to_string(),
                                        urls,
                                        subdir,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Fallback via CFWidget (zero API key needed!)
    let json = fetch_cfwidget_project(client, project_id)
        .await
        .ok_or_else(|| anyhow!("Không thể tra cứu project CurseForge #{}", project_id))?;
    let subdir = cfwidget_meta_to_subdir(&json);
    let files = json
        .get("files")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("Project CurseForge #{} không có file tải nào", project_id))?;

    let chosen = if let Some(fid) = file_id {
        files
            .iter()
            .find(|f| f.get("id").and_then(|v| v.as_u64()) == Some(fid))
    } else {
        let ldr_kw = loader.map(loader_keyword);
        // Exact MC version + loader match
        files
            .iter()
            .rev()
            .find(|f| {
                let versions: Vec<String> = f
                    .get("versions")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_ascii_lowercase()))
                            .collect()
                    })
                    .unwrap_or_default();
                let mc_ok = mc_version
                    .map(|mc| versions.iter().any(|v| v == &mc.to_ascii_lowercase()))
                    .unwrap_or(true);
                let ldr_ok = ldr_kw
                    .map(|kw| {
                        versions.iter().any(|v| v == kw)
                            || f.get("name")
                                .and_then(|n| n.as_str())
                                .map(|n| n.to_ascii_lowercase().contains(kw))
                                .unwrap_or(false)
                    })
                    .unwrap_or(true);
                mc_ok && ldr_ok
            })
            // Fallback: exact MC version only
            .or_else(|| {
                let mc = mc_version?;
                files.iter().rev().find(|f| {
                    f.get("versions")
                        .and_then(|v| v.as_array())
                        .map(|arr| arr.iter().any(|x| x.as_str() == Some(mc)))
                        .unwrap_or(false)
                })
            })
            // Fallback: latest file
            .or_else(|| files.last())
    };

    let f = chosen.ok_or_else(|| {
        anyhow!(
            "Không tìm thấy file CurseForge tương thích cho project #{}",
            project_id
        )
    })?;
    let fid = f
        .get("id")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| anyhow!("Thiếu file ID từ CFWidget"))?;
    let fname = f
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("Thiếu tên file từ CFWidget"))?;

    Ok(ResolvedCfDownload {
        file_id: fid,
        filename: fname.to_string(),
        urls: build_forgecdn_urls(fid, fname),
        subdir,
    })
}

pub async fn install_curseforge_mod(
    storage: &Storage,
    client: &reqwest::Client,
    instance_id: &str,
    project_id: u64,
    file_id: Option<u64>,
) -> Result<InstalledMod> {
    let instance = storage
        .get_instance(instance_id)
        .ok_or_else(|| anyhow!("Instance not found: {}", instance_id))?;

    let resolved = resolve_best_cf_file(
        storage,
        client,
        project_id,
        file_id,
        Some(&instance.mc_version),
        Some(instance.loader),
    )
    .await?;

    let game_dir = PathBuf::from(&instance.game_dir);
    let target_dir = game_dir.join(resolved.subdir);
    let dest = safe_join_relative(&target_dir, &resolved.filename)?;
    let cache_dir = storage.cache_dir();

    let mut downloaded = false;
    let mut last_err = String::new();
    for url in &resolved.urls {
        match download_file_streaming_cached(
            client,
            url,
            &dest,
            None,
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
            Err(e) => last_err = e.to_string(),
        }
    }

    if !downloaded {
        bail!(
            "Không tải được file CurseForge {} (project #{}): {}",
            resolved.filename,
            project_id,
            last_err
        );
    }

    // Re-route .zip if it's actually a resourcepack or shaderpack
    let final_dest = if resolved.subdir == "mods"
        && resolved.filename.to_ascii_lowercase().ends_with(".zip")
    {
        if let Some(detected) = classify_zip_asset(&dest) {
            if detected != "mods" {
                let alt_dest = safe_join_relative(&game_dir.join(detected), &resolved.filename)?;
                if let Some(parent) = alt_dest.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::rename(&dest, &alt_dest).is_ok() {
                    alt_dest
                } else {
                    dest
                }
            } else {
                dest
            }
        } else {
            dest
        }
    } else {
        dest
    };

    mods::inspect_mod_file(&final_dest)
}

/// Installs a CurseForge resource pack, shader, datapack, or mod into an explicit target folder.
pub async fn install_curseforge_asset(
    storage: &Storage,
    client: &reqwest::Client,
    instance_id: &str,
    project_id: u64,
    file_id: Option<u64>,
    asset_type: &str,
    world: Option<&str>,
) -> Result<InstalledMod> {
    let instance = storage
        .get_instance(instance_id)
        .ok_or_else(|| anyhow!("Instance not found: {}", instance_id))?;

    let resolved = resolve_best_cf_file(
        storage,
        client,
        project_id,
        file_id,
        Some(&instance.mc_version),
        None,
    )
    .await?;

    let game_dir = PathBuf::from(&instance.game_dir);
    let target_dir = match asset_type {
        "resourcepack" => game_dir.join("resourcepacks"),
        "shader" => game_dir.join("shaderpacks"),
        "datapack" => {
            let world = world
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .context("Chọn một world để cài datapack")?;
            if world.contains('/') || world.contains('\\') || world.contains("..") {
                anyhow::bail!("Tên world không hợp lệ: {}", world);
            }
            game_dir.join("saves").join(world).join("datapacks")
        }
        _ => game_dir.join(resolved.subdir),
    };
    std::fs::create_dir_all(&target_dir)?;
    let dest = safe_join_relative(&target_dir, &resolved.filename)?;
    let cache_dir = storage.cache_dir();

    let mut downloaded = false;
    let mut last_err = String::new();
    for url in &resolved.urls {
        match download_file_streaming_cached(
            client,
            url,
            &dest,
            None,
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
            Err(e) => last_err = e.to_string(),
        }
    }
    if !downloaded {
        bail!(
            "Không tải được file CurseForge {} (project #{}): {}",
            resolved.filename,
            project_id,
            last_err
        );
    }

    let size_bytes = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    Ok(InstalledMod {
        filename: resolved.filename,
        name: format!("CurseForge #{}", project_id),
        enabled: true,
        size_bytes,
        path: dest.to_string_lossy().to_string(),
        mod_id: None,
        version: None,
    })
}

pub async fn install_curseforge_modpack(
    storage: &Storage,
    client: &reqwest::Client,
    project_id: u64,
    file_id: Option<u64>,
    instance_name: Option<String>,
    progress: ProgressReporter,
) -> Result<ModpackImportResult> {
    progress.emit(
        "resolving",
        0,
        1,
        format!("Resolving CurseForge modpack #{}...", project_id),
    );

    let resolved = resolve_best_cf_file(storage, client, project_id, file_id, None, None).await?;
    let cache_dir = storage.cache_dir();
    let pack_path = cache_dir
        .join("curseforge_packs")
        .join(format!("cf-{}-{}-{}", project_id, resolved.file_id, resolved.filename));

    progress.emit(
        "downloading",
        0,
        1,
        format!("Downloading {}...", resolved.filename),
    );

    let mut downloaded = false;
    let mut last_err = String::new();
    for url in &resolved.urls {
        match download_file_streaming_cached(
            client,
            url,
            &pack_path,
            None,
            None,
            Some(cache_dir.as_path()),
            Some((&progress, "downloading", 0, 1, &resolved.filename)),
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
        bail!(
            "Không tải được gói modpack CurseForge #{} ({}): {}",
            project_id,
            resolved.filename,
            last_err
        );
    }

    let mut imported =
        archive::import_modpack_archive(storage, client, &pack_path, instance_name, progress)
            .await?;
    if let Ok(updated) = storage.update_instance_modpack_metadata(
        &imported.instance.id,
        None,
        None,
        None,
        None,
        None,
        Some("curseforge".to_string()),
        Some(project_id.to_string()),
        Some(resolved.file_id.to_string()),
    ) {
        imported.instance = updated;
    }
    Ok(imported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_curseforge_direct_input() {
        assert_eq!(
            parse_curseforge_direct_input("238222").as_deref(),
            Some("238222")
        );
        assert_eq!(
            parse_curseforge_direct_input("https://www.curseforge.com/minecraft/mc-mods/jei")
                .as_deref(),
            Some("minecraft/mc-mods/jei")
        );
        assert_eq!(
            parse_curseforge_direct_input(
                "https://www.curseforge.com/minecraft/modpacks/all-the-mods-9/files/12345"
            )
            .as_deref(),
            Some("minecraft/modpacks/all-the-mods-9")
        );
        assert_eq!(parse_curseforge_direct_input("sodium"), None);
    }
}
