pub mod archive;
pub mod curseforge;
pub mod modrinth;
pub mod mods;
pub mod pack_updater;
pub mod server_check;
pub mod updates;

pub use archive::repair_instance_assets;
pub use modrinth::{ensure_custom_skin_loader_enabled, ensure_custom_skin_loader_installed};

use std::path::PathBuf;

use tauri::{AppHandle, State};

use crate::models::{
    InstalledMod, ModLoader, ModpackImportResult, ModrinthSearchResponse, ModrinthVersion,
};
use crate::AppState;

#[tauri::command]
pub async fn import_modpack_file(
    app: AppHandle,
    state: State<'_, AppState>,
    file_path: String,
    instance_name: Option<String>,
) -> Result<ModpackImportResult, String> {
    let path = PathBuf::from(&file_path);
    let progress = archive::ProgressReporter::new(Some(app));
    archive::import_modpack_archive(
        &state.storage,
        &state.http_client,
        &path,
        instance_name,
        progress,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn search_modrinth(
    state: State<'_, AppState>,
    query: String,
    project_type: Option<String>,
    mc_version: Option<String>,
    loader: Option<ModLoader>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<ModrinthSearchResponse, String> {
    modrinth::search_modrinth(
        &state.http_client,
        &query,
        project_type.as_deref(),
        mc_version.as_deref(),
        loader,
        limit,
        offset,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_modrinth_versions(
    state: State<'_, AppState>,
    project_id: String,
    mc_version: Option<String>,
    loader: Option<ModLoader>,
) -> Result<Vec<ModrinthVersion>, String> {
    modrinth::get_modrinth_versions(
        &state.http_client,
        &project_id,
        mc_version.as_deref(),
        loader,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_modrinth_modpack(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    version_id: Option<String>,
    instance_name: Option<String>,
) -> Result<ModpackImportResult, String> {
    let progress = archive::ProgressReporter::new(Some(app));
    modrinth::install_modrinth_modpack(
        &state.storage,
        &state.http_client,
        &project_id,
        version_id.as_deref(),
        instance_name,
        progress,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_modrinth_mod(
    state: State<'_, AppState>,
    instance_id: String,
    project_id: String,
    version_id: Option<String>,
) -> Result<InstalledMod, String> {
    modrinth::install_modrinth_mod(
        &state.storage,
        &state.http_client,
        &instance_id,
        &project_id,
        version_id.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn search_curseforge(
    state: State<'_, AppState>,
    query: String,
    project_type: Option<String>,
    mc_version: Option<String>,
    loader: Option<ModLoader>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<ModrinthSearchResponse, String> {
    curseforge::search_curseforge(
        &state.storage,
        &state.http_client,
        &query,
        project_type.as_deref(),
        mc_version.as_deref(),
        loader,
        limit,
        offset,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_curseforge_mod(
    state: State<'_, AppState>,
    instance_id: String,
    project_id: u64,
    file_id: Option<u64>,
) -> Result<InstalledMod, String> {
    curseforge::install_curseforge_mod(
        &state.storage,
        &state.http_client,
        &instance_id,
        project_id,
        file_id,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_curseforge_modpack(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: u64,
    file_id: Option<u64>,
    instance_name: Option<String>,
) -> Result<ModpackImportResult, String> {
    let progress = archive::ProgressReporter::new(Some(app));
    curseforge::install_curseforge_modpack(
        &state.storage,
        &state.http_client,
        project_id,
        file_id,
        instance_name,
        progress,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_fps_mod_pack(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<InstalledMod>, String> {
    modrinth::install_fps_mod_pack(&state.storage, &state.http_client, &instance_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_modrinth_asset(
    state: State<'_, AppState>,
    instance_id: String,
    project_id: String,
    version_id: Option<String>,
    asset_type: String,
    world: Option<String>,
) -> Result<InstalledMod, String> {
    modrinth::install_modrinth_asset(
        &state.storage,
        &state.http_client,
        &instance_id,
        &project_id,
        version_id.as_deref(),
        &asset_type,
        world.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_curseforge_asset(
    state: State<'_, AppState>,
    instance_id: String,
    project_id: u64,
    file_id: Option<u64>,
    asset_type: String,
    world: Option<String>,
) -> Result<InstalledMod, String> {
    curseforge::install_curseforge_asset(
        &state.storage,
        &state.http_client,
        &instance_id,
        project_id,
        file_id,
        &asset_type,
        world.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_instance_worlds(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<String>, String> {
    let instance = state
        .storage
        .get_instance(&instance_id)
        .ok_or_else(|| format!("Instance not found: {}", instance_id))?;
    let saves = PathBuf::from(&instance.game_dir).join("saves");
    let mut worlds: Vec<String> = std::fs::read_dir(&saves)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| {
                    let path = entry.path();
                    if !path.is_dir() || !path.join("level.dat").is_file() {
                        return None;
                    }
                    entry.file_name().to_str().map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    worlds.sort();
    Ok(worlds)
}

#[tauri::command]
pub async fn check_mod_updates(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<crate::models::ModUpdateCheckResult, String> {
    updates::check_mod_updates(&state.storage, &state.http_client, &instance_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_mod_update(
    state: State<'_, AppState>,
    instance_id: String,
    current_filename: String,
    new_filename: String,
    download_urls: Vec<String>,
    sha1: Option<String>,
) -> Result<InstalledMod, String> {
    updates::apply_mod_update(
        &state.storage,
        &state.http_client,
        &instance_id,
        &current_filename,
        &new_filename,
        download_urls,
        sha1,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn link_instance_modpack(
    state: State<'_, AppState>,
    instance_id: String,
    input: String,
) -> Result<crate::models::Instance, String> {
    pack_updater::link_instance_modpack(&state.storage, &state.http_client, &instance_id, &input)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn check_modpack_update(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<crate::models::ModpackUpdateCheckResult, String> {
    pack_updater::check_modpack_update(&state.storage, &state.http_client, &instance_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_instance_modpack_online(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    version_id: Option<String>,
) -> Result<crate::models::ModpackUpdateApplyResult, String> {
    if state.running_processes.lock().await.contains_key(&instance_id) {
        return Err("Instance đang chạy — hãy tắt Minecraft trước khi cập nhật Modpack.".to_string());
    }
    let progress = archive::ProgressReporter::new(Some(app));
    pack_updater::update_instance_modpack_online(
        &state.storage,
        &state.http_client,
        &instance_id,
        version_id,
        progress,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_instance_modpack_from_file(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    file_path: String,
) -> Result<crate::models::ModpackUpdateApplyResult, String> {
    if state.running_processes.lock().await.contains_key(&instance_id) {
        return Err("Instance đang chạy — hãy tắt Minecraft trước khi cập nhật Modpack.".to_string());
    }
    let progress = archive::ProgressReporter::new(Some(app));
    let path = PathBuf::from(&file_path);
    pack_updater::update_instance_modpack_from_file(
        &state.storage,
        &state.http_client,
        &instance_id,
        &path,
        progress,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn check_server_mods(
    state: State<'_, AppState>,
    instance_id: String,
    server_address: String,
) -> Result<crate::models::ServerModCheckResult, String> {
    server_check::check_server_mods(&state.storage, &instance_id, &server_address)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_instance_mods(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<InstalledMod>, String> {
    mods::list_instance_mods(&state.storage, &instance_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn toggle_instance_mod(
    state: State<'_, AppState>,
    instance_id: String,
    filename: String,
    enabled: bool,
) -> Result<InstalledMod, String> {
    mods::toggle_instance_mod(&state.storage, &instance_id, &filename, enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn remove_instance_mod(
    state: State<'_, AppState>,
    instance_id: String,
    filename: String,
) -> Result<(), String> {
    mods::remove_instance_mod(&state.storage, &instance_id, &filename).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::io::Write;
    use std::path::Path;

    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    use super::archive::*;
    use super::ensure_custom_skin_loader_installed;
    use super::mods::*;
    use crate::models::{ModLoader, ModpackFormat};

    #[test]
    fn test_detect_modpack_formats() {
        let (fmt, prefix) = detect_modpack_format(
            Path::new("fabulously-optimized.mrpack"),
            &[
                "modrinth.index.json".to_string(),
                "overrides/options.txt".to_string(),
            ],
        );
        assert_eq!(fmt, ModpackFormat::Modrinth);
        assert_eq!(prefix, "");

        let (fmt, prefix) = detect_modpack_format(
            Path::new("all-the-mods.zip"),
            &[
                "manifest.json".to_string(),
                "overrides/config/test.toml".to_string(),
            ],
        );
        assert_eq!(fmt, ModpackFormat::CurseForge);
        assert_eq!(prefix, "");

        // Wrapped inside a single top-level directory
        let (fmt, prefix) = detect_modpack_format(
            Path::new("wrapped-pack.zip"),
            &[
                "MyPack/manifest.json".to_string(),
                "MyPack/overrides/mods/foo.jar".to_string(),
            ],
        );
        assert_eq!(fmt, ModpackFormat::CurseForge);
        assert_eq!(prefix, "MyPack/");

        let (fmt, prefix) = detect_modpack_format(
            Path::new("prism-export.zip"),
            &[
                "mmc-pack.json".to_string(),
                "instance.cfg".to_string(),
                ".minecraft/mods/sodium.jar".to_string(),
            ],
        );
        assert_eq!(fmt, ModpackFormat::MultiMc);
        assert_eq!(prefix, "");

        let (fmt, prefix) = detect_modpack_format(
            Path::new("sk-pack.zip"),
            &[
                "sklauncher.json".to_string(),
                "mods/lithium.jar".to_string(),
            ],
        );
        assert_eq!(fmt, ModpackFormat::SkLauncher);
        assert_eq!(prefix, "");

        let (fmt, _) = detect_modpack_format(
            Path::new("direct-mods.zip"),
            &["mods/sodium.jar".to_string(), "config/sodium.json".to_string()],
        );
        assert_eq!(fmt, ModpackFormat::SkLauncher);

        let (fmt, _) = detect_modpack_format(
            Path::new("random.zip"),
            &["readme.txt".to_string(), "notes.md".to_string()],
        );
        assert_eq!(fmt, ModpackFormat::Unknown);
    }

    #[test]
    fn test_zip_slip_protection() {
        let base = Path::new("/tmp/hypercraft-instance");

        assert!(safe_join_relative(base, "mods/sodium.jar").is_ok());
        assert!(safe_join_relative(base, "config/nested/file.toml").is_ok());
        assert!(safe_join_relative(base, "./options.txt").is_ok());

        // Traversal attempts
        assert!(safe_join_relative(base, "../escape.jar").is_err());
        assert!(safe_join_relative(base, "mods/../../escape.jar").is_err());
        assert!(safe_join_relative(base, "..\\..\\windows\\evil.dll").is_err());
        assert!(safe_join_relative(base, "/etc/passwd").is_err());
        assert!(safe_join_relative(base, "\\Windows\\System32\\cmd.exe").is_err());
        assert!(safe_join_relative(base, "C:/Windows/evil.exe").is_err());
        assert!(safe_join_relative(base, "mods/bad\0name.jar").is_err());
        assert!(safe_join_relative(base, "").is_err());
    }

    #[test]
    fn test_parse_modrinth_index() {
        let json = r#"{
            "formatVersion": 1,
            "game": "minecraft",
            "versionId": "5.11.0",
            "name": "Fabulously Optimized",
            "dependencies": {
                "minecraft": "1.20.4",
                "fabric-loader": "0.15.11"
            },
            "files": [
                {
                    "path": "mods/sodium.jar",
                    "hashes": { "sha1": "abc123", "sha512": "def456" },
                    "env": { "client": "required", "server": "unsupported" },
                    "downloads": ["https://cdn.modrinth.com/data/AANobbMI/versions/1/sodium.jar"],
                    "fileSize": 123456
                },
                {
                    "path": "mods/server-only.jar",
                    "hashes": {},
                    "env": { "client": "unsupported", "server": "required" },
                    "downloads": ["https://example.com/server.jar"]
                }
            ]
        }"#;

        let idx = parse_modrinth_index(json).expect("valid modrinth index");
        assert_eq!(idx.name, "Fabulously Optimized");
        assert_eq!(idx.version_id.as_deref(), Some("5.11.0"));
        assert_eq!(idx.files.len(), 2);

        let (mc, loader, loader_ver) = extract_modrinth_loader(&idx.dependencies);
        assert_eq!(mc, "1.20.4");
        assert_eq!(loader, ModLoader::Fabric);
        assert_eq!(loader_ver.as_deref(), Some("0.15.11"));
    }

    #[test]
    fn test_parse_curseforge_manifest() {
        let json = r#"{
            "minecraft": {
                "version": "1.20.1",
                "modLoaders": [
                    { "id": "forge-47.2.20", "primary": true }
                ]
            },
            "manifestType": "minecraftModpack",
            "manifestVersion": 1,
            "name": "All the Mods 9",
            "version": "0.2.50",
            "author": "ATMTeam",
            "files": [
                { "projectID": 238222, "fileID": 4638263, "required": true }
            ],
            "overrides": "overrides"
        }"#;

        let manifest = parse_curseforge_manifest(json).expect("valid curseforge manifest");
        assert_eq!(manifest.name, "All the Mods 9");
        assert_eq!(manifest.minecraft.version, "1.20.1");
        assert_eq!(manifest.files.len(), 1);
        assert_eq!(manifest.files[0].project_id, 238222);
        assert_eq!(manifest.files[0].file_id, 4638263);

        let (loader, loader_ver) = extract_curseforge_loader(&manifest.minecraft.mod_loaders);
        assert_eq!(loader, ModLoader::Forge);
        assert_eq!(loader_ver.as_deref(), Some("47.2.20"));
    }

    #[test]
    fn test_parse_mmc_pack_and_instance_cfg() {
        let mmc_json = r#"{
            "formatVersion": 1,
            "components": [
                { "uid": "net.minecraft", "version": "1.21.1" },
                { "uid": "net.neoforged", "version": "21.1.42" }
            ]
        }"#;

        let pack = parse_mmc_pack(mmc_json).expect("valid mmc-pack.json");
        let (mc, loader, loader_ver) = extract_mmc_loader(&pack);
        assert_eq!(mc, "1.21.1");
        assert_eq!(loader, ModLoader::NeoForge);
        assert_eq!(loader_ver.as_deref(), Some("21.1.42"));

        let cfg_text = r#"
InstanceType=OneSix
name=Prism Ultra FPS
MinMemAlloc=2048
MaxMemAlloc=6144
JvmArgs=-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions
"#;
        let cfg = parse_instance_cfg(cfg_text);
        assert_eq!(cfg.name.as_deref(), Some("Prism Ultra FPS"));
        assert_eq!(cfg.min_memory_mb, Some(2048));
        assert_eq!(cfg.max_memory_mb, Some(6144));
        assert_eq!(cfg.jvm_args.len(), 2);
    }

    #[test]
    fn test_verify_hashes() {
        let data = b"hello hypercraft";
        // Known SHA-1 of "hello hypercraft"
        assert!(verify_hashes(data, None, None).is_ok());
        assert!(verify_hashes(data, Some("0000000000000000000000000000000000000000"), None).is_err());

        use sha1::{Digest, Sha1};
        let mut h = Sha1::new();
        h.update(data);
        let expected_sha1 = hex::encode(h.finalize());
        assert!(verify_hashes(data, Some(&expected_sha1), None).is_ok());
    }

    #[test]
    fn test_inspect_mod_jars_and_filename_validation() {
        assert!(validate_mod_filename("sodium-0.5.8.jar").is_ok());
        assert!(validate_mod_filename("sodium-0.5.8.jar.disabled").is_ok());
        assert!(validate_mod_filename("../evil.jar").is_err());
        assert!(validate_mod_filename("sub/mod.jar").is_err());
        assert!(validate_mod_filename("sub\\mod.jar").is_err());

        let temp_dir = std::env::temp_dir().join(format!(
            "hypercraft-mod-test-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&temp_dir).unwrap();

        // Create a mock Fabric JAR
        let fabric_jar = temp_dir.join("sodium-fabric.jar");
        {
            let file = File::create(&fabric_jar).unwrap();
            let mut zip = ZipWriter::new(file);
            zip.start_file("fabric.mod.json", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"{"id":"sodium","name":"Sodium","version":"0.5.11"}"#)
                .unwrap();
            zip.finish().unwrap();
        }

        let info = inspect_mod_file(&fabric_jar).unwrap();
        assert_eq!(info.name, "Sodium");
        assert_eq!(info.mod_id.as_deref(), Some("sodium"));
        assert_eq!(info.version.as_deref(), Some("0.5.11"));
        assert!(info.enabled);

        // Create a mock Forge/NeoForge JAR with ${file.jarVersion}
        let forge_jar = temp_dir.join("embeddium.jar.disabled");
        {
            let file = File::create(&forge_jar).unwrap();
            let mut zip = ZipWriter::new(file);
            zip.start_file("META-INF/mods.toml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"
modLoader="javafml"
[[mods]]
modId="embeddium"
version="${file.jarVersion}"
displayName="Embeddium"
"#,
            )
            .unwrap();
            zip.start_file("META-INF/MANIFEST.MF", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"Manifest-Version: 1.0\r\nImplementation-Version: 0.3.31\r\n")
                .unwrap();
            zip.finish().unwrap();
        }

        let info2 = inspect_mod_file(&forge_jar).unwrap();
        assert_eq!(info2.name, "Embeddium");
        assert_eq!(info2.mod_id.as_deref(), Some("embeddium"));
        assert_eq!(info2.version.as_deref(), Some("0.3.31"));
        assert!(!info2.enabled);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_import_progress_event_serialization_and_cache_helpers() {
        let evt = ImportProgressEvent {
            stage: "downloading".to_string(),
            current: 5,
            total: 40,
            message: "sodium.jar".to_string(),
            bytes_downloaded: 1_048_576,
        };
        let json = serde_json::to_value(&evt).unwrap();
        assert_eq!(json["stage"], "downloading");
        assert_eq!(json["current"], 5);
        assert_eq!(json["total"], 40);
        assert_eq!(json["message"], "sodium.jar");
        assert_eq!(json["bytesDownloaded"], 1_048_576);

        let temp_dir = std::env::temp_dir().join(format!(
            "hypercraft-cache-test-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&temp_dir).unwrap();
        let src = temp_dir.join("cached.bin");
        let dst = temp_dir.join("dest/linked.bin");
        fs::write(&src, b"hypercraft-cached-mod-bytes").unwrap();
        let sha1 = compute_file_sha1(&src).unwrap();
        assert_eq!(sha1.len(), 40);
        link_or_copy(&src, &dst).unwrap();
        assert_eq!(compute_file_sha1(&dst).unwrap(), sha1);
        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_curseforge_routing_and_zip_classification() {
        // 1. CurseForge Core API classId routing
        assert_eq!(curseforge_class_id_to_subdir(6), "mods");
        assert_eq!(curseforge_class_id_to_subdir(12), "resourcepacks");
        assert_eq!(curseforge_class_id_to_subdir(6552), "shaderpacks");
        assert_eq!(curseforge_class_id_to_subdir(6945), "datapacks");
        assert_eq!(curseforge_class_id_to_subdir(99999), "mods");

        // 2. CFWidget type & urls.curseforge routing
        let rp_json = serde_json::json!({
            "type": "Resource Packs",
            "urls": { "curseforge": "https://www.curseforge.com/minecraft/texture-packs/coffeegui" }
        });
        assert_eq!(cfwidget_meta_to_subdir(&rp_json), "resourcepacks");

        let shader_json = serde_json::json!({
            "type": "Shaders",
            "urls": { "curseforge": "https://www.curseforge.com/minecraft/shaders/complementary-reimagined" }
        });
        assert_eq!(cfwidget_meta_to_subdir(&shader_json), "shaderpacks");

        let url_only_rp = serde_json::json!({
            "type": "Customization",
            "urls": { "curseforge": "https://www.curseforge.com/minecraft/texture-packs/terraria-gui" }
        });
        assert_eq!(cfwidget_meta_to_subdir(&url_only_rp), "resourcepacks");

        let dp_json = serde_json::json!({
            "type": "Data Packs",
            "urls": { "curseforge": "https://www.curseforge.com/minecraft/data-packs/example" }
        });
        assert_eq!(cfwidget_meta_to_subdir(&dp_json), "datapacks");

        let mod_json = serde_json::json!({
            "type": "Mods",
            "urls": { "curseforge": "https://www.curseforge.com/minecraft/mc-mods/jei" }
        });
        assert_eq!(cfwidget_meta_to_subdir(&mod_json), "mods");

        // 3. ZIP content inspection fallback (including CoffeeGUI case with pack.mcmeta + assets/minecraft/shaders/)
        let temp_dir = std::env::temp_dir().join(format!(
            "hypercraft-classify-test-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&temp_dir).unwrap();

        let make_zip = |name: &str, entries: &[&str]| {
            let p = temp_dir.join(name);
            let file = File::create(&p).unwrap();
            let mut zip = ZipWriter::new(file);
            for e in entries {
                zip.start_file(*e, SimpleFileOptions::default()).unwrap();
                zip.write_all(b"test").unwrap();
            }
            zip.finish().unwrap();
            p
        };

        // CoffeeGUI: has pack.mcmeta + assets/ + assets/minecraft/shaders/*.fsh -> MUST be resourcepacks!
        let coffee_gui = make_zip(
            "CoffeeGUI_1.20.1.zip",
            &[
                "pack.mcmeta",
                "assets/minecraft/textures/gui/widgets.png",
                "assets/minecraft/shaders/core/rendertype_text.fsh",
            ],
        );
        assert_eq!(classify_zip_asset(&coffee_gui), Some("resourcepacks"));

        // Shaderpack: shaders/*.fsh, no pack.mcmeta -> shaderpacks
        let complementary = make_zip(
            "ComplementaryReimagined_r5.10.zip",
            &[
                "shaders/gbuffers_terrain.fsh",
                "shaders/gbuffers_terrain.vsh",
                "shaders/shaders.properties",
            ],
        );
        assert_eq!(classify_zip_asset(&complementary), Some("shaderpacks"));

        // Datapack: pack.mcmeta + data/ -> datapacks
        let datapack = make_zip(
            "custom_recipes.zip",
            &["pack.mcmeta", "data/myns/recipes/sword.json"],
        );
        assert_eq!(classify_zip_asset(&datapack), Some("datapacks"));

        // Real mod packaged as .zip: has META-INF/mods.toml + pack.mcmeta + assets/ -> None (stays in mods/)
        let real_mod = make_zip(
            "some_mod.zip",
            &[
                "META-INF/mods.toml",
                "pack.mcmeta",
                "assets/somemod/textures/item.png",
            ],
        );
        assert_eq!(classify_zip_asset(&real_mod), None);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_repair_instance_assets_and_restore_options_txt() {
        let game_dir = std::env::temp_dir().join(format!(
            "hypercraft-repair-test-{}",
            uuid::Uuid::new_v4()
        ));
        let mods_dir = game_dir.join("mods");
        let default_opts_dir = game_dir.join("config").join("defaultoptions");
        fs::create_dir_all(&mods_dir).unwrap();
        fs::create_dir_all(&default_opts_dir).unwrap();

        let make_zip = |dir: &Path, name: &str, entries: &[&str]| {
            let p = dir.join(name);
            let file = File::create(&p).unwrap();
            let mut zip = ZipWriter::new(file);
            for e in entries {
                zip.start_file(*e, SimpleFileOptions::default()).unwrap();
                zip.write_all(b"test").unwrap();
            }
            zip.finish().unwrap();
        };

        // Misplaced resource pack (CoffeeGUI with core shaders) + shader pack in mods/
        make_zip(
            &mods_dir,
            "CoffeeGUI.zip",
            &[
                "pack.mcmeta",
                "assets/minecraft/textures/gui/title.png",
                "assets/minecraft/shaders/core/gui.fsh",
            ],
        );
        make_zip(
            &mods_dir,
            "Complementary.zip",
            &["shaders/gbuffers_basic.fsh", "shaders/shaders.properties"],
        );
        // Real mod JAR in mods/ (must stay untouched)
        make_zip(&mods_dir, "jei.jar", &["META-INF/mods.toml"]);

        // Modpack's defaultoptions/options.txt enables CoffeeGUI.zip
        fs::write(
            default_opts_dir.join("options.txt"),
            "fov:70.0\nresourcePacks:[\"vanilla\",\"mod_resources\",\"file/CoffeeGUI.zip\"]\n",
        )
        .unwrap();

        // User's options.txt had CoffeeGUI.zip stripped on first launch, plus custom user settings
        fs::write(
            game_dir.join("options.txt"),
            "fov:90.0\nrenderDistance:12\nresourcePacks:[\"vanilla\",\"mod_resources\"]\n",
        )
        .unwrap();

        // Run repair_instance_assets
        let actions = repair_instance_assets(&game_dir).unwrap();
        assert_eq!(actions.len(), 3); // 2 moved packs + 1 options.txt restore

        assert!(!mods_dir.join("CoffeeGUI.zip").exists());
        assert!(!mods_dir.join("Complementary.zip").exists());
        assert!(mods_dir.join("jei.jar").exists());
        assert!(game_dir.join("resourcepacks").join("CoffeeGUI.zip").exists());
        assert!(game_dir.join("shaderpacks").join("Complementary.zip").exists());

        let updated_opts = fs::read_to_string(game_dir.join("options.txt")).unwrap();
        assert!(updated_opts.contains("fov:90.0"));
        assert!(updated_opts.contains("renderDistance:12"));
        assert!(updated_opts
            .contains("resourcePacks:[\"vanilla\",\"mod_resources\",\"file/CoffeeGUI.zip\"]"));

        // Second run must be idempotent (no further actions)
        let actions2 = repair_instance_assets(&game_dir).unwrap();
        assert!(actions2.is_empty());

        let _ = fs::remove_dir_all(&game_dir);
    }

    #[tokio::test]
    async fn test_ensure_custom_skin_loader_short_circuits() {
        let client = reqwest::Client::new();
        let temp_dir = std::env::temp_dir().join(format!(
            "ume-csl-test-{}",
            uuid::Uuid::new_v4()
        ));
        let mods_dir = temp_dir.join("mods");
        let cache_dir = temp_dir.join("cache");
        fs::create_dir_all(&mods_dir).unwrap();
        fs::create_dir_all(&cache_dir).unwrap();

        let res_vanilla = ensure_custom_skin_loader_installed(
            &client,
            &temp_dir,
            "1.20.1",
            ModLoader::Vanilla,
            &cache_dir,
        )
        .await
        .unwrap();
        assert_eq!(res_vanilla, None);

        let csl_jar = mods_dir.join("CustomSkinLoader_ForgeV2-14.28.jar");
        fs::write(&csl_jar, b"dummy").unwrap();
        let res_existing = ensure_custom_skin_loader_installed(
            &client,
            &temp_dir,
            "1.20.1",
            ModLoader::Forge,
            &cache_dir,
        )
        .await
        .unwrap();
        assert_eq!(res_existing, None);

        fs::remove_file(&csl_jar).unwrap();
        fs::write(
            mods_dir.join("customskinloader-fabric-14.28.jar.disabled"),
            b"dummy",
        )
        .unwrap();
        let res_disabled = ensure_custom_skin_loader_installed(
            &client,
            &temp_dir,
            "1.20.1",
            ModLoader::Fabric,
            &cache_dir,
        )
        .await
        .unwrap();
        assert_eq!(res_disabled, None);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_ensure_custom_skin_loader_reenables_disabled_jar() {
        use super::modrinth::ensure_custom_skin_loader_enabled;

        let temp_dir = std::env::temp_dir().join(format!(
            "ume-csl-enable-{}",
            uuid::Uuid::new_v4()
        ));
        let mods_dir = temp_dir.join("mods");
        fs::create_dir_all(&mods_dir).unwrap();

        let disabled = mods_dir.join("CustomSkinLoader_ForgeV2-14.28.jar.disabled");
        fs::write(&disabled, b"dummy").unwrap();

        // Unrelated disabled mods must be left alone
        let other = mods_dir.join("some-optimization-mod.jar.disabled");
        fs::write(&other, b"dummy").unwrap();

        let enabled = ensure_custom_skin_loader_enabled(&temp_dir);
        assert_eq!(
            enabled.as_deref(),
            Some("CustomSkinLoader_ForgeV2-14.28.jar")
        );
        assert!(!disabled.exists());
        assert!(mods_dir.join("CustomSkinLoader_ForgeV2-14.28.jar").is_file());
        assert!(other.exists());

        // Idempotent: nothing left to rename
        assert_eq!(ensure_custom_skin_loader_enabled(&temp_dir), None);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_csl_loader_filtering_and_universal_cleanup() {
        use super::modrinth::{cleanup_incompatible_csl_universal, filter_csl_versions_for_loader};
        use crate::models::{ModrinthFile, ModrinthVersion};

        let make_ver = |ver_num: &str, fname: &str| ModrinthVersion {
            id: ver_num.to_string(),
            project_id: "idMHQ4n2".to_string(),
            name: ver_num.to_string(),
            version_number: ver_num.to_string(),
            game_versions: vec!["1.20.1".to_string()],
            loaders: vec!["forge".to_string(), "fabric".to_string()],
            version_type: "release".to_string(),
            files: vec![ModrinthFile {
                url: format!("https://example.com/{}", fname),
                filename: fname.to_string(),
                primary: true,
                size: 100,
                sha1: None,
                sha512: None,
            }],
            date_published: "2026-01-01T00:00:00Z".to_string(),
        };

        let versions = vec![
            make_ver("15.1-Universal", "CustomSkinLoader_Universal-15.1.jar"),
            make_ver("14.28-ForgeV2", "CustomSkinLoader_ForgeV2-14.28.jar"),
            make_ver("14.28-Fabric", "CustomSkinLoader_Fabric-14.28.jar"),
        ];

        let forge_filtered = filter_csl_versions_for_loader(versions.clone(), ModLoader::Forge);
        assert_eq!(forge_filtered.len(), 1);
        assert_eq!(
            forge_filtered[0].files[0].filename,
            "CustomSkinLoader_ForgeV2-14.28.jar"
        );

        let fabric_filtered = filter_csl_versions_for_loader(versions, ModLoader::Fabric);
        assert_eq!(fabric_filtered.len(), 1);
        assert_eq!(
            fabric_filtered[0].files[0].filename,
            "CustomSkinLoader_Fabric-14.28.jar"
        );

        let temp_dir = std::env::temp_dir().join(format!(
            "ume-csl-cleanup-{}",
            uuid::Uuid::new_v4()
        ));
        let mods_dir = temp_dir.join("mods");
        let core_dir = temp_dir.join("CustomSkinLoader").join("Core");
        fs::create_dir_all(&mods_dir).unwrap();
        fs::create_dir_all(&core_dir).unwrap();
        let univ_jar = mods_dir.join("CustomSkinLoader_Universal-15.1.jar");
        fs::write(&univ_jar, b"bad").unwrap();

        assert!(cleanup_incompatible_csl_universal(&temp_dir, ModLoader::Forge));
        assert!(!univ_jar.exists());
        assert!(!core_dir.exists());

        let disabled_univ = mods_dir.join("CustomSkinLoader_Universal-15.1.jar.disabled");
        fs::write(&disabled_univ, b"disabled").unwrap();
        assert!(!cleanup_incompatible_csl_universal(&temp_dir, ModLoader::Forge));
        assert!(disabled_univ.exists());

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_fps_mod_pack_skips_existing_families_and_forks() {
        use super::modrinth::{collect_existing_mod_filenames, is_fps_mod_family_present};

        let temp_dir = std::env::temp_dir().join(format!(
            "ume-fps-dedup-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&temp_dir).unwrap();

        // Plant existing forks & duplicates (matching Linggango-style modpacks)
        fs::write(temp_dir.join("emberbium-0.3.31+mc1.20.1.jar"), b"x").unwrap();
        fs::write(temp_dir.join("Brute-Force-Culling-Revived-1.0.2.jar"), b"x").unwrap();
        fs::write(temp_dir.join("modernfix-forge-5.19.4+mc1.20.1.jar"), b"x").unwrap();
        // Disabled mod should NOT block installing ferrite-core
        fs::write(temp_dir.join("ferritecore-6.0.1.jar.disabled"), b"x").unwrap();

        let existing = collect_existing_mod_filenames(&temp_dir);
        assert!(is_fps_mod_family_present("sodium", &existing));
        assert!(is_fps_mod_family_present("embeddium", &existing));
        assert!(is_fps_mod_family_present("entityculling", &existing));
        assert!(is_fps_mod_family_present("modernfix", &existing));

        assert!(!is_fps_mod_family_present("ferrite-core", &existing));
        assert!(!is_fps_mod_family_present("lithium", &existing));
        assert!(!is_fps_mod_family_present("immediatelyfast", &existing));

        // Test remaining fork aliases
        let extra = vec![
            "ferritecore-6.0.1-forge.jar".to_string(),
            "radium-mc1.20.1-0.12.4.jar".to_string(),
            "immediatelyfast-forge-1.2.21.jar".to_string(),
            "rubidium-0.7.1.jar".to_string(),
        ];
        assert!(is_fps_mod_family_present("ferrite-core", &extra));
        assert!(is_fps_mod_family_present("lithium", &extra));
        assert!(is_fps_mod_family_present("immediatelyfast", &extra));
        assert!(is_fps_mod_family_present("embeddium", &extra));

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    #[ignore]
    async fn profile_real_modpack_imports() {
        use std::time::Instant;

        let client = reqwest::Client::builder()
            .user_agent("HyperCraftLauncher/0.1.0 (profiler)")
            .build()
            .unwrap();
        let storage = crate::storage::Storage::init().unwrap();

        // Clear mod cache so we measure true cold import first
        let mod_cache = storage.cache_dir().join("mods");
        let _ = fs::remove_dir_all(&mod_cache);

        // 1a. Modrinth COLD
        let t0 = Instant::now();
        let res = super::modrinth::install_modrinth_modpack(
            &storage,
            &client,
            "fabulously-optimized",
            None,
            Some("Bench-FO-Cold".to_string()),
            ProgressReporter::new(None),
        )
        .await;
        let mr_cold = t0.elapsed();
        match res {
            Ok(r) => {
                println!(
                    "[PROFILE AFTER] Modrinth COLD: total={:.2}s, mods={}, overrides={}, warnings={}",
                    mr_cold.as_secs_f64(),
                    r.mods_installed,
                    r.overrides_copied,
                    r.warnings.len()
                );
                let _ = storage.delete_instance(&r.instance.id);
            }
            Err(e) => println!("[PROFILE AFTER] Modrinth COLD error after {:.2}s: {}", mr_cold.as_secs_f64(), e),
        }

        // 1b. Modrinth WARM (cached)
        let t0w = Instant::now();
        let res_w = super::modrinth::install_modrinth_modpack(
            &storage,
            &client,
            "fabulously-optimized",
            None,
            Some("Bench-FO-Warm".to_string()),
            ProgressReporter::new(None),
        )
        .await;
        let mr_warm = t0w.elapsed();
        match res_w {
            Ok(r) => {
                println!(
                    "[PROFILE AFTER] Modrinth WARM (cached): total={:.2}s, mods={}, overrides={}, warnings={}",
                    mr_warm.as_secs_f64(),
                    r.mods_installed,
                    r.overrides_copied,
                    r.warnings.len()
                );
                let _ = storage.delete_instance(&r.instance.id);
            }
            Err(e) => println!("[PROFILE AFTER] Modrinth WARM error after {:.2}s: {}", mr_warm.as_secs_f64(), e),
        }

        // 2. CurseForge 10-mod pack
        let temp_zip = std::env::temp_dir().join(format!("bench-cf-{}.zip", uuid::Uuid::new_v4()));
        {
            let file = File::create(&temp_zip).unwrap();
            let mut zip = ZipWriter::new(file);
            zip.start_file("manifest.json", SimpleFileOptions::default()).unwrap();
            let manifest = r#"{
                "minecraft": { "version": "1.20.1", "modLoaders": [{ "id": "forge-47.2.20", "primary": true }] },
                "manifestType": "minecraftModpack",
                "manifestVersion": 1,
                "name": "Bench CurseForge Pack",
                "version": "1.0.0",
                "overrides": "overrides",
                "files": [
                    { "projectID": 238222, "fileID": 5101366, "required": true },
                    { "projectID": 306612, "fileID": 4638263, "required": true },
                    { "projectID": 429235, "fileID": 4810975, "required": true },
                    { "projectID": 448233, "fileID": 5060643, "required": true },
                    { "projectID": 790626, "fileID": 5279325, "required": true },
                    { "projectID": 908741, "fileID": 5681725, "required": true },
                    { "projectID": 245755, "fileID": 5328336, "required": true },
                    { "projectID": 324717, "fileID": 5027591, "required": true },
                    { "projectID": 231951, "fileID": 4712868, "required": true },
                    { "projectID": 394468, "fileID": 4912345, "required": true }
                ]
            }"#;
            zip.write_all(manifest.as_bytes()).unwrap();
            for i in 0..20 {
                zip.start_file(format!("overrides/config/cfg_{}.toml", i), SimpleFileOptions::default()).unwrap();
                zip.write_all(b"enabled = true\nvalue = 42\n").unwrap();
            }
            zip.finish().unwrap();
        }

        // 2a. CurseForge COLD
        let t1 = Instant::now();
        let cf_res = import_modpack_archive(
            &storage,
            &client,
            &temp_zip,
            Some("Bench-CF-Cold".to_string()),
            ProgressReporter::new(None),
        )
        .await;
        let cf_cold = t1.elapsed();
        match cf_res {
            Ok(r) => {
                println!(
                    "[PROFILE AFTER] CurseForge COLD: total={:.2}s, mods={}, overrides={}, warnings={}",
                    cf_cold.as_secs_f64(),
                    r.mods_installed,
                    r.overrides_copied,
                    r.warnings.len()
                );
                let _ = storage.delete_instance(&r.instance.id);
            }
            Err(e) => println!("[PROFILE AFTER] CurseForge COLD error after {:.2}s: {}", cf_cold.as_secs_f64(), e),
        }

        // 2b. CurseForge WARM (cached)
        let t1w = Instant::now();
        let cf_res_w = import_modpack_archive(
            &storage,
            &client,
            &temp_zip,
            Some("Bench-CF-Warm".to_string()),
            ProgressReporter::new(None),
        )
        .await;
        let cf_warm = t1w.elapsed();
        match cf_res_w {
            Ok(r) => {
                println!(
                    "[PROFILE AFTER] CurseForge WARM (cached): total={:.2}s, mods={}, overrides={}, warnings={}",
                    cf_warm.as_secs_f64(),
                    r.mods_installed,
                    r.overrides_copied,
                    r.warnings.len()
                );
                let _ = storage.delete_instance(&r.instance.id);
            }
            Err(e) => println!("[PROFILE AFTER] CurseForge WARM error after {:.2}s: {}", cf_warm.as_secs_f64(), e),
        }
        let _ = fs::remove_file(&temp_zip);
    }
}
