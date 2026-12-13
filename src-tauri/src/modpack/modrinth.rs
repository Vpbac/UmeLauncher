use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use futures_util::stream::{self, StreamExt};
use serde::Deserialize;

use crate::models::{
    InstalledMod, ModLoader, ModpackImportResult, ModrinthFile, ModrinthSearchResponse,
    ModrinthSearchResult, ModrinthVersion,
};
use crate::modpack::archive::{
    download_file_streaming_cached, import_modpack_archive, safe_join_relative, ProgressReporter,
};
use crate::modpack::mods::inspect_mod_file;
use crate::storage::Storage;

const MODRINTH_API_BASE: &str = "https://api.modrinth.com/v2";
const API_TIMEOUT: Duration = Duration::from_secs(10);

pub fn loader_to_modrinth_slug(loader: ModLoader) -> Option<&'static str> {
    match loader {
        ModLoader::Fabric => Some("fabric"),
        ModLoader::Quilt => Some("quilt"),
        ModLoader::Forge => Some("forge"),
        ModLoader::NeoForge => Some("neoforge"),
        ModLoader::Vanilla => None,
    }
}

// ============================================================================
// Raw Modrinth API v2 Response Models
// ============================================================================

#[derive(Debug, Deserialize)]
struct ApiSearchResponse {
    #[serde(default)]
    hits: Vec<ApiSearchHit>,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    limit: u32,
    #[serde(default)]
    total_hits: u32,
}

#[derive(Debug, Deserialize)]
struct ApiSearchHit {
    project_id: String,
    slug: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    follows: u64,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    versions: Vec<String>,
    #[serde(default)]
    project_type: String,
    #[serde(default)]
    date_modified: String,
}

#[derive(Debug, Deserialize)]
struct ApiVersion {
    id: String,
    project_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    version_number: String,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    version_type: String,
    #[serde(default)]
    files: Vec<ApiVersionFile>,
    #[serde(default)]
    date_published: String,
}

#[derive(Debug, Deserialize)]
struct ApiVersionFile {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    hashes: ApiFileHashes,
}

#[derive(Debug, Default, Deserialize)]
struct ApiFileHashes {
    sha1: Option<String>,
    sha512: Option<String>,
}

impl From<ApiVersion> for ModrinthVersion {
    fn from(v: ApiVersion) -> Self {
        ModrinthVersion {
            id: v.id,
            project_id: v.project_id,
            name: v.name,
            version_number: v.version_number,
            game_versions: v.game_versions,
            loaders: v.loaders,
            version_type: v.version_type,
            files: v
                .files
                .into_iter()
                .map(|f| ModrinthFile {
                    url: f.url,
                    filename: f.filename,
                    primary: f.primary,
                    size: f.size,
                    sha1: f.hashes.sha1,
                    sha512: f.hashes.sha512,
                })
                .collect(),
            date_published: v.date_published,
        }
    }
}

// ============================================================================
// Search & Version Queries
// ============================================================================

