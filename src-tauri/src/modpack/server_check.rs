use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use zip::ZipArchive;

use crate::models::{ServerModCheckResult, ServerModDiff};
use crate::modpack::mods;
use crate::storage::Storage;

const SLP_TIMEOUT: Duration = Duration::from_secs(8);

const BUILTIN_MOD_IDS: &[&str] = &[
    "minecraft",
    "forge",
    "neoforge",
    "fmlcore",
    "javafmllanguage",
    "lowcodelanguage",
    "mclanguage",
    "fabricloader",
    "fabric-api",
    "java",
];

/// Curated list of well-known server-side utility/performance/admin mods that never
/// need to be installed on the client to join a modded server.
const SERVER_ONLY_MOD_IDS: &[&str] = &[
    "spark",
    "chunky",
    "luckperms",
    "ftbbackups",
    "ftbbackups2",
    "simplebackups",
    "servercore",
    "observable",
    "bluemap",
    "dynmap",
    "discordsrv",
    "krypton",
    "c2me",
    "vmp",
    "noisium",
    "worldedit",
    "worldguard",
    "geyser",
    "floodgate",
    "authme",
    "easyauth",
    "neruina",
    "aiimprovements",
    "smoothchunk",
    "connectivity",
    "packetfixer",
    "fastasyncworldedit",
    "tab",
    "skinsrestorer",
    "betterchunkloading",
    "chunkpregen",
    "alltheleaks",
    "memoryleakfix",
    "serverredirect",
    "crashutilities",
    "ledger",
    "carpet",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedServerMod {
    pub mod_id: String,
    pub version: String,
    pub server_only: bool,
}

fn is_builtin_or_ignored_mod(mod_id: &str) -> bool {
    let lower = mod_id.trim().to_ascii_lowercase();
    lower.is_empty() || BUILTIN_MOD_IDS.iter().any(|b| *b == lower)
}

fn is_known_server_only_mod(mod_id: &str) -> bool {
    let lower = mod_id.trim().to_ascii_lowercase();
    SERVER_ONLY_MOD_IDS.iter().any(|s| *s == lower)
}

fn is_server_only_marker(marker: &str) -> bool {
    let upper = marker.trim().to_ascii_uppercase();
    upper == "IGNORESERVERONLY" || upper.contains("OHNOES")
}

fn is_wildcard_marker(marker: &str) -> bool {
    let upper = marker.trim().to_ascii_uppercase();
    upper.is_empty()
        || upper == "*"
        || upper == "ANY"
        || upper == "NONE"
        || upper == "OHNOES"
        || upper == "IGNORESERVERONLY"
        || upper.contains("OHNOES")
}

/// Parses `host`, `host:port`, or `[ipv6]:port` into `(host, port)`.
pub fn parse_server_address(raw: &str) -> Result<(String, u16)> {
    let trimmed = raw
        .trim()
        .trim_start_matches("minecraft://")
        .trim_end_matches('/');
    if trimmed.is_empty() {
        bail!("Vui lòng nhập địa chỉ IP hoặc tên miền của server (ví dụ play.server.vn:25565).");
    }

    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some((host, after)) = rest.split_once(']') {
            let port = if let Some(p) = after.strip_prefix(':') {
                p.parse::<u16>().context("Cổng (port) server không hợp lệ")?
            } else {
                25565
            };
            return Ok((host.to_string(), port));
        }
    }

    if let Some((host, port_str)) = trimmed.rsplit_once(':') {
        if !host.contains(':') {
            let port = port_str
                .parse::<u16>()
                .context("Cổng (port) server không hợp lệ")?;
            return Ok((host.trim().to_string(), port));
        }
    }

    Ok((trimmed.to_string(), 25565))
}

