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
    // Loader facets only apply to mods and modpacks. Resource packs, shaders, and datapacks
    // are loader-agnostic; filtering them by loader would hide every result.
    let loader_applicable = !matches!(
        project_type.map(str::trim),
        Some("resourcepack") | Some("shader") | Some("datapack")
    );
    if loader_applicable {
        if let Some(ldr) = loader.and_then(loader_to_modrinth_slug) {
            facets.push(vec![format!("categories:{}", ldr)]);
        }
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

    let mut imported = result?;
    if let Ok(updated) = storage.update_instance_modpack_metadata(
        &imported.instance.id,
        None,
        None,
        None,
        None,
        Some(version.version_number.clone()),
        Some("modrinth".to_string()),
        Some(project_id.to_string()),
        Some(version.id.clone()),
    ) {
        imported.instance = updated;
    }
    Ok(imported)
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
    install_modrinth_asset(
        storage,
        http_client,
        instance_id,
        project_id,
        version_id,
        "mod",
        None,
    )
    .await
}

/// Installs a Modrinth resource pack, shader pack, datapack, or mod into the correct game folder.
/// Datapacks are placed in the selected world's `datapacks` folder because vanilla Minecraft
/// only loads them per-world.
pub async fn install_modrinth_asset(
    storage: &Storage,
    http_client: &reqwest::Client,
    instance_id: &str,
    project_id: &str,
    version_id: Option<&str>,
    asset_type: &str,
    world: Option<&str>,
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
            if asset_type == "mod" { Some(instance.loader) } else { None },
        )
        .await?;
        pick_best_version(versions).with_context(|| {
            format!(
                "No compatible Modrinth version of '{}' found for MC {}",
                project_id, instance.mc_version
            )
        })?
    };

    let file = version
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| version.files.first())
        .context("Modrinth version contains no downloadable files")?;

    let safe_fname = PathBuf::from(&file.filename)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("download.bin")
        .to_string();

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
        _ => game_dir.join("mods"),
    };
    fs::create_dir_all(&target_dir)
        .with_context(|| format!("Failed to create {}", target_dir.display()))?;

    let dest = safe_join_relative(&target_dir, &safe_fname)?;
    let cache_dir = storage.cache_dir();
    download_file_streaming_cached(
        http_client,
        &file.url,
        &dest,
        file.sha1.as_deref(),
        file.sha512.as_deref(),
        Some(&cache_dir),
        None,
    )
    .await?;

    let size_bytes = fs::metadata(&dest).map(|m| m.len()).unwrap_or(file.size);
    Ok(InstalledMod {
        filename: safe_fname,
        name: if version.name.trim().is_empty() {
            project_id.to_string()
        } else {
            version.name.clone()
        },
        enabled: true,
        size_bytes,
        path: dest.to_string_lossy().to_string(),
        mod_id: None,
        version: Some(version.version_number.clone()),
    })
}


/// Collects lowercased filenames of all active `.jar` files in `mods_dir`.
pub fn collect_existing_mod_filenames(mods_dir: &std::path::Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(mods_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let name = path.file_name()?.to_str()?.to_ascii_lowercase();
            if name.ends_with(".jar") {
                Some(name)
            } else {
                None
            }
        })
        .collect()
}

/// Returns `true` if `existing_lower` already contains a mod from the same family/fork as `slug`.
pub fn is_fps_mod_family_present(slug: &str, existing_lower: &[String]) -> bool {
    let patterns: &[&str] = match slug {
        "sodium" | "embeddium" => &["sodium", "embeddium", "emberbium", "rubidium", "xenon"],
        "modernfix" => &["modernfix"],
        "entityculling" => &["entityculling", "brute-force-culling", "brute_force_culling"],
        "ferrite-core" => &["ferritecore", "ferrite-core"],
        "lithium" => &["lithium", "canary", "radium"],
        "immediatelyfast" => &["immediatelyfast"],
        other => return existing_lower.iter().any(|f| f.contains(other)),
    };

    existing_lower
        .iter()
        .any(|fname| patterns.iter().any(|pat| fname.contains(pat)))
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
    let existing_lower = collect_existing_mod_filenames(&mods_dir);
    let mut installed: Vec<InstalledMod> = Vec::new();
    let mut attempted_any = false;

    // 1. Install the first compatible rendering engine mod (skip if any renderer fork is already present)
    let renderer_already_present = primary_renderer_slugs
        .iter()
        .any(|slug| is_fps_mod_family_present(slug, &existing_lower));

    if !renderer_already_present {
        attempted_any = true;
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
                        download_mod_version_to_dir(http_client, &mods_dir, &cache_dir, &best)
                            .await
                    {
                        installed.push(mod_info);
                        break;
                    }
                }
            }
        }
    }

    // 2. Install remaining FPS optimization mods in parallel (skipping families already present)
    let owned_slugs: Vec<String> = extra_slugs
        .iter()
        .filter(|slug| !is_fps_mod_family_present(slug, &existing_lower))
        .map(|s| (*s).to_string())
        .collect();

    if !owned_slugs.is_empty() {
        attempted_any = true;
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
    }

    if installed.is_empty() && attempted_any {
        bail!(
            "No compatible FPS Boost mods were found on Modrinth for Minecraft {} ({:?})",
            instance.mc_version,
            instance.loader
        );
    }

    Ok(installed)
}