/// Searches Modrinth API v2 using facets for project_type, mc_version, and loader.
pub async fn search_modrinth(
    http_client: &reqwest::Client,
    query: &str,
    project_type: Option<&str>,
    mc_version: Option<&str>,
    loader: Option<ModLoader>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<ModrinthSearchResponse> {
    let mut facets: Vec<Vec<String>> = Vec::new();

    if let Some(pt) = project_type.map(str::trim).filter(|s| !s.is_empty()) {
        facets.push(vec![format!("project_type:{}", pt)]);
    }
    if let Some(ver) = mc_version.map(str::trim).filter(|s| !s.is_empty()) {
        facets.push(vec![format!("versions:{}", ver)]);
    }
    if let Some(ldr) = loader.and_then(loader_to_modrinth_slug) {
        facets.push(vec![format!("categories:{}", ldr)]);
    }

    let limit_val = limit.unwrap_or(20).clamp(1, 100);
    let offset_val = offset.unwrap_or(0);

    let mut params: Vec<(String, String)> = vec![
        ("query".to_string(), query.to_string()),
        ("limit".to_string(), limit_val.to_string()),
        ("offset".to_string(), offset_val.to_string()),
    ];

    if !facets.is_empty() {
        let facets_json = serde_json::to_string(&facets)?;
        params.push(("facets".to_string(), facets_json));
    }

    let url = format!("{}/search", MODRINTH_API_BASE);
    let resp = http_client
        .get(&url)
        .timeout(API_TIMEOUT)
        .query(&params)
        .send()
        .await
        .context("Failed to contact Modrinth search API")?;

    if !resp.status().is_success() {
        bail!("Modrinth search API returned HTTP {}", resp.status());
    }

    let api_res: ApiSearchResponse = resp
        .json()
        .await
        .context("Failed to parse Modrinth search response")?;

    Ok(ModrinthSearchResponse {
        hits: api_res
            .hits
            .into_iter()
            .map(|h| ModrinthSearchResult {
                project_id: h.project_id,
                slug: h.slug,
                title: h.title,
                description: h.description,
                author: h.author,
                icon_url: h.icon_url,
                downloads: h.downloads,
                follows: h.follows,
                categories: h.categories,
                versions: h.versions,
                project_type: h.project_type,
                date_modified: h.date_modified,
            })
            .collect(),
        offset: api_res.offset,
        limit: api_res.limit,
        total_hits: api_res.total_hits,
    })
}

/// Fetches project versions from Modrinth `/project/{id}/version` with optional filters.
pub async fn get_modrinth_versions(
    http_client: &reqwest::Client,
    project_id: &str,
    mc_version: Option<&str>,
    loader: Option<ModLoader>,
) -> Result<Vec<ModrinthVersion>> {
    let mut params: Vec<(String, String)> = Vec::new();

    if let Some(ver) = mc_version.map(str::trim).filter(|s| !s.is_empty()) {
        params.push((
            "game_versions".to_string(),
            serde_json::to_string(&[ver])?,
        ));
    }
    if let Some(ldr) = loader.and_then(loader_to_modrinth_slug) {
        params.push(("loaders".to_string(), serde_json::to_string(&[ldr])?));
    }

    let url = format!("{}/project/{}/version", MODRINTH_API_BASE, project_id.trim());
    let resp = http_client
        .get(&url)
        .timeout(API_TIMEOUT)
        .query(&params)
        .send()
        .await
        .with_context(|| format!("Failed to fetch Modrinth versions for '{}'", project_id))?;

    if !resp.status().is_success() {
        bail!(
            "Modrinth versions API returned HTTP {} for '{}'",
            resp.status(),
            project_id
        );
    }

    let versions: Vec<ApiVersion> = resp
        .json()
        .await
        .context("Failed to parse Modrinth versions response")?;

    Ok(versions.into_iter().map(ModrinthVersion::from).collect())
}

async fn get_modrinth_version_by_id(
    http_client: &reqwest::Client,
    version_id: &str,
) -> Result<ModrinthVersion> {
    let url = format!("{}/version/{}", MODRINTH_API_BASE, version_id.trim());
    let resp = http_client
        .get(&url)
        .timeout(API_TIMEOUT)
        .send()
        .await
        .with_context(|| format!("Failed to fetch Modrinth version '{}'", version_id))?;

    if !resp.status().is_success() {
        bail!(
            "Modrinth version API returned HTTP {} for '{}'",
            resp.status(),
            version_id
        );
    }

    let ver: ApiVersion = resp
        .json()
        .await
        .context("Failed to parse Modrinth version response")?;
    Ok(ModrinthVersion::from(ver))
}

// ============================================================================
// 1-Click Modrinth Modpack & Mod Installers
// ============================================================================

/// Downloads the primary `.mrpack` file for a Modrinth modpack and runs the `.mrpack` importer.
pub async fn install_modrinth_modpack(
    storage: &Storage,
    http_client: &reqwest::Client,
    project_id: &str,
    version_id: Option<&str>,
    instance_name: Option<String>,
    progress: ProgressReporter,
) -> Result<ModpackImportResult> {
    progress.emit(
        "resolving",
        0,
        1,
        format!("Fetching Modrinth metadata for '{}'...", project_id),
    );

    let version = if let Some(vid) = version_id.map(str::trim).filter(|s| !s.is_empty()) {
        get_modrinth_version_by_id(http_client, vid).await?
    } else {
        let versions = get_modrinth_versions(http_client, project_id, None, None).await?;
        versions
            .into_iter()
            .next()
            .with_context(|| format!("No versions found for Modrinth modpack '{}'", project_id))?
    };

    let mrpack_file = version
        .files
        .iter()
        .find(|f| f.primary && f.filename.to_ascii_lowercase().ends_with(".mrpack"))
        .or_else(|| {
            version
                .files
                .iter()
                .find(|f| f.filename.to_ascii_lowercase().ends_with(".mrpack"))
        })
        .or_else(|| version.files.iter().find(|f| f.primary))
        .or_else(|| version.files.first())
        .context("Modrinth modpack version contains no downloadable files")?;

    let cache_dir = storage.cache_dir();
    let temp_dir = cache_dir.join("modpacks");
    fs::create_dir_all(&temp_dir)?;
    let safe_fname = PathBuf::from(&mrpack_file.filename)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("pack.mrpack")
        .to_string();
    let temp_path = temp_dir.join(format!("{}-{}", version.id, safe_fname));

    progress.emit(
        "downloading",
        0,
        1,
        format!("Downloading {}...", safe_fname),
    );

    download_file_streaming_cached(
        http_client,
        &mrpack_file.url,
        &temp_path,
        mrpack_file.sha1.as_deref(),
        mrpack_file.sha512.as_deref(),
        Some(&cache_dir),
        Some((&progress, "downloading", 0, 1, &safe_fname)),
    )
    .await?;

    let result =
        import_modpack_archive(storage, http_client, &temp_path, instance_name, progress).await;

    let _ = fs::remove_file(&temp_path);

    result
}

/// Picks the best version from a Modrinth version list (preferring `release`, then first available).
fn pick_best_version(versions: Vec<ModrinthVersion>) -> Option<ModrinthVersion> {
    if let Some(pos) = versions
        .iter()
        .position(|v| v.version_type.eq_ignore_ascii_case("release"))
    {
        Some(versions.into_iter().nth(pos).unwrap())
    } else {
        versions.into_iter().next()
    }
}

/// Downloads a specific ModrinthVersion's primary `.jar` into `mods_dir` and returns `InstalledMod`.
async fn download_mod_version_to_dir(
    http_client: &reqwest::Client,
    mods_dir: &std::path::Path,
    cache_dir: &std::path::Path,
    version: &ModrinthVersion,
) -> Result<InstalledMod> {
    fs::create_dir_all(mods_dir)
        .with_context(|| format!("Failed to create mods directory: {}", mods_dir.display()))?;

    let jar_file = version
        .files
        .iter()
        .find(|f| f.primary && f.filename.to_ascii_lowercase().ends_with(".jar"))
        .or_else(|| version.files.iter().find(|f| f.primary))
        .or_else(|| version.files.first())
        .context("Modrinth version contains no downloadable files")?;

    let safe_fname = PathBuf::from(&jar_file.filename)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("mod.jar")
        .to_string();

    let dest = safe_join_relative(mods_dir, &safe_fname)?;
    download_file_streaming_cached(
        http_client,
        &jar_file.url,
        &dest,
        jar_file.sha1.as_deref(),
        jar_file.sha512.as_deref(),
        Some(cache_dir),
        None,
    )
    .await?;

    inspect_mod_file(&dest)
}

/// Downloads the primary `.jar` for a Modrinth mod into `<instance.game_dir>/mods/` with SHA-1 verification.
pub async fn install_modrinth_mod(
    storage: &Storage,
    http_client: &reqwest::Client,
    instance_id: &str,
    project_id: &str,
    version_id: Option<&str>,
) -> Result<InstalledMod> {
    let instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;

    let version = if let Some(vid) = version_id.map(str::trim).filter(|s| !s.is_empty()) {
        get_modrinth_version_by_id(http_client, vid).await?
    } else {
        let versions = get_modrinth_versions(
            http_client,
            project_id,
            Some(&instance.mc_version),
            Some(instance.loader),
        )
        .await?;
        pick_best_version(versions).with_context(|| {
            format!(
                "No compatible Modrinth version of '{}' found for MC {} ({:?})",
                project_id, instance.mc_version, instance.loader
            )
        })?
    };

    let mods_dir = PathBuf::from(&instance.game_dir).join("mods");
    let cache_dir = storage.cache_dir();
    download_mod_version_to_dir(http_client, &mods_dir, &cache_dir, &version).await
}

/// 1-click FPS Boost Pack installer!
pub async fn install_fps_mod_pack(
    storage: &Storage,
    http_client: &reqwest::Client,
    instance_id: &str,
) -> Result<Vec<InstalledMod>> {
    let instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;

    let (primary_renderer_slugs, extra_slugs): (&[&str], &[&str]) = match instance.loader {
        ModLoader::Fabric | ModLoader::Quilt => (
            &["sodium"],
            &[
                "lithium",
                "ferrite-core",
                "immediatelyfast",
                "entityculling",
                "modernfix",
            ],
        ),
        ModLoader::Forge => (
            &["embeddium"],
            &["ferrite-core", "entityculling", "modernfix"],
        ),
        ModLoader::NeoForge => (
            &["embeddium", "sodium"],
            &[
                "ferrite-core",
                "immediatelyfast",
                "entityculling",
                "modernfix",
            ],
        ),
        ModLoader::Vanilla => {
            bail!(
                "FPS Boost Pack requires a modded loader (Fabric, Quilt, Forge, or NeoForge). Instance '{}' is Vanilla.",
                instance.name
            );
        }
    };

    let mods_dir = PathBuf::from(&instance.game_dir).join("mods");
    let cache_dir = storage.cache_dir();
    let mut installed: Vec<InstalledMod> = Vec::new();

    // 1. Install the first compatible rendering engine mod (avoiding Sodium + Embeddium conflict)
    for slug in primary_renderer_slugs {
        if let Ok(versions) = get_modrinth_versions(
            http_client,
            slug,
            Some(&instance.mc_version),
            Some(instance.loader),
        )
        .await
        {
            if let Some(best) = pick_best_version(versions) {
                if let Ok(mod_info) =
                    download_mod_version_to_dir(http_client, &mods_dir, &cache_dir, &best).await
                {
                    installed.push(mod_info);
                    break;
                }
            }
        }
    }

    // 2. Install remaining FPS optimization mods in parallel
    let owned_slugs: Vec<String> = extra_slugs.iter().map(|s| (*s).to_string()).collect();
    let extra_installed: Vec<InstalledMod> = stream::iter(owned_slugs)
        .map(|slug| {
            let client = http_client.clone();
            let mc_ver = instance.mc_version.clone();
            let loader = instance.loader;
            let md = mods_dir.clone();
            let cd = cache_dir.clone();
            async move {
                let versions =
                    get_modrinth_versions(&client, &slug, Some(&mc_ver), Some(loader))
                        .await
                        .ok()?;
                let best = pick_best_version(versions)?;
                download_mod_version_to_dir(&client, &md, &cd, &best)
                    .await
                    .ok()
            }
        })
        .buffer_unordered(8)
        .filter_map(|opt| async move { opt })
        .collect()
        .await;

    installed.extend(extra_installed);

    if installed.is_empty() {
        bail!(
            "No compatible FPS Boost mods were found on Modrinth for Minecraft {} ({:?})",
            instance.mc_version,
            instance.loader
        );
    }

    Ok(installed)
}
