use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::models::{default_skin_providers, ResolvedSkin};

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const BROWSER_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Validates a local PNG skin file (checking the 8-byte PNG magic signature) and returns
/// `Some("data:image/png;base64,...")`, or `Ok(None)` if the path is empty or not a valid PNG.
pub fn read_local_skin_data_url(skin_path: &str) -> Result<Option<String>> {
    let trimmed = skin_path.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    let path = Path::new(trimmed);
    if !path.is_file() {
        return Ok(None);
    }

    let bytes = fs::read(path)?;
    if !is_png(&bytes) {
        return Ok(None);
    }

    Ok(Some(format!(
        "data:image/png;base64,{}",
        base64_encode(&bytes)
    )))
}

/// Copies a validated `.png` skin into `<app_data_dir>/skins/<account_id>.png` so it persists
/// even if the user deletes or moves their original downloaded file.
pub fn copy_skin_to_account_storage(
    app_data_dir: &Path,
    account_id: &str,
    source_png_path: &str,
) -> Result<String> {
    let src = Path::new(source_png_path.trim());
    if !src.is_file() {
        anyhow::bail!("Skin PNG file not found: {}", source_png_path);
    }

    let bytes = fs::read(src)
        .with_context(|| format!("Failed to read skin PNG: {}", src.display()))?;
    if !is_png(&bytes) {
        anyhow::bail!("Selected file is not a valid PNG image: {}", src.display());
    }

    let skins_dir = app_data_dir.join("skins");
    fs::create_dir_all(&skins_dir)?;
    let safe_id: String = account_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let dest = skins_dir.join(format!("{}.png", safe_id));

    // Avoid truncating if source and destination are already the same file
    let same_file = fs::canonicalize(src)
        .ok()
        .zip(fs::canonicalize(&dest).ok())
        .map(|(a, b)| a == b)
        .unwrap_or(false);

    if !same_file {
        fs::write(&dest, &bytes)
            .with_context(|| format!("Failed to save account skin to {}", dest.display()))?;
    }

    Ok(dest.to_string_lossy().to_string())
}

/// Copies a validated cape `.png` into `<app_data_dir>/skins/<account_id>-cape.png`.
pub fn copy_cape_to_account_storage(
    app_data_dir: &Path,
    account_id: &str,
    source_png_path: &str,
) -> Result<String> {
    let src = Path::new(source_png_path.trim());
    if !src.is_file() {
        anyhow::bail!("Cape PNG file not found: {}", source_png_path);
    }
    let bytes = fs::read(src)
        .with_context(|| format!("Failed to read cape PNG: {}", src.display()))?;
    if !is_png(&bytes) {
        anyhow::bail!("Selected file is not a valid PNG image: {}", src.display());
    }

    let skins_dir = app_data_dir.join("skins");
    fs::create_dir_all(&skins_dir)?;
    let safe_id: String = account_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let dest = skins_dir.join(format!("{}-cape.png", safe_id));

    let same_file = fs::canonicalize(src)
        .ok()
        .zip(fs::canonicalize(&dest).ok())
        .map(|(a, b)| a == b)
        .unwrap_or(false);
    if !same_file {
        fs::write(&dest, &bytes)
            .with_context(|| format!("Failed to save account cape to {}", dest.display()))?;
    }
    Ok(dest.to_string_lossy().to_string())
}
/// across Mojang, Ely.by, LittleSkin, TLauncher, and Xyrios, saving the validated PNG to
/// `<cache_dir>/skins/<sha256>.png`.
pub async fn resolve_player_skin_impl(
    client: &reqwest::Client,
    cache_dir: &Path,
    username: &str,
    preferred_source: Option<&str>,
    configured_providers: &[String],
) -> Result<ResolvedSkin> {
    let trimmed = username.trim();
    if trimmed.is_empty() {
        anyhow::bail!("Username or skin URL cannot be empty");
    }

    let skins_cache_dir = cache_dir.join("skins");
    fs::create_dir_all(&skins_cache_dir)?;

    // 1. Direct URL (e.g. `https://xyrios.com/minecraft/skins/<id>` or `https://.../skin.png`)
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        if let Some((png_bytes, model, source)) = fetch_direct_url(client, trimmed).await {
            let saved_path = save_cached_skin(&skins_cache_dir, &png_bytes)?;
            return Ok(ResolvedSkin {
                username: trimmed.to_string(),
                found: true,
                source: Some(source),
                model,
                skin_data_url: Some(format!(
                    "data:image/png;base64,{}",
                    base64_encode(&png_bytes)
                )),
                saved_path: Some(saved_path),
            });
        }
        return Ok(ResolvedSkin {
            username: trimmed.to_string(),
            found: false,
            source: None,
            model: "classic".to_string(),
            skin_data_url: None,
            saved_path: None,
        });
    }

    // 2. Ordered platform lookup
    let pref = preferred_source
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty() && s != "auto");

    let providers: Vec<String> = match pref {
        Some(p) => vec![p],
        None => {
            let mut list = if configured_providers.is_empty() {
                default_skin_providers()
            } else {
                configured_providers.to_vec()
            };
            if !list
                .iter()
                .any(|p| p.eq_ignore_ascii_case("xyrios") || p.eq_ignore_ascii_case("sklauncher"))
            {
                list.push("xyrios".to_string());
            }
            list
        }
    };

    for provider in &providers {
        let hit = match provider.to_lowercase().as_str() {
            "mojang" => fetch_mojang(client, trimmed).await,
            "elyby" => fetch_elyby(client, trimmed).await,
            "littleskin" => fetch_littleskin(client, trimmed).await,
            "tlauncher" => fetch_tlauncher(client, trimmed).await,
            "xyrios" | "sklauncher" => fetch_xyrios(client, trimmed).await,
            _ => None,
        };

        if let Some((png_bytes, model, source)) = hit {
            let saved_path = save_cached_skin(&skins_cache_dir, &png_bytes)?;
            return Ok(ResolvedSkin {
                username: trimmed.to_string(),
                found: true,
                source: Some(source),
                model,
                skin_data_url: Some(format!(
                    "data:image/png;base64,{}",
                    base64_encode(&png_bytes)
                )),
                saved_path: Some(saved_path),
            });
        }
    }

    Ok(ResolvedSkin {
        username: trimmed.to_string(),
        found: false,
        source: None,
        model: "classic".to_string(),
        skin_data_url: None,
        saved_path: None,
    })
}