const CUSTOM_SKIN_LOADER_PROJECT_ID: &str = "idMHQ4n2";

fn primary_jar_filename(ver: &ModrinthVersion) -> Option<&str> {
    ver.files
        .iter()
        .find(|f| f.primary && f.filename.to_ascii_lowercase().ends_with(".jar"))
        .or_else(|| ver.files.iter().find(|f| f.primary))
        .or_else(|| ver.files.first())
        .map(|f| f.filename.as_str())
}

fn is_csl_universal_version(ver: &ModrinthVersion) -> bool {
    let fname_is_univ = primary_jar_filename(ver)
        .map(|n| n.to_ascii_lowercase().contains("universal"))
        .unwrap_or(false);
    let ver_is_univ = ver.version_number.to_ascii_lowercase().contains("universal");
    fname_is_univ || ver_is_univ
}

/// Filters CustomSkinLoader Modrinth versions to pick the loader-specific non-conflicting JAR.
/// For Forge, strictly excludes `CustomSkinLoader_Universal-*` (which causes JPMS split-package
/// crashes on Forge 1.17–1.20.x with mods like Entity Texture Features) and selects ForgeV2/ForgeActive/ForgeV1.
pub fn filter_csl_versions_for_loader(
    versions: Vec<ModrinthVersion>,
    loader: ModLoader,
) -> Vec<ModrinthVersion> {
    match loader {
        ModLoader::Forge => {
            let non_univ: Vec<ModrinthVersion> = versions
                .into_iter()
                .filter(|v| !is_csl_universal_version(v))
                .collect();
            let forge_named: Vec<ModrinthVersion> = non_univ
                .iter()
                .filter(|v| {
                    primary_jar_filename(v)
                        .map(|n| n.to_ascii_lowercase().contains("forge"))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            if !forge_named.is_empty() {
                forge_named
            } else {
                non_univ
            }
        }
        ModLoader::NeoForge => {
            let non_univ: Vec<ModrinthVersion> = versions
                .iter()
                .filter(|v| {
                    !is_csl_universal_version(v)
                        && primary_jar_filename(v)
                            .map(|n| {
                                let l = n.to_ascii_lowercase();
                                l.contains("neoforge") || l.contains("forge")
                            })
                            .unwrap_or(false)
                })
                .cloned()
                .collect();
            if !non_univ.is_empty() {
                non_univ
            } else {
                versions
            }
        }
        ModLoader::Fabric | ModLoader::Quilt => {
            let fabric_named: Vec<ModrinthVersion> = versions
                .iter()
                .filter(|v| {
                    !is_csl_universal_version(v)
                        && primary_jar_filename(v)
                            .map(|n| {
                                let l = n.to_ascii_lowercase();
                                l.contains("fabric") || l.contains("quilt")
                            })
                            .unwrap_or(false)
                })
                .cloned()
                .collect();
            if !fabric_named.is_empty() {
                fabric_named
            } else {
                versions
            }
        }
        ModLoader::Vanilla => Vec::new(),
    }
}

/// Removes incompatible `CustomSkinLoader_Universal-*.jar` files on Forge (and stale
/// `<game_dir>/CustomSkinLoader/Core`) so they can be replaced by the Forge-specific JAR.
/// Does NOT touch `.jar.disabled` files so user disabling is respected.
pub fn cleanup_incompatible_csl_universal(game_dir: &std::path::Path, loader: ModLoader) -> bool {
    if loader != ModLoader::Forge {
        return false;
    }
    let mods_dir = game_dir.join("mods");
    let Ok(entries) = fs::read_dir(&mods_dir) else {
        return false;
    };
    let mut removed_any = false;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
            let lower = fname.to_ascii_lowercase();
            if lower.contains("customskinloader")
                && lower.contains("universal")
                && lower.ends_with(".jar")
            {
                if fs::remove_file(&path).is_ok() {
                    removed_any = true;
                }
            }
        }
    }
    if removed_any {
        let core_path = game_dir.join("CustomSkinLoader").join("Core");
        if core_path.is_dir() {
            let _ = fs::remove_dir_all(&core_path);
        } else if core_path.is_file() {
            let _ = fs::remove_file(&core_path);
        }
    }
    removed_any
}

