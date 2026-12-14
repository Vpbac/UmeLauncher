use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::models::{LoaderVersionInfo, McVersionInfo, ModLoader};

pub const MOJANG_VERSION_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PistonManifest {
    pub latest: PistonLatest,
    pub versions: Vec<PistonVersionEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PistonLatest {
    pub release: String,
    pub snapshot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PistonVersionEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub version_type: String,
    pub url: String,
    #[serde(rename = "releaseTime")]
    pub release_time: String,
    pub sha1: Option<String>,
}

struct CachedManifest {
    fetched_at: Instant,
    manifest: PistonManifest,
}

static MANIFEST_CACHE: OnceLock<Mutex<Option<CachedManifest>>> = OnceLock::new();
const CACHE_TTL: Duration = Duration::from_secs(15 * 60);

/// Fetches the Mojang Piston Meta v2 version manifest with in-memory & disk caching + offline fallback.
pub async fn fetch_piston_manifest(
    http_client: &reqwest::Client,
    cache_dir: &Path,
) -> Result<PistonManifest> {
    let cache = MANIFEST_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some(ref cached) = *guard {
            if cached.fetched_at.elapsed() < CACHE_TTL {
                return Ok(cached.manifest.clone());
            }
        }
    }

    let disk_cache_path = cache_dir.join("version_manifest_v2.json");

    match http_client
        .get(MOJANG_VERSION_MANIFEST_URL)
        .send()
        .await
        .and_then(|r| r.error_for_status())
    {
        Ok(resp) => {
            let text = resp
                .text()
                .await
                .context("Failed to read Mojang version manifest body")?;
            let manifest: PistonManifest = serde_json::from_str(&text)
                .context("Failed to parse Mojang version_manifest_v2.json")?;
            let _ = fs::create_dir_all(cache_dir);
            let _ = fs::write(&disk_cache_path, &text);
            if let Ok(mut guard) = cache.lock() {
                *guard = Some(CachedManifest {
                    fetched_at: Instant::now(),
                    manifest: manifest.clone(),
                });
            }
            Ok(manifest)
        }
        Err(net_err) => {
            // Fallback to disk cache if offline
            if disk_cache_path.is_file() {
                let text = fs::read_to_string(&disk_cache_path)
                    .context("Failed to read cached version_manifest_v2.json")?;
                let manifest: PistonManifest = serde_json::from_str(&text)
                    .context("Failed to parse cached version_manifest_v2.json")?;
                if let Ok(mut guard) = cache.lock() {
                    *guard = Some(CachedManifest {
                        fetched_at: Instant::now(),
                        manifest: manifest.clone(),
                    });
                }
                Ok(manifest)
            } else {
                Err(anyhow::anyhow!(
                    "Failed to fetch Minecraft versions from Mojang: {}",
                    net_err
                ))
            }
        }
    }
}

pub async fn list_mc_versions_impl(
    http_client: &reqwest::Client,
    cache_dir: &Path,
    include_snapshots: bool,
) -> Result<Vec<McVersionInfo>> {
    let manifest = fetch_piston_manifest(http_client, cache_dir).await?;
    let versions = manifest
        .versions
        .into_iter()
        .filter(|v| include_snapshots || v.version_type == "release")
        .map(|v| McVersionInfo {
            id: v.id,
            version_type: v.version_type,
            release_time: v.release_time,
            url: v.url,
        })
        .collect();
    Ok(versions)
}

#[derive(Debug, Deserialize)]
struct FabricLoaderEntry {
    loader: FabricLoaderMeta,
}

#[derive(Debug, Deserialize)]
struct FabricLoaderMeta {
    version: String,
    #[serde(default)]
    stable: bool,
}

#[derive(Debug, Deserialize)]
struct QuiltLoaderEntry {
    loader: QuiltLoaderMeta,
}

#[derive(Debug, Deserialize)]
struct QuiltLoaderMeta {
    version: String,
}

#[derive(Debug, Deserialize)]
struct ForgePromotions {
    promos: HashMap<String, String>,
}