/// Copies the active account's applied local skin to `<game_dir>/CustomSkinLoader/LocalSkin/skins/<username>.png`
/// and writes `<game_dir>/CustomSkinLoader/CustomSkinLoader.json` using `LocalSkin` first followed by
/// direct online platform fallbacks (zero localhost HTTP server!).
pub fn write_custom_skin_loader_local_config(
    game_dir: &Path,
    account_username: &str,
    account_skin_path: Option<&str>,
    account_skin_model: Option<&str>,
    account_cape_path: Option<&str>,
    providers: &[String],
) -> Result<PathBuf> {
    let csl_dir = game_dir.join("CustomSkinLoader");
    let local_skins_dir = csl_dir.join("LocalSkin").join("skins");
    let local_capes_dir = csl_dir.join("LocalSkin").join("capes");
    fs::create_dir_all(&local_skins_dir)?;
    fs::create_dir_all(&local_capes_dir)?;

    let target_local_png = local_skins_dir.join(format!("{}.png", account_username));
    if let Some(src_str) = account_skin_path.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let src = Path::new(src_str);
        if src.is_file() {
            if let Ok(bytes) = fs::read(src) {
                if is_png(&bytes) {
                    let _ = fs::write(&target_local_png, &bytes);
                }
            }
        }
    } else if target_local_png.is_file() {
        // User cleared their custom local skin -> remove stale LocalSkin file so online fallback works
        let _ = fs::remove_file(&target_local_png);
    }

    let target_local_cape = local_capes_dir.join(format!("{}.png", account_username));
    let has_local_cape = if let Some(src_str) =
        account_cape_path.map(|s| s.trim()).filter(|s| !s.is_empty())
    {
        let src = Path::new(src_str);
        let mut copied = false;
        if src.is_file() {
            if let Ok(bytes) = fs::read(src) {
                if is_png(&bytes) {
                    copied = fs::write(&target_local_cape, &bytes).is_ok();
                }
            }
        }
        if !copied {
            let _ = fs::remove_file(&target_local_cape);
        }
        copied
    } else {
        if target_local_cape.is_file() {
            let _ = fs::remove_file(&target_local_cape);
        }
        false
    };

    let csl_model = match account_skin_model {
        Some(m) if m.eq_ignore_ascii_case("slim") => "slim",
        Some(m) if m.eq_ignore_ascii_case("classic") => "default",
        _ => "auto",
    };

    let mut config = build_custom_skin_loader_local_config(csl_model, providers);
    if has_local_cape {
        if let Some(local_entry) = config
            .get_mut("loadlist")
            .and_then(|v| v.as_array_mut())
            .and_then(|arr| arr.first_mut())
        {
            local_entry["cape"] = json!("LocalSkin/capes/{USERNAME}.png");
        }
    }
    let config_path = csl_dir.join("CustomSkinLoader.json");

    // Preserve user-customized top-level settings and custom loadlist entries if CustomSkinLoader.json already exists
    if config_path.is_file() {
        if let Ok(existing_str) = fs::read_to_string(&config_path) {
            if let Ok(serde_json::Value::Object(mut existing_obj)) =
                serde_json::from_str::<serde_json::Value>(&existing_str)
            {
                let managed_names = [
                    "localskin",
                    "mojang",
                    "elyby",
                    "littleskin",
                    "tlauncher",
                    "xyrios",
                    "sklauncher",
                    "hypercrafthub",
                ];
                let mut merged_loadlist = config
                    .get("loadlist")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();

                if let Some(existing_list) = existing_obj
                    .get("loadlist")
                    .and_then(|v| v.as_array())
                {
                    for entry in existing_list {
                        let name_lower = entry
                            .get("name")
                            .and_then(|n| n.as_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        if !managed_names.contains(&name_lower.as_str()) {
                            merged_loadlist.push(entry.clone());
                        }
                    }
                }

                existing_obj.insert("loadlist".to_string(), serde_json::Value::Array(merged_loadlist));
                config = serde_json::Value::Object(existing_obj);
            }
        }
    }

    fs::write(&config_path, serde_json::to_string_pretty(&config)?)?;
    Ok(config_path)
}