/// Checks whether `<game_dir>/mods/` already contains a CustomSkinLoader JAR
/// (either enabled `.jar` or user-disabled `.jar.disabled`).
pub fn has_custom_skin_loader_in_mods(game_dir: &std::path::Path) -> bool {
    let mods_dir = game_dir.join("mods");
    let Ok(entries) = fs::read_dir(&mods_dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
            let lower = fname.to_ascii_lowercase();
            if lower.contains("customskinloader")
                && (lower.ends_with(".jar") || lower.ends_with(".jar.disabled"))
            {
                return true;
            }
        }
    }
    false
}

/// Re-enables a `.jar.disabled` CustomSkinLoader JAR when the launcher's in-game skin
/// sync is active. Returns the enabled file name when a rename actually happened.
pub fn ensure_custom_skin_loader_enabled(game_dir: &std::path::Path) -> Option<String> {
    let mods_dir = game_dir.join("mods");
    let entries = fs::read_dir(&mods_dir).ok()?;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = fname.to_ascii_lowercase();
        if !lower.contains("customskinloader") || !lower.ends_with(".jar.disabled") {
            continue;
        }

        let enabled_name = &fname[..fname.len() - ".disabled".len()];
        let enabled_path = mods_dir.join(enabled_name);
        if enabled_path.exists() {
            // Another enabled CSL jar is already present; leave it alone.
            continue;
        }

        if fs::rename(&path, &enabled_path).is_ok() {
            return Some(enabled_name.to_string());
        }
    }

    None
}

/// Ensures CustomSkinLoader (`idMHQ4n2` on Modrinth) is installed in `<game_dir>/mods/`
/// for modded instances. Returns `Ok(None)` for Vanilla or if already installed/disabled,
/// or `Ok(Some(filename))` when newly installed.
pub async fn ensure_custom_skin_loader_installed(
    client: &reqwest::Client,
    game_dir: &std::path::Path,
    mc_version: &str,
    loader: ModLoader,
    cache_root: &std::path::Path,
) -> Result<Option<String>> {
    if loader == ModLoader::Vanilla {
        return Ok(None);
    }

    // Auto-migrate: remove incompatible CustomSkinLoader_Universal-*.jar on Forge before checking
    cleanup_incompatible_csl_universal(game_dir, loader);

    if has_custom_skin_loader_in_mods(game_dir) {
        return Ok(None);
    }

    // 1. Try exact (mc_version, loader) match on Modrinth, filtered for loader-specific JAR
    let exact = get_modrinth_versions(
        client,
        CUSTOM_SKIN_LOADER_PROJECT_ID,
        Some(mc_version),
        Some(loader),
    )
    .await
    .unwrap_or_default();
    let mut versions = filter_csl_versions_for_loader(exact, loader);

    // 2. Fallback: fetch all versions for this loader, filter for loader-specific JAR,
    //    and prefer matching major.minor (e.g. "1.20") or latest compatible release
    if versions.is_empty() {
        let all_for_loader = filter_csl_versions_for_loader(
            get_modrinth_versions(
                client,
                CUSTOM_SKIN_LOADER_PROJECT_ID,
                None,
                Some(loader),
            )
            .await
            .unwrap_or_default(),
            loader,
        );

        let major_minor: String = mc_version
            .split('.')
            .take(2)
            .collect::<Vec<_>>()
            .join(".");

        let same_minor: Vec<ModrinthVersion> = all_for_loader
            .iter()
            .filter(|v| {
                v.game_versions.iter().any(|gv| {
                    gv == mc_version || (!major_minor.is_empty() && gv.starts_with(&major_minor))
                })
            })
            .cloned()
            .collect();

        if same_minor.is_empty() {
            return Ok(None);
        }
        versions = same_minor;
    }

    let Some(best) = pick_best_version(versions) else {
        return Ok(None);
    };

    let jar_file = best
        .files
        .iter()
        .find(|f| f.primary && f.filename.to_ascii_lowercase().ends_with(".jar"))
        .or_else(|| best.files.iter().find(|f| f.primary))
        .or_else(|| best.files.first())
        .context("CustomSkinLoader version contains no downloadable files")?;

    let safe_fname = PathBuf::from(&jar_file.filename)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("CustomSkinLoader.jar")
        .to_string();

    let mods_dir = game_dir.join("mods");
    fs::create_dir_all(&mods_dir)
        .with_context(|| format!("Failed to create mods dir: {}", mods_dir.display()))?;
    let dest = safe_join_relative(&mods_dir, &safe_fname)?;

    download_file_streaming_cached(
        client,
        &jar_file.url,
        &dest,
        jar_file.sha1.as_deref(),
        jar_file.sha512.as_deref(),
        Some(cache_root),
        None,
    )
    .await?;

    Ok(Some(safe_fname))
}