/// Fetches available loader versions for the given mod loader and Minecraft version.
pub async fn list_loader_versions_impl(
    http_client: &reqwest::Client,
    loader: ModLoader,
    mc_version: &str,
) -> Result<Vec<LoaderVersionInfo>> {
    match loader {
        ModLoader::Vanilla => Ok(vec![LoaderVersionInfo {
            version: mc_version.to_string(),
            stable: true,
            mc_version: Some(mc_version.to_string()),
        }]),
        ModLoader::Fabric => {
            let url = format!(
                "https://meta.fabricmc.net/v2/versions/loader/{}",
                mc_version
            );
            let entries: Vec<FabricLoaderEntry> = http_client
                .get(&url)
                .send()
                .await
                .with_context(|| format!("Failed to fetch Fabric versions for {}", mc_version))?
                .error_for_status()
                .with_context(|| format!("Fabric Meta returned error for {}", mc_version))?
                .json()
                .await
                .context("Failed to parse Fabric loader versions JSON")?;

            Ok(entries
                .into_iter()
                .map(|e| LoaderVersionInfo {
                    version: e.loader.version,
                    stable: e.loader.stable,
                    mc_version: Some(mc_version.to_string()),
                })
                .collect())
        }
        ModLoader::Quilt => {
            let url = format!(
                "https://meta.quiltmc.org/v3/versions/loader/{}",
                mc_version
            );
            let entries: Vec<QuiltLoaderEntry> = http_client
                .get(&url)
                .send()
                .await
                .with_context(|| format!("Failed to fetch Quilt versions for {}", mc_version))?
                .error_for_status()
                .with_context(|| format!("Quilt Meta returned error for {}", mc_version))?
                .json()
                .await
                .context("Failed to parse Quilt loader versions JSON")?;

            Ok(entries
                .into_iter()
                .map(|e| {
                    let stable = !e.loader.version.contains("beta")
                        && !e.loader.version.contains("alpha");
                    LoaderVersionInfo {
                        version: e.loader.version,
                        stable,
                        mc_version: Some(mc_version.to_string()),
                    }
                })
                .collect())
        }
        ModLoader::NeoForge => {
            let url =
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";
            let xml = http_client
                .get(url)
                .send()
                .await
                .context("Failed to fetch NeoForge maven-metadata.xml")?
                .error_for_status()
                .context("NeoForge Maven returned error")?
                .text()
                .await
                .context("Failed to read NeoForge metadata body")?;

            let prefix = neoforge_prefix_for_mc(mc_version);
            let mut versions: Vec<LoaderVersionInfo> = extract_xml_versions(&xml)
                .into_iter()
                .filter(|v| match &prefix {
                    Some(p) => v.starts_with(p),
                    None => true,
                })
                .map(|v| {
                    let stable = !v.contains("beta") && !v.contains("alpha");
                    LoaderVersionInfo {
                        version: v,
                        stable,
                        mc_version: Some(mc_version.to_string()),
                    }
                })
                .collect();

            versions.reverse();
            Ok(versions)
        }
        ModLoader::Forge => {
            let url =
                "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
            let data: ForgePromotions = http_client
                .get(url)
                .send()
                .await
                .context("Failed to fetch Forge promotions_slim.json")?
                .error_for_status()
                .context("Forge promotions endpoint returned error")?
                .json()
                .await
                .context("Failed to parse Forge promotions JSON")?;

            let mut results = Vec::new();
            let rec_key = format!("{}-recommended", mc_version);
            let latest_key = format!("{}-latest", mc_version);

            if let Some(rec) = data.promos.get(&rec_key) {
                results.push(LoaderVersionInfo {
                    version: rec.clone(),
                    stable: true,
                    mc_version: Some(mc_version.to_string()),
                });
            }
            if let Some(latest) = data.promos.get(&latest_key) {
                if !results.iter().any(|r| r.version == *latest) {
                    results.push(LoaderVersionInfo {
                        version: latest.clone(),
                        stable: false,
                        mc_version: Some(mc_version.to_string()),
                    });
                }
            }
            Ok(results)
        }
    }
}

/// NeoForge versions drop the leading `1.` from MC versions: e.g. `1.21.1` -> `21.1.`, `1.21` -> `21.0.`.
fn neoforge_prefix_for_mc(mc_version: &str) -> Option<String> {
    let parts: Vec<&str> = mc_version.split('.').collect();
    if parts.len() >= 2 && parts[0] == "1" {
        let minor = parts[1];
        let patch = parts.get(2).copied().unwrap_or("0");
        Some(format!("{}.{}.", minor, patch))
    } else {
        None
    }
}

fn extract_xml_versions(xml: &str) -> Vec<String> {
    let mut versions = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<version>") {
        let after = &rest[start + "<version>".len()..];
        if let Some(end) = after.find("</version>") {
            let ver = after[..end].trim();
            if !ver.is_empty() {
                versions.push(ver.to_string());
            }
            rest = &after[end + "</version>".len()..];
        } else {
            break;
        }
    }
    versions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_neoforge_prefix() {
        assert_eq!(neoforge_prefix_for_mc("1.21.1"), Some("21.1.".to_string()));
        assert_eq!(neoforge_prefix_for_mc("1.21"), Some("21.0.".to_string()));
        assert_eq!(neoforge_prefix_for_mc("1.20.4"), Some("20.4.".to_string()));
    }

    #[test]
    fn test_extract_xml_versions() {
        let sample = "<versions><version>21.1.10</version><version>21.1.12</version></versions>";
        assert_eq!(
            extract_xml_versions(sample),
            vec!["21.1.10".to_string(), "21.1.12".to_string()]
        );
    }
}