pub fn build_custom_skin_loader_local_config(
    local_model: &str,
    providers: &[String],
) -> serde_json::Value {
    let mut loadlist = vec![json!({
        "name": "LocalSkin",
        "type": "Legacy",
        "checkPNG": false,
        "skin": "LocalSkin/skins/{USERNAME}.png",
        "model": local_model
    })];

    let active_providers: Vec<String> = if providers.is_empty() {
        default_skin_providers()
    } else {
        providers.to_vec()
    };

    for provider in active_providers {
        match provider.to_lowercase().as_str() {
            "mojang" => loadlist.push(json!({
                "name": "Mojang",
                "type": "MojangAPI",
                "apiRoot": "https://api.mojang.com/",
                "sessionRoot": "https://sessionserver.mojang.com/"
            })),
            "elyby" => loadlist.push(json!({
                "name": "ElyBy",
                "type": "ElyByAPI"
            })),
            "littleskin" => loadlist.push(json!({
                "name": "LittleSkin",
                "type": "CustomSkinAPI",
                "root": "https://littleskin.cn/csl/"
            })),
            "tlauncher" => loadlist.push(json!({
                "name": "TLauncher",
                "type": "ElyByAPI",
                "root": "https://auth.tlauncher.org/skin/profile/texture/login/"
            })),
            _ => {}
        }
    }

    json!({
        "enable": true,
        "enableDynamicSkull": true,
        "enableTransparentSkin": true,
        "forceLoadAllTextures": false,
        "enableCape": true,
        "threadPoolSize": 4,
        "enableLogStdOut": false,
        "cacheExpiry": 30,
        "forceUpdateSkull": false,
        "enableLocalProfileCache": false,
        "enableCacheAutoClean": false,
        "forceDisableCache": false,
        "loadlist": loadlist
    })
}

// ============================================================================
// Platform Fetchers (5s timeout, never hang)
// ============================================================================

fn save_cached_skin(skins_cache_dir: &Path, bytes: &[u8]) -> Result<String> {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let hash = hex::encode(hasher.finalize());
    let dest = skins_cache_dir.join(format!("{}.png", hash));
    if !dest.is_file() {
        fs::write(&dest, bytes)?;
    }
    Ok(dest.to_string_lossy().to_string())
}

async fn download_png(client: &reqwest::Client, url: &str) -> Option<Vec<u8>> {
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if !is_png(&bytes) {
        return None;
    }
    Some(bytes.to_vec())
}