fn write_varint(buf: &mut Vec<u8>, mut val: i32) {
    loop {
        let mut byte = (val & 0x7F) as u8;
        val = ((val as u32) >> 7) as i32;
        if val != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn write_mc_string(buf: &mut Vec<u8>, s: &str) {
    write_varint(buf, s.len() as i32);
    buf.extend_from_slice(s.as_bytes());
}

async fn read_varint<R: AsyncReadExt + Unpin>(reader: &mut R) -> Result<i32> {
    let mut num_read = 0;
    let mut result: i32 = 0;
    loop {
        let byte = reader.read_u8().await?;
        let value = (byte & 0x7F) as i32;
        result |= value << (7 * num_read);
        num_read += 1;
        if num_read > 5 {
            bail!("VarInt quá dài khi đọc phản hồi server");
        }
        if (byte & 0x80) == 0 {
            break;
        }
    }
    Ok(result)
}

/// Performs a standard Minecraft Server List Ping (SLP) over TCP and returns the raw status JSON.
async fn ping_minecraft_slp(host: &str, port: u16) -> Result<Value> {
    let addr = format!("{}:{}", host, port);
    let mut stream = tokio::time::timeout(SLP_TIMEOUT, TcpStream::connect(&addr))
        .await
        .with_context(|| format!("Hết thời gian kết nối tới server {}", addr))?
        .with_context(|| format!("Không kết nối được tới server {}", addr))?;

    // 1. Handshake packet (ID 0x00, protocol 763, host, port, next_state = 1)
    let mut handshake_data = Vec::new();
    write_varint(&mut handshake_data, 0x00);
    write_varint(&mut handshake_data, 763);
    write_mc_string(&mut handshake_data, host);
    handshake_data.extend_from_slice(&port.to_be_bytes());
    write_varint(&mut handshake_data, 1);

    let mut packet = Vec::new();
    write_varint(&mut packet, handshake_data.len() as i32);
    packet.extend_from_slice(&handshake_data);

    // 2. Status Request packet (length=1, ID=0x00)
    packet.push(0x01);
    packet.push(0x00);

    tokio::time::timeout(SLP_TIMEOUT, stream.write_all(&packet))
        .await
        .context("Gửi yêu cầu ping server bị timeout")??;

    // 3. Read Status Response packet
    let json_str = tokio::time::timeout(SLP_TIMEOUT, async {
        let _packet_len = read_varint(&mut stream).await?;
        let packet_id = read_varint(&mut stream).await?;
        if packet_id != 0x00 {
            bail!("Server trả về packet ID không hợp lệ: {}", packet_id);
        }
        let str_len = read_varint(&mut stream).await?;
        if str_len <= 0 || str_len > 4 * 1024 * 1024 {
            bail!("Độ dài JSON phản hồi server không hợp lệ: {}", str_len);
        }
        let mut json_bytes = vec![0u8; str_len as usize];
        stream.read_exact(&mut json_bytes).await?;
        String::from_utf8(json_bytes).context("JSON phản hồi server không phải UTF-8")
    })
    .await
    .context("Đọc phản hồi từ server bị timeout")??;

    let value: Value =
        serde_json::from_str(&json_str).context("Server trả về JSON trạng thái không hợp lệ")?;
    Ok(value)
}

/// Decodes Forge FML3's optimized 15-bit packed `forgeData.d` buffer into raw bytes.
fn decode_fml3_packed_bytes(packed: &str) -> Option<Vec<u8>> {
    let units: Vec<u16> = packed.encode_utf16().collect();
    if units.len() < 2 {
        return None;
    }
    let size = (units[0] as usize) | ((units[1] as usize) << 15);
    if size > 2 * 1024 * 1024 {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    let mut buffer: u32 = 0;
    let mut bits_in_buf: u32 = 0;
    for &u in &units[2..] {
        if out.len() >= size {
            break;
        }
        buffer |= ((u & 0x7FFF) as u32) << bits_in_buf;
        bits_in_buf += 15;
        while bits_in_buf >= 8 && out.len() < size {
            out.push((buffer & 0xFF) as u8);
            buffer >>= 8;
            bits_in_buf -= 8;
        }
    }
    Some(out)
}

fn read_buf_varint(bytes: &[u8], pos: &mut usize) -> Option<usize> {
    let mut shift = 0u32;
    let mut result = 0usize;
    loop {
        let b = *bytes.get(*pos)?;
        *pos += 1;
        result |= ((b & 0x7F) as usize) << shift;
        if (b & 0x80) == 0 {
            return Some(result);
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
}

fn read_buf_string(bytes: &[u8], pos: &mut usize) -> Option<String> {
    let len = read_buf_varint(bytes, pos)?;
    let end = pos.checked_add(len)?;
    let slice = bytes.get(*pos..end)?;
    *pos = end;
    Some(String::from_utf8_lossy(slice).to_string())
}

/// Parses FML3 binary mod list from `forgeData.d` (`ServerStatusPing` format).
fn parse_fml3_d_mods(packed: &str) -> Vec<ParsedServerMod> {
    let Some(bytes) = decode_fml3_packed_bytes(packed) else {
        return Vec::new();
    };
    let mut pos = 0usize;
    // 1 byte truncated flag + 2-byte big-endian mod count
    if bytes.len() < 3 {
        return Vec::new();
    }
    pos += 1; // truncated bool
    let mod_count = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
    pos += 2;

    let mut mods_out = Vec::new();
    for _ in 0..mod_count {
        let Some(flags) = read_buf_varint(&bytes, &mut pos) else {
            break;
        };
        let channel_count = flags >> 1;
        let is_ignore_server = (flags & 1) != 0;
        let Some(mod_id) = read_buf_string(&bytes, &mut pos) else {
            break;
        };
        let version = if is_ignore_server {
            "IGNORESERVERONLY".to_string()
        } else {
            match read_buf_string(&bytes, &mut pos) {
                Some(v) => v,
                None => break,
            }
        };
        // Inspect channel entries for this mod to check if any channel requires the client
        let mut any_channel_required_on_client = false;
        for _ in 0..channel_count {
            if read_buf_string(&bytes, &mut pos).is_none() {
                return mods_out;
            }
            if read_buf_string(&bytes, &mut pos).is_none() {
                return mods_out;
            }
            let Some(&required_on_client) = bytes.get(pos) else {
                return mods_out;
            };
            pos += 1;
            if required_on_client != 0 {
                any_channel_required_on_client = true;
            }
        }
        let server_only = is_ignore_server
            || (channel_count > 0 && !any_channel_required_on_client)
            || is_server_only_marker(&version)
            || is_known_server_only_mod(&mod_id);
        mods_out.push(ParsedServerMod {
            mod_id,
            version,
            server_only,
        });
    }
    mods_out
}

/// Extracts parsed server mods from a Minecraft server status JSON.
pub fn extract_server_mods_from_status(status: &Value) -> Vec<ParsedServerMod> {
    let mut out = Vec::new();

    // 1. Forge / NeoForge uncompressed `forgeData.mods`
    if let Some(arr) = status
        .pointer("/forgeData/mods")
        .and_then(Value::as_array)
    {
        for item in arr {
            if let Some(id) = item.get("modId").and_then(Value::as_str) {
                let ver = item
                    .get("modmarker")
                    .and_then(Value::as_str)
                    .unwrap_or("*")
                    .to_string();
                let server_only = is_server_only_marker(&ver) || is_known_server_only_mod(id);
                out.push(ParsedServerMod {
                    mod_id: id.to_string(),
                    version: ver,
                    server_only,
                });
            }
        }
    }

    // 2. Forge FML3 compressed `forgeData.d` (large modpacks > 100 mods)
    if out.is_empty() {
        if let Some(packed) = status.pointer("/forgeData/d").and_then(Value::as_str) {
            out.extend(parse_fml3_d_mods(packed));
        }
    }

    // 3. Legacy Forge 1.7–1.12.2 `modinfo.modList`
    if out.is_empty() {
        if let Some(arr) = status
            .pointer("/modinfo/modList")
            .and_then(Value::as_array)
        {
            for item in arr {
                if let Some(id) = item.get("modid").and_then(Value::as_str) {
                    let ver = item
                        .get("version")
                        .and_then(Value::as_str)
                        .unwrap_or("*")
                        .to_string();
                    let server_only = is_server_only_marker(&ver) || is_known_server_only_mod(id);
                    out.push(ParsedServerMod {
                        mod_id: id.to_string(),
                        version: ver,
                        server_only,
                    });
                }
            }
        }
    }

    out
}

fn extract_motd(status: &Value) -> Option<String> {
    let desc = status.get("description")?;
    if let Some(s) = desc.as_str() {
        return Some(s.trim().to_string());
    }
    let mut text = String::new();
    if let Some(t) = desc.get("text").and_then(Value::as_str) {
        text.push_str(t);
    }
    if let Some(extra) = desc.get("extra").and_then(Value::as_array) {
        for part in extra {
            if let Some(t) = part.get("text").and_then(Value::as_str) {
                text.push_str(t);
            } else if let Some(s) = part.as_str() {
                text.push_str(s);
            }
        }
    }
    let cleaned = text.trim().to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// Reads embedded Jar-in-Jar mod IDs from `META-INF/jarjar/metadata.json` so we never
/// falsely flag bundled library mods as missing on the client.
fn extract_jarjar_mod_ids(jar_path: &Path) -> Vec<String> {
    let Ok(file) = File::open(jar_path) else {
        return Vec::new();
    };
    let Ok(mut archive) = ZipArchive::new(file) else {
        return Vec::new();
    };
    let Ok(mut entry) = archive.by_name("META-INF/jarjar/metadata.json") else {
        return Vec::new();
    };
    let mut text = String::new();
    if entry.read_to_string(&mut text).is_err() {
        return Vec::new();
    }
    let Ok(val) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    if let Some(jars) = val.get("jars").and_then(Value::as_array) {
        for j in jars {
            if let Some(art) = j.pointer("/identifier/artifact").and_then(Value::as_str) {
                ids.push(art.to_ascii_lowercase());
            }
        }
    }
    ids
}

/// Scans an instance's `mods/` directory and collects:
/// - enabled mods: `mod_id_lower -> (version, filename)`
/// - disabled mods: `mod_id_lower -> filename`
/// - embedded jarjar IDs: `HashSet<String>`
fn collect_client_mods(
    mods_dir: &Path,
) -> (
    HashMap<String, (Option<String>, String)>,
    HashMap<String, String>,
    HashSet<String>,
    usize,
) {
    let mut enabled_map = HashMap::new();
    let mut disabled_map = HashMap::new();
    let mut jarjar_ids = HashSet::new();
    let mut enabled_count = 0usize;

    let Ok(entries) = fs::read_dir(mods_dir) else {
        return (enabled_map, disabled_map, jarjar_ids, 0);
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = fname.to_ascii_lowercase();
        if !lower.ends_with(".jar") && !lower.ends_with(".jar.disabled") {
            continue;
        }
        let Ok(info) = mods::inspect_mod_file(&path) else {
            continue;
        };
        if info.enabled {
            enabled_count += 1;
            if let Some(id) = info.mod_id {
                enabled_map.insert(id.to_ascii_lowercase(), (info.version, info.filename));
            }
            for jid in extract_jarjar_mod_ids(&path) {
                jarjar_ids.insert(jid);
            }
        } else if let Some(id) = info.mod_id {
            disabled_map.insert(id.to_ascii_lowercase(), info.filename);
        }
    }

    (enabled_map, disabled_map, jarjar_ids, enabled_count)
}

/// Strictly separates server-reported mods and installed client mods into:
/// - `missing_mods`: required on client to join, not installed/enabled
/// - `version_mismatches`: required on client to join, installed with a mismatched version
/// - `server_only_mods`: server-side/optional mods filtered out so they never block joining
/// - `client_only_mods`: enabled client mods not present in the server mod list
fn diff_server_and_client_mods(
    raw_server_mods: &[ParsedServerMod],
    enabled_map: &HashMap<String, (Option<String>, String)>,
    disabled_map: &HashMap<String, String>,
    jarjar_ids: &HashSet<String>,
) -> (
    Vec<ServerModDiff>,
    Vec<ServerModDiff>,
    Vec<ServerModDiff>,
    Vec<String>,
) {
    let mut missing_mods = Vec::new();
    let mut version_mismatches = Vec::new();
    let mut server_only_mods = Vec::new();
    let mut seen_server_ids = HashSet::new();

    for smod in raw_server_mods {
        let key = smod.mod_id.trim().to_ascii_lowercase();
        if is_builtin_or_ignored_mod(&key) || !seen_server_ids.insert(key.clone()) {
            continue;
        }

        if smod.server_only
            || is_server_only_marker(&smod.version)
            || is_known_server_only_mod(&key)
        {
            let (client_version, client_filename) = enabled_map
                .get(&key)
                .map(|(v, f)| (v.clone(), Some(f.clone())))
                .unwrap_or((None, None));
            server_only_mods.push(ServerModDiff {
                mod_id: smod.mod_id.clone(),
                server_version: smod.version.clone(),
                client_version,
                client_filename,
                disabled_filename: disabled_map.get(&key).cloned(),
            });
            continue;
        }

        if let Some((client_ver_opt, client_fname)) = enabled_map.get(&key) {
            if !is_wildcard_marker(&smod.version) {
                if let Some(ref client_ver) = client_ver_opt {
                    if !client_ver.trim().is_empty()
                        && !client_ver.trim().eq_ignore_ascii_case(smod.version.trim())
                    {
                        version_mismatches.push(ServerModDiff {
                            mod_id: smod.mod_id.clone(),
                            server_version: smod.version.clone(),
                            client_version: Some(client_ver.clone()),
                            client_filename: Some(client_fname.clone()),
                            disabled_filename: None,
                        });
                    }
                }
            }
        } else if !jarjar_ids.contains(&key) {
            let disabled_filename = disabled_map.get(&key).cloned();
            missing_mods.push(ServerModDiff {
                mod_id: smod.mod_id.clone(),
                server_version: smod.version.clone(),
                client_version: None,
                client_filename: None,
                disabled_filename,
            });
        }
    }

    let mut client_only_mods = Vec::new();
    if !raw_server_mods.is_empty() {
        for client_id in enabled_map.keys() {
            if is_builtin_or_ignored_mod(client_id) || seen_server_ids.contains(client_id) {
                continue;
            }
            client_only_mods.push(client_id.clone());
        }
    }

    missing_mods.sort_by(|a, b| a.mod_id.to_lowercase().cmp(&b.mod_id.to_lowercase()));
    version_mismatches.sort_by(|a, b| a.mod_id.to_lowercase().cmp(&b.mod_id.to_lowercase()));
    server_only_mods.sort_by(|a, b| a.mod_id.to_lowercase().cmp(&b.mod_id.to_lowercase()));
    client_only_mods.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));

    (
        missing_mods,
        version_mismatches,
        server_only_mods,
        client_only_mods,
    )
}

/// Pings `server_address` and compares its required mods against the installed mods of `instance_id`.
pub async fn check_server_mods(
    storage: &Storage,
    instance_id: &str,
    server_address: &str,
) -> Result<ServerModCheckResult> {
    let instance = storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;

    let (host, port) = parse_server_address(server_address)?;
    let display_addr = if port == 25565 {
        host.clone()
    } else {
        format!("{}:{}", host, port)
    };

    let status = ping_minecraft_slp(&host, port).await?;
    let server_version = status
        .pointer("/version/name")
        .and_then(Value::as_str)
        .map(str::to_string);
    let motd = extract_motd(&status);
    let players_online = status.pointer("/players/online").and_then(Value::as_u64);
    let players_max = status.pointer("/players/max").and_then(Value::as_u64);

    let raw_server_mods = extract_server_mods_from_status(&status);
    let server_exposes_mods = !raw_server_mods.is_empty();

    let mods_dir = PathBuf::from(&instance.game_dir).join("mods");
    let (enabled_map, disabled_map, jarjar_ids, client_mod_count) =
        tokio::task::spawn_blocking(move || collect_client_mods(&mods_dir))
            .await
            .unwrap_or_default();

    let (missing_mods, version_mismatches, server_only_mods, client_only_mods) =
        diff_server_and_client_mods(&raw_server_mods, &enabled_map, &disabled_map, &jarjar_ids);

    let ready_to_join =
        server_exposes_mods && missing_mods.is_empty() && version_mismatches.is_empty();
    let note = if !server_exposes_mods {
        Some(
            "Server này không công khai danh sách mod qua Server List Ping (thường gặp ở Vanilla, Paper, hoặc Fabric chưa cài mod chia sẻ danh sách mod)."
                .to_string(),
        )
    } else if ready_to_join {
        Some("Tất cả mod bắt buộc của server đều khớp — bạn có thể vào server ngay!".to_string())
    } else {
        None
    };

    Ok(ServerModCheckResult {
        server_address: display_addr,
        server_version,
        motd,
        players_online,
        players_max,
        server_mod_count: raw_server_mods.len(),
        client_mod_count,
        server_exposes_mods,
        ready_to_join,
        missing_mods,
        version_mismatches,
        server_only_mods,
        client_only_mods,
        note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn encode_fml3_packed_bytes(raw: &[u8]) -> String {
        let size = raw.len();
        let mut units: Vec<u16> = vec![(size & 0x7FFF) as u16, ((size >> 15) & 0x7FFF) as u16];
        let mut buffer: u32 = 0;
        let mut bits_in_buf: u32 = 0;
        for &b in raw {
            buffer |= (b as u32) << bits_in_buf;
            bits_in_buf += 8;
            while bits_in_buf >= 15 {
                units.push((buffer & 0x7FFF) as u16);
                buffer >>= 15;
                bits_in_buf -= 15;
            }
        }
        if bits_in_buf > 0 {
            units.push((buffer & 0x7FFF) as u16);
        }
        String::from_utf16(&units).expect("valid 15-bit UTF-16")
    }

    fn build_fml3_d_payload(entries: &[(&str, Option<&str>, bool, &[(&str, &str, bool)])]) -> String {
        let mut raw = Vec::new();
        raw.push(0u8); // truncated = false
        raw.extend_from_slice(&(entries.len() as u16).to_be_bytes());
        for &(mod_id, version_opt, is_ignore_server, channels) in entries {
            let flags = ((channels.len() as i32) << 1) | if is_ignore_server { 1 } else { 0 };
            write_varint(&mut raw, flags);
            write_mc_string(&mut raw, mod_id);
            if !is_ignore_server {
                write_mc_string(&mut raw, version_opt.unwrap_or("1.0.0"));
            }
            for &(ch_name, ch_ver, required_on_client) in channels {
                write_mc_string(&mut raw, ch_name);
                write_mc_string(&mut raw, ch_ver);
                raw.push(if required_on_client { 1 } else { 0 });
            }
        }
        encode_fml3_packed_bytes(&raw)
    }

    #[test]
    fn test_parse_server_address() {
        assert_eq!(
            parse_server_address("play.example.com").unwrap(),
            ("play.example.com".to_string(), 25565)
        );
        assert_eq!(
            parse_server_address("127.0.0.1:25570").unwrap(),
            ("127.0.0.1".to_string(), 25570)
        );
        assert_eq!(
            parse_server_address("[::1]:25566").unwrap(),
            ("::1".to_string(), 25566)
        );
        assert!(parse_server_address("").is_err());
    }

    #[test]
    fn test_extract_server_mods_forge_and_legacy() {
        let fml2 = json!({
            "forgeData": {
                "mods": [
                    { "modId": "minecraft", "modmarker": "1.20.1" },
                    { "modId": "jei", "modmarker": "15.2.0.27" },
                    { "modId": "create", "modmarker": "0.5.1.f" }
                ]
            }
        });
        let extracted = extract_server_mods_from_status(&fml2);
        assert_eq!(extracted.len(), 3);
        assert_eq!(
            extracted[1],
            ParsedServerMod {
                mod_id: "jei".to_string(),
                version: "15.2.0.27".to_string(),
                server_only: false,
            }
        );

        let legacy = json!({
            "modinfo": {
                "modList": [
                    { "modid": "twilightforest", "version": "3.11.1021" }
                ]
            }
        });
        let extracted_legacy = extract_server_mods_from_status(&legacy);
        assert_eq!(
            extracted_legacy,
            vec![ParsedServerMod {
                mod_id: "twilightforest".to_string(),
                version: "3.11.1021".to_string(),
                server_only: false,
            }]
        );
    }

    #[test]
    fn test_server_only_mods_curated_and_ignore_marker_never_flagged_missing() {
        let status = json!({
            "forgeData": {
                "mods": [
                    { "modId": "minecraft", "modmarker": "1.20.1" },
                    { "modId": "spark", "modmarker": "1.10.53" },
                    { "modId": "chunky", "modmarker": "1.3.146" },
                    { "modId": "custom_admin_tool", "modmarker": "IGNORESERVERONLY" },
                    { "modId": "create", "modmarker": "0.5.1.f" },
                    { "modId": "jei", "modmarker": "15.2.0.27" }
                ]
            }
        });
        let parsed = extract_server_mods_from_status(&status);

        let mut enabled_map = HashMap::new();
        enabled_map.insert(
            "jei".to_string(),
            (Some("15.2.0.27".to_string()), "jei-15.2.0.27.jar".to_string()),
        );
        enabled_map.insert(
            "oculus".to_string(),
            (Some("1.6.15".to_string()), "oculus-1.6.15.jar".to_string()),
        );

        let (missing, mismatches, server_only, client_only) =
            diff_server_and_client_mods(&parsed, &enabled_map, &HashMap::new(), &HashSet::new());

        let missing_ids: Vec<&str> = missing.iter().map(|m| m.mod_id.as_str()).collect();
        let server_only_ids: Vec<&str> = server_only.iter().map(|m| m.mod_id.as_str()).collect();

        assert_eq!(missing_ids, vec!["create"]);
        assert!(mismatches.is_empty());
        assert_eq!(
            server_only_ids,
            vec!["chunky", "custom_admin_tool", "spark"]
        );
        assert_eq!(client_only, vec!["oculus".to_string()]);
    }

    #[test]
    fn test_fml3_d_required_on_client_and_ignore_server_separation() {
        let packed = build_fml3_d_payload(&[
            // Flagged ignore_server -> server-only
            ("server_backup_mod", None, true, &[]),
            // Has channels, none requiredOnClient -> server-only
            (
                "optional_net_mod",
                Some("2.0.0"),
                false,
                &[("optional:sync", "1", false), ("optional:ping", "1", false)],
            ),
            // Curated server-only mod even with a required channel
            ("spark", Some("1.10.53"), false, &[("spark:main", "1", true)]),
            // Required on client channel -> MUST be flagged missing if absent
            (
                "create",
                Some("0.5.1.f"),
                false,
                &[("create:net", "1", true)],
            ),
        ]);

        let status = json!({
            "forgeData": {
                "d": packed
            }
        });
        let parsed = extract_server_mods_from_status(&status);
        let (missing, mismatches, server_only, client_only) =
            diff_server_and_client_mods(&parsed, &HashMap::new(), &HashMap::new(), &HashSet::new());

        let missing_ids: Vec<&str> = missing.iter().map(|m| m.mod_id.as_str()).collect();
        let server_only_ids: Vec<&str> = server_only.iter().map(|m| m.mod_id.as_str()).collect();

        assert_eq!(missing_ids, vec!["create"]);
        assert!(mismatches.is_empty());
        assert_eq!(
            server_only_ids,
            vec!["optional_net_mod", "server_backup_mod", "spark"]
        );
        assert!(client_only.is_empty());
    }
}