async fn fetch_direct_url(
    client: &reqwest::Client,
    raw_url: &str,
) -> Option<(Vec<u8>, String, String)> {
    let is_xyrios = raw_url.to_lowercase().contains("xyrios.com");

    // Ely.by skin catalog page, e.g. https://ely.by/skins/s2646900
    // The page embeds `alight.service.skin = { ..., "skin_url": ..., "is_slim": ... }`.
    if is_elyby_skin_page_url(raw_url) {
        if let Some((bytes, model)) = fetch_elyby_skin_page(client, raw_url).await {
            return Some((bytes, model, "elyby".to_string()));
        }
    }

    if let Some(skin_id) = extract_xyrios_skin_id_from_url(raw_url) {
        let png_url = format!("https://cdn.xyrios.com/skins/{}.png", skin_id);
        let bytes = download_png(client, &png_url).await?;
        let model = fetch_xyrios_page_model(client, raw_url)
            .await
            .unwrap_or_else(|| "classic".to_string());
        return Some((bytes, model, "xyrios".to_string()));
    }

    let path_only = raw_url.split('?').next().unwrap_or(raw_url).to_lowercase();
    if path_only.ends_with(".png") {
        let bytes = download_png(client, raw_url).await?;
        let source = if is_xyrios { "xyrios" } else { "url" };
        return Some((bytes, "classic".to_string(), source.to_string()));
    }

    None
}

fn is_elyby_skin_page_url(raw_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw_url) else {
        return false;
    };
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let Some(rest) = url.path().strip_prefix("/skins/s") else {
        return false;
    };
    (host == "ely.by" || host == "www.ely.by")
        && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
}

async fn fetch_elyby_skin_page(
    client: &reqwest::Client,
    page_url: &str,
) -> Option<(Vec<u8>, String)> {
    let resp = client
        .get(page_url)
        .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let html = resp.text().await.ok()?;
    let (skin_url, model) = parse_elyby_skin_page_html(&html)?;
    let bytes = download_png(client, &skin_url).await?;
    Some((bytes, model))
}

fn parse_elyby_skin_page_html(html: &str) -> Option<(String, String)> {
    let marker = "alight.service.skin = ";
    let rest = &html[html.find(marker)? + marker.len()..];
    let json_str = extract_json_object(rest)?;
    let page: ElyBySkinPage = serde_json::from_str(json_str).ok()?;

    // Only trust texture URLs hosted by Ely.by itself.
    let url = reqwest::Url::parse(&page.skin_url).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if host != "ely.by" || !url.path().starts_with("/storage/skins/") {
        return None;
    }

    let model = if page.is_slim { "slim" } else { "classic" };
    Some((page.skin_url, model.to_string()))
}

/// Returns the first complete JSON object in `input`, respecting quoted strings.
fn extract_json_object(input: &str) -> Option<&str> {
    let start = input.find('{')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (offset, ch) in input[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&input[start..start + offset + 1]);
                }
            }
            _ => {}
        }
    }

    None
}

async fn fetch_xyrios_page_model(client: &reqwest::Client, page_url: &str) -> Option<String> {
    let resp = client
        .get(page_url)
        .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let html = resp.text().await.ok()?;
    parse_xyrios_profile_html(&html).map(|(_, model)| model)
}

async fn fetch_mojang(
    client: &reqwest::Client,
    username: &str,
) -> Option<(Vec<u8>, String, String)> {
    let profile_url = format!(
        "https://api.mojang.com/users/profiles/minecraft/{}",
        username
    );
    let resp = client
        .get(&profile_url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let profile: MojangNameProfile = resp.json().await.ok()?;

    let session_url = format!(
        "https://sessionserver.mojang.com/session/minecraft/profile/{}",
        profile.id
    );
    let sess_resp = client
        .get(&session_url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !sess_resp.status().is_success() {
        return None;
    }
    let session: MojangSessionProfile = sess_resp.json().await.ok()?;
    let tex_prop = session.properties.into_iter().find(|p| p.name == "textures")?;
    let (skin_url, model) = parse_mojang_textures_b64(&tex_prop.value)?;
    let bytes = download_png(client, &skin_url).await?;
    Some((bytes, model, "mojang".to_string()))
}

async fn fetch_elyby(
    client: &reqwest::Client,
    username: &str,
) -> Option<(Vec<u8>, String, String)> {
    let url = format!("https://skinsystem.ely.by/textures/{}", username);
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if resp.status().as_u16() == 204 || !resp.status().is_success() {
        return None;
    }
    let body: TexturePairResponse = resp.json().await.ok()?;
    let skin = body.skin?;
    let bytes = download_png(client, &skin.url).await?;
    let model = skin
        .metadata
        .and_then(|m| m.model)
        .map(|m| if m.eq_ignore_ascii_case("slim") { "slim" } else { "classic" })
        .unwrap_or("classic")
        .to_string();
    Some((bytes, model, "elyby".to_string()))
}

async fn fetch_littleskin(
    client: &reqwest::Client,
    username: &str,
) -> Option<(Vec<u8>, String, String)> {
    let url = format!("https://littleskin.cn/csl/{}.json", username);
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: CslProfileResponse = resp.json().await.ok()?;
    let skins = body.skins?;
    let (remote_hash, model) = if let Some(slim) = skins.slim.filter(|s| !s.is_empty()) {
        (slim, "slim".to_string())
    } else if let Some(def) = skins.default.filter(|s| !s.is_empty()) {
        (def, "classic".to_string())
    } else {
        return None;
    };
    let skin_url = format!("https://littleskin.cn/textures/{}", remote_hash);
    let bytes = download_png(client, &skin_url).await?;
    Some((bytes, model, "littleskin".to_string()))
}

async fn fetch_tlauncher(
    client: &reqwest::Client,
    username: &str,
) -> Option<(Vec<u8>, String, String)> {
    let url = format!(
        "http://auth.tlauncher.org/skin/profile/texture/login/{}",
        username
    );
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: TexturePairResponse = resp.json().await.ok()?;
    let skin = body.skin?;
    let bytes = download_png(client, &skin.url).await?;
    let model = skin
        .metadata
        .and_then(|m| m.model)
        .map(|m| if m.eq_ignore_ascii_case("slim") { "slim" } else { "classic" })
        .unwrap_or("classic")
        .to_string();
    Some((bytes, model, "tlauncher".to_string()))
}

async fn fetch_xyrios(
    client: &reqwest::Client,
    username: &str,
) -> Option<(Vec<u8>, String, String)> {
    let url = format!("https://xyrios.com/minecraft/profiles/{}", username);
    let resp = client
        .get(&url)
        .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let html = resp.text().await.ok()?;
    let (skin_url, model) = parse_xyrios_profile_html(&html)?;
    let bytes = download_png(client, &skin_url).await?;
    Some((bytes, model, "xyrios".to_string()))
}

// ============================================================================
// Parsing & Zero-Dependency Base64 Helpers
// ============================================================================

#[derive(Debug, Deserialize)]
struct MojangNameProfile {
    id: String,
}

#[derive(Debug, Deserialize)]
struct ElyBySkinPage {
    skin_url: String,
    #[serde(default)]
    is_slim: bool,
}

#[derive(Debug, Deserialize)]
struct MojangSessionProfile {
    #[serde(default)]
    properties: Vec<MojangProperty>,
}

#[derive(Debug, Deserialize)]
struct MojangProperty {
    name: String,
    value: String,
}

#[derive(Debug, Deserialize)]
struct MojangTexturesPayload {
    textures: Option<MojangTexturesMap>,
}

#[derive(Debug, Deserialize)]
struct MojangTexturesMap {
    #[serde(rename = "SKIN")]
    skin: Option<TextureUrlItem>,
}

#[derive(Debug, Deserialize)]
struct TexturePairResponse {
    #[serde(rename = "SKIN")]
    skin: Option<TextureUrlItem>,
}

#[derive(Debug, Deserialize)]
struct TextureUrlItem {
    url: String,
    metadata: Option<TextureMetadata>,
}

#[derive(Debug, Deserialize)]
struct TextureMetadata {
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CslProfileResponse {
    skins: Option<CslSkinsMap>,
}

#[derive(Debug, Deserialize)]
struct CslSkinsMap {
    default: Option<String>,
    slim: Option<String>,
}

pub fn parse_mojang_textures_b64(b64: &str) -> Option<(String, String)> {
    let decoded = base64_decode(b64).ok()?;
    let payload: MojangTexturesPayload = serde_json::from_slice(&decoded).ok()?;
    let skin = payload.textures?.skin?;
    let model = skin
        .metadata
        .and_then(|m| m.model)
        .map(|m| if m.eq_ignore_ascii_case("slim") { "slim" } else { "classic" })
        .unwrap_or("classic")
        .to_string();
    Some((skin.url, model))
}

pub fn extract_xyrios_skin_id_from_url(raw_url: &str) -> Option<String> {
    let without_query = raw_url
        .split(['?', '#'])
        .next()
        .unwrap_or(raw_url)
        .trim_end_matches('/');
    let lower = without_query.to_lowercase();
    let marker = "xyrios.com/minecraft/skins/";
    let idx = lower.find(marker)?;
    let rest = &without_query[idx + marker.len()..];
    let id = rest.split('/').next().unwrap_or("").trim();
    if id.len() >= 4
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Some(id.to_string())
    } else {
        None
    }
}

fn extract_html_attr(html: &str, attr_name: &str) -> Option<String> {
    let double_pat = format!("{}=\"", attr_name);
    if let Some(idx) = html.find(&double_pat) {
        let rest = &html[idx + double_pat.len()..];
        if let Some(end) = rest.find('"') {
            let val = rest[..end].trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

pub fn parse_xyrios_profile_html(html: &str) -> Option<(String, String)> {
    let skin_url = extract_html_attr(html, "data-minecraft--skin-viewer-skin-url-value")?;
    let model = extract_html_attr(html, "data-minecraft--skin-viewer-model-type-value")
        .map(|m| if m.eq_ignore_ascii_case("slim") { "slim" } else { "classic" })
        .unwrap_or("classic")
        .to_string();
    Some((skin_url, model))
}

fn is_png(bytes: &[u8]) -> bool {
    bytes.len() >= PNG_MAGIC.len() && &bytes[..PNG_MAGIC.len()] == PNG_MAGIC
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }

    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    let mut i = 0;
    while i < cleaned.len() {
        let c0 = cleaned[i];
        let c1 = *cleaned.get(i + 1).context("Invalid base64 length")?;
        let c2 = cleaned.get(i + 2).copied().unwrap_or(b'=');
        let c3 = cleaned.get(i + 3).copied().unwrap_or(b'=');

        let v0 = val(c0).context("Invalid base64 character")? as u32;
        let v1 = val(c1).context("Invalid base64 character")? as u32;
        let v2 = if c2 == b'=' { 0 } else { val(c2).context("Invalid base64 character")? as u32 };
        let v3 = if c3 == b'=' { 0 } else { val(c3).context("Invalid base64 character")? as u32 };

        let triple = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((triple >> 16) & 0xFF) as u8);
        if c2 != b'=' {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if c3 != b'=' {
            out.push((triple & 0xFF) as u8);
        }
        i += 4;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_local_skin_data_url_and_copy() {
        let tmp = std::env::temp_dir().join(format!("ume-skin-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        let valid_png = tmp.join("skin.png");
        let mut bytes = PNG_MAGIC.to_vec();
        bytes.extend_from_slice(&[1, 2, 3, 4]);
        fs::write(&valid_png, &bytes).unwrap();

        let data_url = read_local_skin_data_url(valid_png.to_str().unwrap())
            .unwrap()
            .unwrap();
        assert!(data_url.starts_with("data:image/png;base64,"));

        let stored = copy_skin_to_account_storage(&tmp, "acc-123", valid_png.to_str().unwrap())
            .unwrap();
        assert!(Path::new(&stored).is_file());

        // Re-copying from the already-stored path should succeed without truncating
        let stored_again = copy_skin_to_account_storage(&tmp, "acc-123", &stored).unwrap();
        assert_eq!(fs::read(&stored_again).unwrap(), bytes);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    #[ignore]
    async fn live_resolve_provider_diagnostics() {
        let client = reqwest::Client::builder()
            .user_agent(BROWSER_USER_AGENT)
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap();
        let cache = std::env::temp_dir().join("ume-live-skin-diag");
        let _ = fs::create_dir_all(&cache);

        for user in ["Notch", "FBK72", "Nemu_chill", "Steve"] {
            for provider in ["mojang", "elyby", "littleskin", "tlauncher", "xyrios"] {
                match resolve_player_skin_impl(&client, &cache, user, Some(provider), &[]).await {
                    Ok(r) => println!(
                        "{user} / {provider}: found={} source={:?} model={} path={:?}",
                        r.found, r.source, r.model, r.saved_path
                    ),
                    Err(e) => println!("{user} / {provider}: ERROR {e:#}"),
                }
            }
        }

        for url in [
            "https://ely.by/skins/s2646900",
            "https://ely.by/skins/s3327603",
        ] {
            match resolve_player_skin_impl(&client, &cache, url, None, &[]).await {
                Ok(r) => println!(
                    "{url}: found={} source={:?} model={} path={:?}",
                    r.found, r.source, r.model, r.saved_path
                ),
                Err(e) => println!("{url}: ERROR {e:#}"),
            }
        }

        let _ = fs::remove_dir_all(&cache);
    }

    #[test]
    fn test_parse_elyby_skin_page_html() {
        let html = r#"<script al-stop>
        alight.service.comments = {"paging":{"limit":40,"offset":0,"totalCount":0,"prev":null,"next":null},"data":[]};
        alight.service.skin = {"id":3327603,"skin_url":"https:\/\/ely.by\/storage\/skins\/534780c219164cb9be6607044ce1f3ff.png","name":"Shirakami Fubuki","description":"","is_1_8":true,"is_slim":true,"count_views_total":1155};
        alight.service.skin.storers = [{"id":1,"nickname":"x"}];
        </script>"#;

        let (url, model) = parse_elyby_skin_page_html(html).unwrap();
        assert_eq!(
            url,
            "https://ely.by/storage/skins/534780c219164cb9be6607044ce1f3ff.png"
        );
        assert_eq!(model, "slim");

        let classic = r#"alight.service.skin = {"skin_url":"https:\/\/ely.by\/storage\/skins\/abc123.png","is_slim":false};"#;
        let (url, model) = parse_elyby_skin_page_html(classic).unwrap();
        assert_eq!(url, "https://ely.by/storage/skins/abc123.png");
        assert_eq!(model, "classic");

        // Texture URLs from other hosts are rejected.
        let bad = r#"alight.service.skin = {"skin_url":"https:\/\/evil.example\/skins\/abc.png","is_slim":false};"#;
        assert!(parse_elyby_skin_page_html(bad).is_none());
    }

    #[test]
    fn test_is_elyby_skin_page_url() {
        assert!(is_elyby_skin_page_url("https://ely.by/skins/s2646900"));
        assert!(is_elyby_skin_page_url(
            "https://www.ely.by/skins/s3327603?foo=bar"
        ));
        assert!(!is_elyby_skin_page_url("https://ely.by/skins"));
        assert!(!is_elyby_skin_page_url(
            "https://ely.by/skins?tags[]=Hololive"
        ));
        assert!(!is_elyby_skin_page_url(
            "https://example.com/skins/s2646900"
        ));
        assert!(!is_elyby_skin_page_url(
            "https://ely.by/storage/skins/abc.png"
        ));
    }

    #[test]
    fn test_write_custom_skin_loader_local_config() {
        let tmp = std::env::temp_dir().join(format!("ume-csl-local-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        let src_png = tmp.join("player.png");
        let mut bytes = PNG_MAGIC.to_vec();
        bytes.extend_from_slice(&[9, 8, 7, 6]);
        fs::write(&src_png, &bytes).unwrap();

        let cfg_path = write_custom_skin_loader_local_config(
            &tmp,
            "VPBAC",
            Some(src_png.to_str().unwrap()),
            Some("slim"),
            None,
            &[
                "mojang".to_string(),
                "elyby".to_string(),
                "littleskin".to_string(),
                "tlauncher".to_string(),
            ],
        )
        .unwrap();

        assert!(cfg_path.is_file());
        let local_skin = tmp.join("CustomSkinLoader/LocalSkin/skins/VPBAC.png");
        assert!(local_skin.is_file());
        assert_eq!(fs::read(&local_skin).unwrap(), bytes);

        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
        let list = parsed["loadlist"].as_array().unwrap();
        assert_eq!(list[0]["name"], "LocalSkin");
        assert_eq!(list[0]["type"], "Legacy");
        assert_eq!(list[0]["skin"], "LocalSkin/skins/{USERNAME}.png");
        assert_eq!(list[0]["model"], "slim");
        assert_eq!(list[1]["name"], "Mojang");
        assert_eq!(list[2]["name"], "ElyBy");
        assert_eq!(list[3]["name"], "LittleSkin");
        assert_eq!(list[4]["name"], "TLauncher");
        assert_eq!(list[4]["type"], "ElyByAPI");
        assert_eq!(
            list[4]["root"],
            "https://auth.tlauncher.org/skin/profile/texture/login/"
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
