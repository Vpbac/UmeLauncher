use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::{Context, Result};
use chrono::Utc;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::minecraft::downloader::{
    download_files_parallel, extract_native_jars_cached, DownloadTask,
};
use crate::minecraft::forge::ensure_forge_or_neoforge_installed;
use crate::minecraft::manifest::{
    current_mojang_os, evaluate_rules, is_native_matching_host_arch, library_dedup_key,
    merge_loader_manifest, resolve_library_artifact, resolve_library_native, ArgumentItem,
    AssetIndexFile, Library, VersionManifest,
};
use crate::minecraft::versions::{fetch_piston_manifest, list_loader_versions_impl};
use crate::models::{
    Account, AccountType, Instance, JvmFlagsRequest, LaunchResult, LauncherSettings, LogEntry,
    ModLoader,
};
use crate::optimizer::{
    apply_smooth_game_runtime_tweaks, build_jvm_flags_for_java, detect_java_installations_sync,
    elevate_process_priority, install_adoptium_java_impl, optimize_system_prelaunch_sync,
    probe_java_binary, recommended_java_major_for_mc, register_windows_high_perf_gpu,
    top_memory_consumers_mb, MemoryBudget, TimerResolutionGuard,
};
use crate::{AppState, RunningProcess};

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const TELEMETRY_PREFIX: &str = "[HYPERCRAFT_TELEMETRY]";
const MAX_BUFFERED_LOGS: usize = 2000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GameLogEvent {
    instance_id: String,
    entry: LogEntry,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GameTelemetryEvent {
    instance_id: String,
    telemetry: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GameExitEvent {
    instance_id: String,
    exit_code: Option<i32>,
    success: bool,
    reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchWarningEvent {
    instance_id: String,
    message: String,
}

/// Full offline Minecraft launch pipeline (Vanilla, Fabric, Quilt, Forge, NeoForge).
pub async fn launch_instance_impl(
    app: Option<AppHandle>,
    state: &AppState,
    instance_id: &str,
    account_id: Option<String>,
) -> Result<LaunchResult> {
    let instance = state
        .storage
        .get_instance(instance_id)
        .with_context(|| format!("Instance not found: {}", instance_id))?;

    // Guard against duplicate launches while already preparing/downloading or running
    {
        let running = state.running_processes.lock().await;
        if let Some(proc_info) = running.get(instance_id) {
            anyhow::bail!(
                "Instance '{}' is already running (PID {})",
                instance.name,
                proc_info.pid
            );
        }
    }
    {
        let mut launching = state.launching_instances.lock().await;
        if !launching.insert(instance_id.to_string()) {
            anyhow::bail!(
                "Instance '{}' is already preparing to launch — please wait.",
                instance.name
            );
        }
    }

    let result = launch_instance_inner(app, state, instance_id, account_id, instance).await;

    {
        let mut launching = state.launching_instances.lock().await;
        launching.remove(instance_id);
    }

    result
}

async fn launch_instance_inner(
    app: Option<AppHandle>,
    state: &AppState,
    instance_id: &str,
    account_id: Option<String>,
    instance: Instance,
) -> Result<LaunchResult> {

    let settings = state.storage.get_settings();
    let mut account = resolve_offline_account(state, account_id, &settings)?;
    if account.account_type == AccountType::Microsoft {
        account = crate::auth::ensure_fresh_account(&state.storage, &state.http_client, &account)
            .await
            .context("Không làm mới được phiên đăng nhập Microsoft")?;
    } else if account.account_type == AccountType::Custom {
        account = crate::auth::ensure_fresh_yggdrasil_account(
            &state.storage,
            &state.http_client,
            &account,
        )
        .await
        .context("Không xác thực được phiên đăng nhập Server riêng")?;
    }

    // Reset log buffer for fresh launch
    {
        let mut logs = state.instance_logs.lock().await;
        logs.insert(instance_id.to_string(), Vec::new());
    }

    append_and_emit_log(
        &app,
        &state.instance_logs,
        instance_id,
        "INFO",
        format!(
            "Preparing launch for '{}' (MC {} / {:?} {:?}) as offline player '{}' ({})",
            instance.name,
            instance.mc_version,
            instance.loader,
            instance.loader_version.as_deref().unwrap_or("default"),
            account.username,
            account.uuid
        ),
    )
    .await;

    let game_dir = PathBuf::from(&instance.game_dir);
    fs::create_dir_all(&game_dir)
        .with_context(|| format!("Failed to create game dir: {}", game_dir.display()))?;

    let versions_dir = state.storage.versions_dir();
    let libraries_dir = state.storage.libraries_dir();
    let assets_dir = state.storage.assets_dir();
    let cache_dir = state.storage.cache_dir();
    // Per-version natives dir (stamp-cached across launches so unchanged DLLs skip re-extraction)
    let natives_dir = game_dir.join("natives").join(&instance.mc_version);
    let required_java = recommended_java_major_for_mc(&instance.mc_version);
    let need_csl = settings.enable_multi_platform_skins && instance.loader != ModLoader::Vanilla;

    // Run independent pre-launch setup steps concurrently to minimize launch latency:
    // system pre-launch check, instance asset auto-repair, CustomSkinLoader config write,
    // Vanilla manifest loading, and Java runtime resolution.
    let prelaunch_fut = async {
        if settings.enable_gamemode_tweaks {
            let cache_for_opt = cache_dir.clone();
            tokio::task::spawn_blocking(move || {
                optimize_system_prelaunch_sync(&cache_for_opt, None)
            })
            .await
            .ok()
        } else {
            None
        }
    };

    let repair_dir = game_dir.clone();
    let repair_fut = tokio::task::spawn_blocking(move || {
        crate::modpack::repair_instance_assets(&repair_dir)
    });

    let csl_config_fut = async {
        if need_csl {
            let csl_dir = game_dir.clone();
            let acc_user = account.username.clone();
            let acc_skin = account.skin_path.clone();
            let acc_model = account.skin_model.clone();
            let acc_cape = account.cape_path.clone();
            let providers = settings.skin_providers.clone();
            Some(
                tokio::task::spawn_blocking(move || {
                    crate::skins::write_custom_skin_loader_local_config(
                        &csl_dir,
                        &acc_user,
                        acc_skin.as_deref(),
                        acc_model.as_deref(),
                        acc_cape.as_deref(),
                        &providers,
                    )
                })
                .await,
            )
        } else {
            None
        }
    };

    let manifest_fut = load_vanilla_manifest(state, &instance.mc_version);
    let java_fut = resolve_java_path(
        app.as_ref(),
        state,
        &instance,
        &settings,
        required_java,
        instance_id,
    );

    let (prelaunch_res, repair_res, csl_config_res, manifest_res, java_res) =
        tokio::join!(prelaunch_fut, repair_fut, csl_config_fut, manifest_fut, java_fut);

    if let Some(res) = prelaunch_res {
        for w in res.warnings {
            append_and_emit_log(&app, &state.instance_logs, instance_id, "WARN", w).await;
        }
    }

    if let Ok(Ok(repairs)) = repair_res {
        if !repairs.is_empty() {
            for action in &repairs {
                append_and_emit_log(
                    &app,
                    &state.instance_logs,
                    instance_id,
                    "INFO",
                    format!("[Auto-Repair] {}", action),
                )
                .await;
            }
            let summary = format!(
                "Đã tự động sửa {} gói tài nguyên/shader đặt nhầm trong mods/ và khôi phục UI gốc của modpack.",
                repairs.len()
            );
            if let Some(ref app) = app {
                let _ = app.emit(
                    "launch-warning",
                    LaunchWarningEvent {
                        instance_id: instance_id.to_string(),
                        message: summary,
                    },
                );
            }
        }
    }

    // In-Game Skin Sync via CustomSkinLoader LocalSkin + direct online fallbacks (no localhost server!)
    if need_csl {
        // A previous launch may have left CustomSkinLoader disabled (or the user toggled
        // the mod off). Skin sync cannot work without the mod, so re-enable it first.
        if let Some(enabled) = crate::modpack::ensure_custom_skin_loader_enabled(&game_dir) {
            append_and_emit_log(
                &app,
                &state.instance_logs,
                instance_id,
                "INFO",
                format!("[Skins] Re-enabled CustomSkinLoader ({})", enabled),
            )
            .await;
        }

        match crate::modpack::ensure_custom_skin_loader_installed(
            &state.http_client,
            &game_dir,
            &instance.mc_version,
            instance.loader,
            &cache_dir,
        )
        .await
        {
            Ok(Some(filename)) => {
                append_and_emit_log(
                    &app,
                    &state.instance_logs,
                    instance_id,
                    "INFO",
                    format!("[Skins] Auto-installed CustomSkinLoader ({})", filename),
                )
                .await;
            }
            Ok(None) => {}
            Err(err) => {
                append_and_emit_log(
                    &app,
                    &state.instance_logs,
                    instance_id,
                    "WARN",
                    format!(
                        "[Skins] Could not auto-install CustomSkinLoader (continuing launch): {}",
                        err
                    ),
                )
                .await;
            }
        }

        if let Some(csl_res) = csl_config_res {
            match csl_res {
                Ok(Ok(_)) => {
                    append_and_emit_log(
                        &app,
                        &state.instance_logs,
                        instance_id,
                        "INFO",
                        "[Skins] Synced CustomSkinLoader LocalSkin + online platform fallbacks"
                            .to_string(),
                    )
                    .await;
                }
                Ok(Err(err)) => {
                    append_and_emit_log(
                        &app,
                        &state.instance_logs,
                        instance_id,
                        "WARN",
                        format!("[Skins] Failed to write CustomSkinLoader.json: {}", err),
                    )
                    .await;
                }
                Err(_) => {}
            }
        }
    } else if instance.loader == ModLoader::Vanilla
        && account
            .skin_path
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    {
        let msg = "Vanilla không hỗ trợ CustomSkinLoader — skin cục bộ chỉ áp dụng trong game với Fabric, Forge, NeoForge hoặc Quilt.".to_string();
        append_and_emit_log(&app, &state.instance_logs, instance_id, "WARN", format!("[Skins] {}", msg)).await;
        if let Some(ref app) = app {
            let _ = app.emit(
                "launch-warning",
                LaunchWarningEvent {
                    instance_id: instance_id.to_string(),
                    message: msg,
                },
            );
        }
    }

    let mut manifest = manifest_res?;
    let (java_path, actual_java_major) = java_res?;
    append_and_emit_log(
        &app,
        &state.instance_logs,
        instance_id,
        "INFO",
        format!(
            "Using Java {} runtime: {} (required for MC {}: Java {})",
            actual_java_major, java_path, instance.mc_version, required_java
        ),
    )
    .await;

    // Register resolved Java runtime for Windows High-Performance GPU (dGPU)
    #[cfg(target_os = "windows")]
    if settings.enable_gamemode_tweaks {
        let jp_gpu = java_path.clone();
        if let Ok(Ok(gpu_msg)) =
            tokio::task::spawn_blocking(move || register_windows_high_perf_gpu(&jp_gpu)).await
        {
            append_and_emit_log(&app, &state.instance_logs, instance_id, "INFO", gpu_msg).await;
        }
    }

    // 3. Ensure Vanilla client JAR is downloaded first (Forge/NeoForge processors patch it!)
    let client_jar_path = versions_dir
        .join(&instance.mc_version)
        .join(format!("{}.jar", instance.mc_version));

    if let Some(client_dl) = manifest.downloads.as_ref().and_then(|d| d.client.as_ref()) {
        download_files_parallel(
            app.as_ref(),
            &state.http_client,
            vec![DownloadTask {
                url: client_dl.url.clone(),
                dest_path: client_jar_path.clone(),
                expected_sha1: client_dl.sha1.clone(),
                expected_size: client_dl.size,
                label: format!("client-{}.jar", instance.mc_version),
            }],
            1,
            instance_id,
            "client",
        )
        .await?;
    }

    // 4. Install & merge mod loader manifest (Fabric / Quilt / Forge / NeoForge)
    match instance.loader {
        ModLoader::Fabric | ModLoader::Quilt => {
            let loader_manifest =
                load_fabric_or_quilt_manifest(state, &instance).await?;
            merge_loader_manifest(&mut manifest, loader_manifest);
        }
        ModLoader::Forge | ModLoader::NeoForge => {
            let loader_ver = resolve_loader_version(state, &instance).await?;
            append_and_emit_log(
                &app,
                &state.instance_logs,
                instance_id,
                "INFO",
                format!(
                    "Preparing {:?} {} for Minecraft {} (cached after first install)...",
                    instance.loader, loader_ver, instance.mc_version
                ),
            )
            .await;

            let loader_manifest = ensure_forge_or_neoforge_installed(
                app.as_ref(),
                &state.http_client,
                instance.loader,
                &instance.mc_version,
                &loader_ver,
                &java_path,
                &client_jar_path,
                &versions_dir,
                &libraries_dir,
                &cache_dir,
                settings.concurrent_downloads,
                instance_id,
            )
            .await?;
            merge_loader_manifest(&mut manifest, loader_manifest);
        }
        ModLoader::Vanilla => {}
    }

    // 5. Collect & download libraries and host-arch natives
    let mut core_tasks: Vec<DownloadTask> = Vec::new();
    let mut classpath_entries: Vec<PathBuf> = Vec::new();
    let mut native_jar_paths: Vec<PathBuf> = Vec::new();
    let mut seen_lib_keys: HashSet<String> = HashSet::new();

    for lib in &manifest.libraries {
        if !evaluate_rules(&lib.rules) {
            continue;
        }

        let key = library_dedup_key(&lib.name);
        if !seen_lib_keys.insert(key) {
            // Loader library already took precedence over older Vanilla version
            continue;
        }

        if let Some((rel_path, url, sha1)) = resolve_library_artifact(lib) {
            // CRITICAL: For 1.19+ LWJGL natives (`natives-windows`, `natives-windows-x86`, `natives-windows-arm64`),
            // Mojang gives all of them `os.name == "windows"` without `os.arch`. Filter strictly to host arch!
            if !is_native_matching_host_arch(&rel_path) {
                continue;
            }

            let dest = libraries_dir.join(&rel_path);
            let is_native_artifact = rel_path.to_lowercase().contains("natives-");
            if is_native_artifact {
                native_jar_paths.push(dest.clone());
            }
            // Include both regular jars AND host-arch native jars on classpath (LWJGL 3.3+ supports both)
            classpath_entries.push(dest.clone());

            if !url.is_empty() {
                let expected_size = lib
                    .downloads
                    .as_ref()
                    .and_then(|d| d.artifact.as_ref())
                    .and_then(|a| a.size);
                core_tasks.push(DownloadTask {
                    url,
                    dest_path: dest,
                    expected_sha1: sha1,
                    expected_size,
                    label: lib.name.clone(),
                });
            }
        }

        if let Some((rel_path, url, sha1)) = resolve_library_native(lib) {
            if !is_native_matching_host_arch(&rel_path) {
                continue;
            }
            let dest = libraries_dir.join(&rel_path);
            native_jar_paths.push(dest.clone());
            if !url.is_empty() {
                core_tasks.push(DownloadTask {
                    url,
                    dest_path: dest,
                    expected_sha1: sha1,
                    expected_size: resolve_library_native_size(lib),
                    label: format!("{} (natives)", lib.name),
                });
            }
        }
    }

    // Modern Forge/NeoForge (BootstrapLauncher / FML) loads the patched SRG client via libraryDirectory;
    // Vanilla / Fabric / Quilt load the vanilla client JAR directly from -cp.
    let uses_bootstrap_launcher = manifest.main_class.contains("BootstrapLauncher")
        || manifest.main_class.contains("neoforged.fml.startup");
    if !uses_bootstrap_launcher {
        classpath_entries.push(client_jar_path.clone());
    }

    append_and_emit_log(
        &app,
        &state.instance_logs,
        instance_id,
        "INFO",
        format!(
            "Verifying and downloading {} libraries ({} host-arch native jars)...",
            core_tasks.len(),
            native_jar_paths.len()
        ),
    )
    .await;

    download_files_parallel(
        app.as_ref(),
        &state.http_client,
        core_tasks,
        settings.concurrent_downloads,
        instance_id,
        "libraries",
    )
    .await?;

    // 6. Download asset index & asset objects
    let asset_index_id = manifest
        .asset_index
        .as_ref()
        .map(|a| a.id.clone())
        .or_else(|| manifest.assets.clone())
        .unwrap_or_else(|| "legacy".to_string());

    if let Some(ref asset_info) = manifest.asset_index {
        let index_path = assets_dir
            .join("indexes")
            .join(format!("{}.json", asset_info.id));

        download_files_parallel(
            app.as_ref(),
            &state.http_client,
            vec![DownloadTask {
                url: asset_info.url.clone(),
                dest_path: index_path.clone(),
                expected_sha1: asset_info.sha1.clone(),
                expected_size: asset_info.size,
                label: format!("asset-index-{}.json", asset_info.id),
            }],
            1,
            instance_id,
            "assets-index",
        )
        .await?;

        let index_json = fs::read_to_string(&index_path)
            .with_context(|| format!("Failed to read asset index: {}", index_path.display()))?;
        let asset_index: AssetIndexFile =
            serde_json::from_str(&index_json).context("Failed to parse asset index JSON")?;

        let mut seen_hashes: HashSet<String> = HashSet::new();
        let mut asset_tasks: Vec<DownloadTask> = Vec::new();
        let mut fast_verified_assets = 0usize;
        for (_name, obj) in asset_index.objects {
            if obj.hash.len() < 2 || !seen_hashes.insert(obj.hash.clone()) {
                continue;
            }
            let prefix = &obj.hash[..2];
            let dest = assets_dir.join("objects").join(prefix).join(&obj.hash);
            // PrismLauncher/Theseus fast-path: content-addressed asset objects whose on-disk
            // byte size already matches the Mojang index skip expensive full SHA-1 re-hashing.
            if obj.size > 0
                && fs::metadata(&dest)
                    .map(|m| m.is_file() && m.len() == obj.size)
                    .unwrap_or(false)
            {
                fast_verified_assets += 1;
                continue;
            }
            let url = format!(
                "https://resources.download.minecraft.net/{}/{}",
                prefix, obj.hash
            );
            asset_tasks.push(DownloadTask {
                url,
                dest_path: dest,
                expected_sha1: Some(obj.hash.clone()),
                expected_size: Some(obj.size),
                label: obj.hash,
            });
        }

        if asset_tasks.is_empty() {
            append_and_emit_log(
                &app,
                &state.instance_logs,
                instance_id,
                "INFO",
                format!(
                    "All {} Minecraft asset objects already cached (instant size check).",
                    fast_verified_assets
                ),
            )
            .await;
        } else {
            append_and_emit_log(
                &app,
                &state.instance_logs,
                instance_id,
                "INFO",
                format!(
                    "Downloading {} missing/updated Minecraft assets ({} already cached)...",
                    asset_tasks.len(),
                    fast_verified_assets
                ),
            )
            .await;

            download_files_parallel(
                app.as_ref(),
                &state.http_client,
                asset_tasks,
                settings.concurrent_downloads,
                instance_id,
                "assets",
            )
            .await?;
        }
    }

    // 7. Stamp-cached native DLL extraction (skips re-extraction when native jars are unchanged)
    let natives_dir_clone = natives_dir.clone();
    let native_jars_clone = native_jar_paths.clone();
    let extracted = tokio::task::spawn_blocking(move || {
        extract_native_jars_cached(&native_jars_clone, &natives_dir_clone)
    })
    .await
    .context("Native extraction task panicked")??;

    append_and_emit_log(
        &app,
        &state.instance_logs,
        instance_id,
        "INFO",
        format!(
            "Extracted {} host-arch native libraries into {}",
            extracted,
            natives_dir.display()
        ),
    )
    .await;

    // 8. Build JVM + Minecraft arguments with live available-RAM safety checks
    let (min_mem, max_mem, ram_warning) =
        resolve_launch_memory_mb(&instance, &settings, &game_dir);
    if let Some(warn_msg) = ram_warning {
        append_and_emit_log(
            &app,
            &state.instance_logs,
            instance_id,
            "WARN",
            warn_msg.clone(),
        )
        .await;
        if let Some(ref app) = app {
            let _ = app.emit(
                "launch-warning",
                LaunchWarningEvent {
                    instance_id: instance_id.to_string(),
                    message: warn_msg,
                },
            );
        }
    }

    let use_agent = instance.use_hypercraft_agent && settings.enable_hypercraft_agent;

    let jvm_flags_resp = build_jvm_flags_for_java(
        &JvmFlagsRequest {
            min_memory_mb: min_mem,
            max_memory_mb: max_mem,
            gc_profile: instance.gc_profile,
            cpu_threads: None,
            use_hypercraft_agent: use_agent,
            agent_jar_path: None,
            extra_args: instance.jvm_args.clone(),
        },
        Some(actual_java_major),
    );

    let cp_sep = if cfg!(target_os = "windows") { ";" } else { ":" };
    let classpath = classpath_entries
        .iter()
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(cp_sep);

    let natives_abs = fs::canonicalize(&natives_dir)
        .unwrap_or_else(|_| natives_dir.clone());
    let natives_str = strip_windows_verbatim(&natives_abs);
    let libraries_abs = fs::canonicalize(&libraries_dir)
        .unwrap_or_else(|_| libraries_dir.clone());
    let libraries_str = strip_windows_verbatim(&libraries_abs);

    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("auth_player_name", account.username.clone());
    vars.insert("version_name", manifest.id.clone());
    vars.insert("game_directory", game_dir.to_string_lossy().to_string());
    vars.insert("assets_root", assets_dir.to_string_lossy().to_string());
    vars.insert("game_assets", assets_dir.to_string_lossy().to_string());
    vars.insert("assets_index_name", asset_index_id.clone());
    vars.insert("auth_uuid", account.uuid.replace('-', ""));
    if account.account_type == AccountType::Microsoft {
        vars.insert(
            "auth_access_token",
            account.access_token.clone().unwrap_or_default(),
        );
        vars.insert("clientid", "0".to_string());
        vars.insert(
            "auth_xuid",
            account.xuid.clone().unwrap_or_else(|| "0".to_string()),
        );
        vars.insert("user_type", "msa".to_string());
    } else if account.account_type == AccountType::Custom {
        vars.insert(
            "auth_access_token",
            account.access_token.clone().unwrap_or_default(),
        );
        vars.insert("clientid", "0".to_string());
        vars.insert("auth_xuid", "0".to_string());
        vars.insert("user_type", "mojang".to_string());
    } else {
        vars.insert("auth_access_token", "0".to_string());
        vars.insert("clientid", "0".to_string());
        vars.insert("auth_xuid", "0".to_string());
        vars.insert("user_type", "legacy".to_string());
    }
    vars.insert("version_type", "UmeLauncher".to_string());
    vars.insert("user_properties", "{}".to_string());
    vars.insert("natives_directory", natives_str.clone());
    vars.insert("library_directory", libraries_str.clone());
    vars.insert("classpath_separator", cp_sep.to_string());
    vars.insert("launcher_name", "UmeLauncher".to_string());
    vars.insert("launcher_version", env!("CARGO_PKG_VERSION").to_string());
    vars.insert("classpath", classpath.clone());

    let mut full_args: Vec<String> = Vec::new();
    // Attach authlib-injector automatically for custom Yggdrasil server accounts
    if account.account_type == AccountType::Custom {
        if let Some(ref auth_url) = account.auth_server_url {
            match crate::auth::ensure_authlib_injector_jar(&state.http_client, &cache_dir).await {
                Ok(jar_path) => {
                    let jar_str = strip_windows_verbatim(
                        &fs::canonicalize(&jar_path).unwrap_or(jar_path),
                    );
                    full_args.push(format!("-javaagent:{}={}", jar_str, auth_url));
                    append_and_emit_log(
                        &app,
                        &state.instance_logs,
                        instance_id,
                        "INFO",
                        format!("[UmeAuth] Attached authlib-injector -> {}", auth_url),
                    )
                    .await;
                }
                Err(e) => {
                    anyhow::bail!(
                        "Không tải được authlib-injector.jar cho tài khoản Server riêng: {}",
                        e
                    );
                }
            }
        }
    }
    full_args.extend(jvm_flags_resp.flags);
    full_args.push(format!("-Djava.library.path={}", natives_str));
    full_args.push(format!("-Dorg.lwjgl.librarypath={}", natives_str));
    full_args.push(format!("-Djna.tmpdir={}", natives_str));
    full_args.push("-Dminecraft.launcher.brand=UmeLauncher".to_string());
    full_args.push(format!(
        "-Dminecraft.launcher.version={}",
        env!("CARGO_PKG_VERSION")
    ));

    // Include manifest JVM args (Forge/NeoForge module-path `-p`, `--add-modules`, `--add-opens`,
    // `-DlibraryDirectory`, `-DignoreList`, Fabric `-DFabricMcEmu`, etc.)
    if let Some(ref args_section) = manifest.arguments {
        let mut skip_next = false;
        for item in &args_section.jvm {
            let expanded = expand_argument_item(item, &vars);
            for arg in expanded {
                if skip_next {
                    skip_next = false;
                    continue;
                }
                if arg == "-cp" {
                    skip_next = true;
                    continue;
                }
                if arg == classpath
                    || arg.starts_with("-Djava.library.path=")
                    || arg.starts_with("-Djna.tmpdir=")
                    || arg.starts_with("-Dorg.lwjgl.librarypath=")
                    || arg.starts_with("-Dminecraft.launcher.")
                {
                    continue;
                }
                full_args.push(arg);
            }
        }
    }

    full_args.push("-cp".to_string());
    full_args.push(classpath);
    full_args.push(manifest.main_class.clone());

    // Game arguments
    let game_args = build_game_arguments(&manifest, &vars, &instance);
    full_args.extend(game_args);

    let command_preview = format!(
        "\"{}\" {}",
        java_path,
        full_args
            .iter()
            .take(22)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    );

    append_and_emit_log(
        &app,
        &state.instance_logs,
        instance_id,
        "INFO",
        format!(
            "Spawning {} (mainClass: {}): {} ...",
            instance.name, manifest.main_class, command_preview
        ),
    )
    .await;

    // 9. Spawn Minecraft process
    let launch_time = SystemTime::now();
    let mut cmd = Command::new(&java_path);
    cmd.args(&full_args)
        .current_dir(&game_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .with_context(|| format!("Failed to spawn Minecraft with Java at {}", java_path))?;

    let pid = child
        .id()
        .context("Spawned Minecraft process exited immediately without PID")?;
    let started_at = Utc::now().to_rfc3339();

    // 10. Elevate process priority on Windows to ABOVE_NORMAL_PRIORITY_CLASS if enabled
    // (boosts game frame pacing without starving Windows DWM / audio threads)
    if settings.enable_high_priority {
        match elevate_process_priority(pid, false) {
            Ok(label) => {
                append_and_emit_log(
                    &app,
                    &state.instance_logs,
                    instance_id,
                    "INFO",
                    format!("Elevated Minecraft PID {} to {}", pid, label),
                )
                .await;
            }
            Err(err) => {
                append_and_emit_log(
                    &app,
                    &state.instance_logs,
                    instance_id,
                    "WARN",
                    format!("Could not elevate priority: {}", err),
                )
                .await;
            }
        }
    }

    // 10b. Apply smooth gameplay runtime tweaks (disable Windows 11 EcoQoS + dGPU hint)
    // and hold 1ms timer resolution guard while Minecraft is running.
    let timer_guard = if settings.enable_gamemode_tweaks {
        let jp_smooth = PathBuf::from(&java_path);
        if let Ok(notes) = tokio::task::spawn_blocking(move || {
            apply_smooth_game_runtime_tweaks(pid, &jp_smooth)
        })
        .await
        {
            for note in notes {
                append_and_emit_log(&app, &state.instance_logs, instance_id, "INFO", note).await;
            }
        }
        Some(TimerResolutionGuard::acquire_1ms())
    } else {
        None
    };

    // 11. Register running process
    {
        let mut running = state.running_processes.lock().await;
        running.insert(
            instance_id.to_string(),
            RunningProcess {
                pid,
                instance_id: instance_id.to_string(),
                started_at: started_at.clone(),
            },
        );
    }

    // 11b. Update Discord Rich Presence to Playing
    {
        let rpc_play = Arc::clone(&state.discord_rpc);
        let inst_name_rpc = instance.name.clone();
        let mc_ver_rpc = instance.mc_version.clone();
        let loader_rpc = format!("{:?}", instance.loader);
        std::thread::spawn(move || {
            rpc_play.set_playing(inst_name_rpc, mc_ver_rpc, loader_rpc);
        });
    }

    // 11c. Optionally minimize the launcher while playing. This gives the game the WebView's
    // CPU/GPU time and lets Windows trim the launcher's working set.
    if settings.close_launcher_on_launch {
        if let Some(window) = app.as_ref().and_then(|a| a.get_webview_window("main")) {
            if let Err(err) = window.minimize() {
                append_and_emit_log(
                    &app,
                    &state.instance_logs,
                    instance_id,
                    "WARN",
                    format!("Could not minimize launcher while playing: {}", err),
                )
                .await;
            }
        }
    }

    // 12. Spawn stdout/stderr log + telemetry readers & exit watcher
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let logs_arc = Arc::clone(&state.instance_logs);
    let procs_arc = Arc::clone(&state.running_processes);
    let inst_id_owned = instance_id.to_string();

    if let Some(out) = stdout {
        let app_out = app.clone();
        let logs_out = Arc::clone(&logs_arc);
        let id_out = inst_id_owned.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(out).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if let Some(idx) = line.find(TELEMETRY_PREFIX) {
                    let json_str = &line[idx + TELEMETRY_PREFIX.len()..];
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str.trim()) {
                        if let Some(ref a) = app_out {
                            let _ = a.emit(
                                "game-telemetry",
                                GameTelemetryEvent {
                                    instance_id: id_out.clone(),
                                    telemetry: val,
                                },
                            );
                        }
                    }
                    continue;
                }
                let level = infer_log_level(&line);
                append_and_emit_log(&app_out, &logs_out, &id_out, level, line).await;
            }
        });
    }

    if let Some(err) = stderr {
        let app_err = app.clone();
        let logs_err = Arc::clone(&logs_arc);
        let id_err = inst_id_owned.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(err).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let level = if line.contains("WARN") { "WARN" } else { "ERROR" };
                append_and_emit_log(&app_err, &logs_err, &id_err, level, line).await;
            }
        });
    }

    {
        let app_wait = app.clone();
        let logs_wait = Arc::clone(&logs_arc);
        let id_wait = inst_id_owned.clone();
        let game_dir_wait = game_dir.clone();
        let restore_window = settings.close_launcher_on_launch;
        let rpc_exit = Arc::clone(&state.discord_rpc);
        tokio::spawn(async move {
            let _timer_guard = timer_guard;
            let status = child.wait().await;
            drop(_timer_guard);
            let (exit_code, success) = match status {
                Ok(s) => (s.code(), s.success()),
                Err(_) => (None, false),
            };

            let other_instance_running = {
                let mut running = procs_arc.lock().await;
                running.remove(&id_wait);
                !running.is_empty()
            };

            // Brief pause so stdout/stderr tasks flush the final error lines
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;

            let reason = if !success {
                let recent_logs = {
                    let guard = logs_wait.lock().await;
                    guard.get(&id_wait).cloned().unwrap_or_default()
                };
                detect_crash_reason(&game_dir_wait, launch_time, &recent_logs)
            } else {
                None
            };

            let msg = match &reason {
                Some(r) => format!(
                    "Minecraft process exited (code: {}) — {}",
                    exit_code
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "unknown".to_string()),
                    r
                ),
                None => format!(
                    "Minecraft process exited (code: {})",
                    exit_code
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "unknown".to_string())
                ),
            };

            append_and_emit_log(
                &app_wait,
                &logs_wait,
                &id_wait,
                if success { "INFO" } else { "ERROR" },
                msg,
            )
            .await;

            if let Some(ref a) = app_wait {
                let _ = a.emit(
                    "game-exit",
                    GameExitEvent {
                        instance_id: id_wait,
                        exit_code,
                        success,
                        reason,
                    },
                );
            }

            // Reset Discord Rich Presence back to In Launcher unless another instance is still
            // running (multiple game sessions are supported at the same time).
            if !other_instance_running {
                std::thread::spawn(move || {
                    rpc_exit.set_idle();
                });
            }

            // Bring the launcher back if we auto-minimized it for the session.
            if restore_window {
                if let Some(window) = app_wait.as_ref().and_then(|a| a.get_webview_window("main")) {
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
        });
    }

    Ok(LaunchResult {
        instance_id: instance_id.to_string(),
        pid,
        command_preview,
        started_at,
    })
}

/// Terminates a running Minecraft instance cleanly by PID.
pub async fn stop_instance_impl(state: &AppState, instance_id: &str) -> Result<()> {
    let proc_info = {
        let mut running = state.running_processes.lock().await;
        running.remove(instance_id)
    };

    let Some(info) = proc_info else {
        anyhow::bail!("Instance '{}' is not currently running", instance_id);
    };

    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("taskkill");
        cmd.args(["/PID", &info.pid.to_string(), "/T", "/F"]);
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.output();
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &info.pid.to_string()])
            .output();
    }

    Ok(())
}

/// Inspects `hs_err_pid*.log`, `crash-reports/crash-*.txt`, and recent buffered log lines
/// to produce a concise crash summary for the UI.
pub fn detect_crash_reason(
    game_dir: &Path,
    launch_time: SystemTime,
    logs: &[LogEntry],
) -> Option<String> {
    // 1. Check JVM hs_err_pid*.log generated during this run
    if let Ok(entries) = fs::read_dir(game_dir) {
        let mut hs_errs: Vec<(SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with("hs_err_pid") && name.ends_with(".log") {
                    let mtime = e.metadata().ok()?.modified().ok()?;
                    if mtime >= launch_time {
                        return Some((mtime, e.path()));
                    }
                }
                None
            })
            .collect();
        hs_errs.sort_by(|a, b| b.0.cmp(&a.0));
        if let Some((_, path)) = hs_errs.first() {
            if let Ok(content) = fs::read_to_string(path) {
                let header: String = content.lines().take(100).collect::<Vec<_>>().join("\n");
                let lower = header.to_lowercase();
                if lower.contains("insufficient memory")
                    || lower.contains("native memory allocation")
                    || lower.contains("out of memory error")
                    || lower.contains("malloc failed")
                    || lower.contains("paging file is too small")
                {
                    return Some(
                        "Hết bộ nhớ native (RAM hệ thống/pagefile): giảm RAM cấp cho game hoặc đóng bớt ứng dụng"
                            .to_string(),
                    );
                }
                for line in content.lines().take(40) {
                    if line.contains("EXCEPTION_") || line.contains("Problematic frame:") {
                        return Some(truncate_reason(&format!("JVM crash: {}", line.trim())));
                    }
                }
                return Some(format!(
                    "JVM fatal crash (see {})",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
        }
    }

    // 2. Check crash-reports/crash-*.txt generated during this run
    let crash_dir = game_dir.join("crash-reports");
    if let Ok(entries) = fs::read_dir(&crash_dir) {
        let mut reports: Vec<(SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if name.ends_with(".txt") {
                    let mtime = e.metadata().ok()?.modified().ok()?;
                    if mtime >= launch_time {
                        return Some((mtime, e.path()));
                    }
                }
                None
            })
            .collect();
        reports.sort_by(|a, b| b.0.cmp(&a.0));
        if let Some((_, path)) = reports.first() {
            if let Ok(content) = fs::read_to_string(path) {
                let header: String = content.lines().take(100).collect::<Vec<_>>().join("\n");
                if header.contains("MemoryUtil.nmemReallocChecked")
                    || header.contains("MemoryUtil.memAlloc")
                    || header.contains("OutOfMemoryError")
                {
                    return Some(
                        "Hết bộ nhớ native/GPU buffer (Windows commit limit đầy): hãy giảm RAM cấp cho game xuống 8192 MB, hạ Shader hoặc đóng bớt ứng dụng nền"
                            .to_string(),
                    );
                }
                let mut desc = None;
                let mut exc = None;
                for line in content.lines().take(35) {
                    let trimmed = line.trim();
                    if let Some(d) = trimmed.strip_prefix("Description:") {
                        desc = Some(d.trim().to_string());
                    } else if exc.is_none()
                        && (trimmed.contains("Exception:") || trimmed.contains("Error:"))
                    {
                        exc = Some(trimmed.to_string());
                    }
                }
                if let Some(d) = desc {
                    let combined = match exc {
                        Some(e) => format!("{}: {}", d, e),
                        None => d,
                    };
                    return Some(truncate_reason(&combined));
                }
            }
        }
    }

    // 3. Scan last 60 log lines for high-signal exceptions / fatal errors
    let start = logs.len().saturating_sub(60);
    let tail = &logs[start..];

    // Check LWJGL / GPU native buffer OOM in logs too
    if tail.iter().rev().any(|l| {
        l.message.contains("MemoryUtil.nmemReallocChecked")
            || l.message.contains("MemoryUtil.memAlloc")
    }) {
        return Some(
            "Hết bộ nhớ native/GPU buffer (Windows commit limit đầy): hãy giảm RAM cấp cho game xuống 8192 MB, hạ Shader hoặc đóng bớt ứng dụng nền"
                .to_string(),
        );
    }

    // Check native OOM in stdout/stderr logs too
    if tail.iter().rev().any(|l| {
        let lower = l.message.to_lowercase();
        lower.contains("insufficient memory")
            || lower.contains("native memory allocation")
            || lower.contains("out of memory error")
            || lower.contains("paging file is too small")
    }) {
        return Some(
            "Hết bộ nhớ native (RAM hệ thống/pagefile): giảm RAM cấp cho game hoặc đóng bớt ứng dụng"
                .to_string(),
        );
    }

    let patterns = [
        "Caused by:",
        "UnsatisfiedLinkError",
        "OutOfMemoryError",
        "UnsupportedClassVersionError",
        "ModLoadingException",
        "Missing or unsupported mandatory dependencies",
        "NoClassDefFoundError",
        "ClassNotFoundException",
        "FATAL",
        "Exception:",
    ];
    for pat in patterns {
        if let Some(entry) = tail.iter().rev().find(|l| l.message.contains(pat)) {
            return Some(truncate_reason(entry.message.trim()));
        }
    }

    // Fallback to last ERROR line
    tail.iter()
        .rev()
        .find(|l| l.level == "ERROR" && !l.message.trim().is_empty())
        .map(|l| truncate_reason(l.message.trim()))
}

fn truncate_reason(s: &str) -> String {
    const MAX_LEN: usize = 240;
    if s.chars().count() <= MAX_LEN {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(MAX_LEN - 1).collect();
        out.push('…');
        out
    }
}

fn resolve_library_native_size(lib: &Library) -> Option<u64> {
    let raw_classifier = lib.natives.as_ref()?.get(current_mojang_os())?;
    let arch_bits = if cfg!(target_pointer_width = "64") { "64" } else { "32" };
    let classifier = raw_classifier.replace("${arch}", arch_bits);
    lib.downloads
        .as_ref()?
        .classifiers
        .as_ref()?
        .get(&classifier)?
        .size
}

fn strip_windows_verbatim(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    #[cfg(target_os = "windows")]
    {
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return stripped.to_string();
        }
    }
    s
}

fn resolve_offline_account(
    state: &AppState,
    account_id: Option<String>,
    settings: &LauncherSettings,
) -> Result<Account> {
    if let Some(ref id) = account_id {
        if let Some(acc) = state.storage.get_account(id) {
            return Ok(acc);
        }
    }
    if let Some(ref active_id) = settings.active_account_id {
        if let Some(acc) = state.storage.get_account(active_id) {
            return Ok(acc);
        }
    }
    if let Some(first) = state.storage.list_accounts().into_iter().next() {
        return Ok(first);
    }

    // Auto-create default offline account so no official Microsoft login is ever required
    state
        .storage
        .create_offline_account("Player")
        .context("Failed to auto-create default offline account 'Player'")
}

/// Resolves `(min_mb, max_mb, optional_warning)`. The RAM Guard only warns; an explicit
/// per-instance `-Xmx` is always honored so the user keeps full manual control.
pub fn resolve_launch_memory_mb(
    instance: &Instance,
    settings: &LauncherSettings,
    game_dir: &Path,
) -> (u32, u32, Option<String>) {
    let budget = MemoryBudget::current();
    let mod_count = count_installed_mod_jars(game_dir);
    let (min_mb, max_mb, mut warning) =
        resolve_launch_memory_with_budget(instance, settings, &budget, mod_count);

    // Warn when a server or another heavy app is already holding a large share of RAM.
    if let Some((name, mb)) = top_memory_consumers_mb(3)
        .into_iter()
        .find(|(_, mb)| *mb >= 2560)
    {
        let gb = mb as f64 / 1024.0;
        let hog_warning = format!(
            "Ứng dụng nền đang dùng nhiều RAM: {} (~{:.1} GB). Đóng bớt (nhất là server Minecraft hoặc ứng dụng nặng) để tránh crash modpack.",
            name, gb
        );
        warning = Some(match warning {
            Some(existing) => format!("{} {}", existing, hog_warning),
            None => hog_warning,
        });
    }

    (min_mb, max_mb, warning)
}

pub fn resolve_launch_memory_with_budget(
    instance: &Instance,
    settings: &LauncherSettings,
    budget: &MemoryBudget,
    mod_count: usize,
) -> (u32, u32, Option<String>) {
    let safe_max_xmx = budget.safe_max_xmx_mb();
    let mut warning: Option<String> = None;

    let max_mem = if let Some(explicit_max) = instance.max_memory_mb {
        let explicit_max = explicit_max.max(1024);
        if explicit_max > safe_max_xmx {
            warning = Some(format!(
                "RAM Guard: -Xmx {} MB đang cao hơn mức an toàn {} MB (RAM trống {} MB). Vẫn giữ nguyên theo cài đặt của bạn, nhưng modpack nặng có thể crash nếu thiếu RAM — hãy đóng bớt ứng dụng nền hoặc giảm RAM thủ công.",
                explicit_max, safe_max_xmx, budget.available_mb
            ));
        }
        explicit_max
    } else {
        // Auto mode: heavy Forge/NeoForge packs get 8-10 GB, but never above the safe budget.
        let desired = if mod_count >= 200
            && matches!(instance.loader, ModLoader::Forge | ModLoader::NeoForge)
        {
            settings.default_max_memory_mb.clamp(8192, 10240)
        } else {
            settings.default_max_memory_mb.max(1024)
        };

        if desired > safe_max_xmx {
            warning = Some(format!(
                "RAM Guard: modpack cần ~{} MB nhưng chỉ an toàn với {} MB (RAM trống {} MB). Đã tự giảm -Xmx để tránh crash OOM.",
                desired, safe_max_xmx, budget.available_mb
            ));
            safe_max_xmx
        } else {
            desired
        }
    };

    // Keep -Xms lazy/modest by default so Windows commit stays lean during shader + chunk load spikes.
    let min_mem = match instance.min_memory_mb {
        Some(explicit_min) => explicit_min.clamp(256, max_mem),
        None => 512u32.min(max_mem),
    };

    (min_mem, max_mem, warning)
}

fn count_installed_mod_jars(game_dir: &Path) -> usize {
    let mods_dir = game_dir.join("mods");
    fs::read_dir(&mods_dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .to_lowercase()
                        .ends_with(".jar")
                })
                .count()
        })
        .unwrap_or(0)
}

/// Resolves the exact Java runtime required for `instance.mc_version`:
/// - `instance.java_path` (explicit override) -> honored as-is.
/// - Otherwise exact `required_major` ONLY (8 for ≤1.16.5, 17 for 1.17–1.20.4, 21 for ≥1.20.5).
/// - If missing, auto-downloads Adoptium Temurin of `required_major` into `<app_data>/runtimes/`.
async fn resolve_java_path(
    app: Option<&AppHandle>,
    state: &AppState,
    instance: &Instance,
    settings: &LauncherSettings,
    required_major: u32,
    instance_id: &str,
) -> Result<(String, u32)> {
    // 1. Explicit per-instance override (allowed to pick any major)
    if let Some(ref p) = instance.java_path {
        let path = Path::new(p);
        if path.is_file() {
            let p_clone = path.to_path_buf();
            let probed_major = tokio::task::spawn_blocking(move || {
                probe_java_binary(&p_clone).map(|j| j.major_version)
            })
            .await
            .ok()
            .flatten()
            .unwrap_or(required_major);
            return Ok((p.clone(), probed_major));
        }
    }

    // 2. Global settings java_path — use ONLY if its major version matches `required_major`
    if let Some(ref p) = settings.java_path {
        let path = Path::new(p);
        if path.is_file() {
            let p_clone = path.to_path_buf();
            let probed = tokio::task::spawn_blocking(move || probe_java_binary(&p_clone))
                .await
                .ok()
                .flatten();
            if let Some(info) = probed {
                if info.major_version == required_major {
                    return Ok((p.clone(), info.major_version));
                }
            }
        }
    }

    // 3. Scan detected JDKs (including launcher-managed runtimes/) for exact `required_major` ONLY
    let runtime_dir = state.storage.runtime_dir();
    let rt_scan = runtime_dir.clone();
    let detected = tokio::task::spawn_blocking(move || {
        detect_java_installations_sync(Some(&rt_scan))
    })
    .await
    .unwrap_or_default();

    if let Some(exact) = detected
        .iter()
        .find(|j| j.is_64bit && j.major_version == required_major)
        .or_else(|| detected.iter().find(|j| j.major_version == required_major))
    {
        return Ok((exact.path.clone(), exact.major_version));
    }

    // 4. Exact major missing — auto-download Adoptium Temurin JDK of `required_major`
    let app_owned = app.cloned();
    append_and_emit_log(
        &app_owned,
        &state.instance_logs,
        instance_id,
        "INFO",
        format!(
            "Java {} is required for Minecraft {} and not installed — auto-downloading Adoptium Temurin JDK {}...",
            required_major, instance.mc_version, required_major
        ),
    )
    .await;

    let installed = install_adoptium_java_impl(
        app,
        &state.http_client,
        &runtime_dir,
        required_major,
    )
    .await
    .with_context(|| {
        format!(
            "Failed to auto-download Adoptium Temurin JDK {} required for Minecraft {}",
            required_major, instance.mc_version
        )
    })?;

    Ok((installed.path, installed.major_version))
}

async fn load_vanilla_manifest(state: &AppState, mc_version: &str) -> Result<VersionManifest> {
    let cache_dir = state.storage.cache_dir();
    let versions_dir = state.storage.versions_dir();
    let version_json_path = versions_dir
        .join(mc_version)
        .join(format!("{}.json", mc_version));

    if version_json_path.is_file() {
        let text = fs::read_to_string(&version_json_path)?;
        return Ok(serde_json::from_str(&text)?);
    }

    let piston = fetch_piston_manifest(&state.http_client, &cache_dir).await?;
    let entry = piston
        .versions
        .into_iter()
        .find(|v| v.id == mc_version)
        .with_context(|| {
            format!(
                "Minecraft version '{}' not found in Mojang Piston Meta",
                mc_version
            )
        })?;

    let text = state
        .http_client
        .get(&entry.url)
        .send()
        .await
        .context("Failed to fetch Minecraft version JSON")?
        .error_for_status()?
        .text()
        .await?;

    if let Some(parent) = version_json_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let _ = fs::write(&version_json_path, &text);
    serde_json::from_str(&text).context("Failed to parse Minecraft version JSON")
}

async fn resolve_loader_version(state: &AppState, instance: &Instance) -> Result<String> {
    if let Some(ref v) = instance.loader_version {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }

    let versions =
        list_loader_versions_impl(&state.http_client, instance.loader, &instance.mc_version)
            .await?;
    versions
        .iter()
        .find(|v| v.stable)
        .or_else(|| versions.first())
        .map(|v| v.version.clone())
        .with_context(|| {
            format!(
                "No {:?} loader version available for Minecraft {}",
                instance.loader, instance.mc_version
            )
        })
}

async fn load_fabric_or_quilt_manifest(
    state: &AppState,
    instance: &Instance,
) -> Result<VersionManifest> {
    let versions_dir = state.storage.versions_dir();
    let loader_ver = resolve_loader_version(state, instance).await?;

    let profile_url = match instance.loader {
        ModLoader::Fabric => format!(
            "https://meta.fabricmc.net/v2/versions/loader/{}/{}/profile/json",
            instance.mc_version, loader_ver
        ),
        ModLoader::Quilt => format!(
            "https://meta.quiltmc.org/v3/versions/loader/{}/{}/profile/json",
            instance.mc_version, loader_ver
        ),
        _ => anyhow::bail!("Expected Fabric or Quilt loader"),
    };

    let profile_cache = versions_dir.join(format!(
        "{}-{:?}-{}.json",
        instance.mc_version, instance.loader, loader_ver
    ));

    if profile_cache.is_file() {
        let text = fs::read_to_string(&profile_cache)?;
        return Ok(serde_json::from_str(&text)?);
    }

    let text = state
        .http_client
        .get(&profile_url)
        .send()
        .await
        .with_context(|| format!("Failed to fetch {:?} profile JSON", instance.loader))?
        .error_for_status()?
        .text()
        .await?;
    let _ = fs::write(&profile_cache, &text);
    serde_json::from_str(&text).context("Failed to parse loader profile JSON")
}

fn expand_argument_item(item: &ArgumentItem, vars: &HashMap<&str, String>) -> Vec<String> {
    match item {
        ArgumentItem::Simple(s) => vec![substitute_vars(s, vars)],
        ArgumentItem::Conditional { rules, value } => {
            if evaluate_rules(rules) {
                value
                    .clone()
                    .into_vec()
                    .into_iter()
                    .map(|s| substitute_vars(&s, vars))
                    .collect()
            } else {
                Vec::new()
            }
        }
    }
}

pub fn substitute_vars(template: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = template.to_string();
    for (k, v) in vars {
        let placeholder = format!("${{{}}}", k);
        if out.contains(&placeholder) {
            out = out.replace(&placeholder, v);
        }
    }
    out
}

fn build_game_arguments(
    manifest: &VersionManifest,
    vars: &HashMap<&str, String>,
    instance: &Instance,
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();

    if let Some(ref section) = manifest.arguments {
        for item in &section.game {
            args.extend(expand_argument_item(item, vars));
        }
    } else if let Some(ref legacy) = manifest.minecraft_arguments {
        for token in legacy.split_whitespace() {
            args.push(substitute_vars(token, vars));
        }
    } else {
        args.extend([
            "--username".to_string(),
            vars.get("auth_player_name").cloned().unwrap_or_default(),
            "--version".to_string(),
            vars.get("version_name").cloned().unwrap_or_default(),
            "--gameDir".to_string(),
            vars.get("game_directory").cloned().unwrap_or_default(),
            "--assetsDir".to_string(),
            vars.get("assets_root").cloned().unwrap_or_default(),
            "--assetIndex".to_string(),
            vars.get("assets_index_name").cloned().unwrap_or_default(),
            "--uuid".to_string(),
            vars.get("auth_uuid").cloned().unwrap_or_default(),
            "--accessToken".to_string(),
            "0".to_string(),
            "--userType".to_string(),
            "legacy".to_string(),
            "--versionType".to_string(),
            "HyperCraft".to_string(),
        ]);
    }

    if let (Some(w), Some(h)) = (instance.resolution_width, instance.resolution_height) {
        args.push("--width".to_string());
        args.push(w.to_string());
        args.push("--height".to_string());
        args.push(h.to_string());
    }
    if instance.fullscreen {
        args.push("--fullscreen".to_string());
    }

    args
}

fn infer_log_level(line: &str) -> &'static str {
    if line.contains("/ERROR") || line.contains("[ERROR]") || line.contains("Exception") {
        "ERROR"
    } else if line.contains("/WARN") || line.contains("[WARN]") {
        "WARN"
    } else {
        "INFO"
    }
}

async fn append_and_emit_log(
    app: &Option<AppHandle>,
    logs_mutex: &Arc<tokio::sync::Mutex<HashMap<String, Vec<LogEntry>>>>,
    instance_id: &str,
    level: &str,
    message: String,
) {
    let entry = LogEntry {
        timestamp: Utc::now().to_rfc3339(),
        level: level.to_string(),
        message,
    };

    {
        let mut guard = logs_mutex.lock().await;
        let buf = guard.entry(instance_id.to_string()).or_default();
        buf.push(entry.clone());
        if buf.len() > MAX_BUFFERED_LOGS {
            let excess = buf.len() - MAX_BUFFERED_LOGS;
            buf.drain(0..excess);
        }
    }

    if let Some(ref a) = app {
        let _ = a.emit(
            "game-log",
            GameLogEvent {
                instance_id: instance_id.to_string(),
                entry,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::offline_player_uuid;

    #[test]
    fn test_offline_uuid_deterministic() {
        let u1 = offline_player_uuid("Steve");
        let u2 = offline_player_uuid("Steve");
        let u3 = offline_player_uuid("Alex");
        assert_eq!(u1, u2);
        assert_ne!(u1, u3);
        assert_eq!(u1.len(), 36);
    }

    #[test]
    fn test_substitute_vars() {
        let mut vars = HashMap::new();
        vars.insert("auth_player_name", "HyperPlayer".to_string());
        vars.insert("auth_uuid", "1234567890abcdef".to_string());
        vars.insert("library_directory", r"C:\libs".to_string());
        vars.insert("classpath_separator", ";".to_string());
        assert_eq!(
            substitute_vars("--username=${auth_player_name}", &vars),
            "--username=HyperPlayer"
        );
        assert_eq!(
            substitute_vars("${library_directory}/a.jar${classpath_separator}${library_directory}/b.jar", &vars),
            r"C:\libs/a.jar;C:\libs/b.jar"
        );
    }

    #[test]
    fn test_detect_crash_reason_from_logs() {
        let logs = vec![
            LogEntry {
                timestamp: "t1".to_string(),
                level: "INFO".to_string(),
                message: "Starting game".to_string(),
            },
            LogEntry {
                timestamp: "t2".to_string(),
                level: "ERROR".to_string(),
                message: "Caused by: java.lang.UnsatisfiedLinkError: Failed to locate library: lwjgl.dll".to_string(),
            },
        ];
        let reason = detect_crash_reason(Path::new("nonexistent-dir"), SystemTime::now(), &logs);
        assert!(reason
            .unwrap()
            .contains("UnsatisfiedLinkError: Failed to locate library: lwjgl.dll"));
    }

    #[test]
    fn test_detect_crash_reason_native_oom() {
        let logs = vec![LogEntry {
            timestamp: "t1".to_string(),
            level: "ERROR".to_string(),
            message: "# There is insufficient memory for the Java Runtime Environment to continue."
                .to_string(),
        }];
        let reason = detect_crash_reason(Path::new("nonexistent-dir"), SystemTime::now(), &logs)
            .unwrap();
        assert!(reason.contains("Hết bộ nhớ native"));

        let gpu_logs = vec![LogEntry {
            timestamp: "t2".to_string(),
            level: "ERROR".to_string(),
            message: "Caused by: java.lang.OutOfMemoryError at org.lwjgl.system.MemoryUtil.nmemReallocChecked"
                .to_string(),
        }];
        let gpu_reason =
            detect_crash_reason(Path::new("nonexistent-dir"), SystemTime::now(), &gpu_logs)
                .unwrap();
        assert!(gpu_reason.contains("Hết bộ nhớ native/GPU buffer"));
    }

    #[test]
    fn test_resolve_launch_memory_warning_and_auto_sizing() {
        let settings = LauncherSettings {
            instances_dir: ".".to_string(),
            java_path: None,
            default_min_memory_mb: 1024,
            default_max_memory_mb: 10240,
            default_gc_profile: crate::models::GcProfile::G1LowLatency,
            enable_hypercraft_agent: true,
            enable_high_priority: true,
            enable_gamemode_tweaks: true,
            close_launcher_on_launch: false,
            concurrent_downloads: 8,
            active_account_id: None,
            enable_multi_platform_skins: true,
            skin_providers: crate::models::default_skin_providers(),
            enable_discord_rpc: false,
            discord_client_id: None,
            curseforge_api_key: None,
            language: "vi".to_string(),
            background_image_path: None,
            background_opacity: 70,
            background_brightness: 100,
            background_blur: 0,
        };
        let mut inst = Instance {
            id: "i1".to_string(),
            name: "BigPack".to_string(),
            mc_version: "1.20.1".to_string(),
            loader: ModLoader::Forge,
            loader_version: Some("47.4.20".to_string()),
            icon_path: None,
            game_dir: ".".to_string(),
            java_path: None,
            min_memory_mb: None,
            max_memory_mb: None,
            jvm_args: vec![],
            gc_profile: crate::models::GcProfile::G1LowLatency,
            use_hypercraft_agent: false,
            resolution_width: None,
            resolution_height: None,
            fullscreen: false,
            modpack_source: None,
            modpack_version: None,
            modpack_platform: None,
            modpack_project_id: None,
            modpack_file_id: None,
            play_time_seconds: 0,
            created_at: "".to_string(),
            last_played_at: None,
        };

        // Total 32 GB, 12 GB free -> safe Xmx = 7 GB (4.5 GB reserved for native/OS)
        let budget = MemoryBudget {
            total_mb: 32768,
            available_mb: 12000,
            commit_available_mb: Some(12000),
        };
        let (min_mb, max_mb, warn) =
            resolve_launch_memory_with_budget(&inst, &settings, &budget, 438);
        assert_eq!(max_mb, 7168);
        assert_eq!(min_mb, 512);
        assert!(warn.is_some());

        // Lighter pack (<200 mods) also keeps Xms lazy (512 MB) and uses the configured default.
        let roomy_budget = MemoryBudget {
            total_mb: 32768,
            available_mb: 24000,
            commit_available_mb: Some(24000),
        };
        let (min_light, max_light, _) =
            resolve_launch_memory_with_budget(&inst, &settings, &roomy_budget, 50);
        assert_eq!(min_light, 512);
        assert_eq!(max_light, 10240);

        // Explicit max_memory_mb is always honored; the guard only warns when it is above the
        // currently safe budget.
        inst.max_memory_mb = Some(10240);
        let (_min2, max2, warn2) =
            resolve_launch_memory_with_budget(&inst, &settings, &budget, 438);
        assert_eq!(max2, 10240);
        assert!(warn2.is_some());

        // A value below the safe ceiling is preserved.
        inst.max_memory_mb = Some(6144);
        let (_min3, max3, warn3) =
            resolve_launch_memory_with_budget(&inst, &settings, &budget, 438);
        assert_eq!(max3, 6144);
        assert!(warn3.is_none());

        // Commit charge can be the real limiter even when physical RAM looks free.
        let commit_tight = MemoryBudget {
            total_mb: 32768,
            available_mb: 24000,
            commit_available_mb: Some(5000),
        };
        inst.max_memory_mb = None;
        let (_min4, max4, warn4) =
            resolve_launch_memory_with_budget(&inst, &settings, &commit_tight, 438);
        assert_eq!(max4, 1024);
        assert!(warn4.is_some());
    }

    #[tokio::test]
    #[ignore]
    async fn test_live_forge_1_20_1_linggango_boot() {
        let state = AppState::new().expect("AppState::new failed");
        let versions_dir = state.storage.versions_dir();
        let libraries_dir = state.storage.libraries_dir();
        let cache_dir = state.storage.cache_dir();

        // Use real Linggango instance if present
        let instances = state.storage.list_instances();
        let inst = instances
            .into_iter()
            .find(|i| i.game_dir.contains("Linggango-5c13b071"))
            .expect("Linggango-5c13b071 instance not found");

        let settings = state.storage.get_settings();
        let mut manifest = load_vanilla_manifest(&state, &inst.mc_version)
            .await
            .expect("load_vanilla_manifest failed");

        let required_java = recommended_java_major_for_mc(&inst.mc_version);
        assert_eq!(required_java, 17);

        let (java_path, actual_major) =
            resolve_java_path(None, &state, &inst, &settings, required_java, &inst.id)
                .await
                .expect("resolve_java_path failed");
        println!("Selected Java {}: {}", actual_major, java_path);
        assert_eq!(actual_major, 17, "MC 1.20.1 must use Java 17!");

        let client_jar_path = versions_dir
            .join(&inst.mc_version)
            .join(format!("{}.jar", inst.mc_version));
        if let Some(client_dl) = manifest.downloads.as_ref().and_then(|d| d.client.as_ref()) {
            download_files_parallel(
                None,
                &state.http_client,
                vec![DownloadTask {
                    url: client_dl.url.clone(),
                    dest_path: client_jar_path.clone(),
                    expected_sha1: client_dl.sha1.clone(),
                    expected_size: client_dl.size,
                    label: format!("client-{}.jar", inst.mc_version),
                }],
                1,
                "test",
                "client",
            )
            .await
            .expect("client jar download failed");
        }

        let loader_ver = inst
            .loader_version
            .clone()
            .unwrap_or_else(|| "47.4.20".to_string());
        let loader_manifest = ensure_forge_or_neoforge_installed(
            None,
            &state.http_client,
            ModLoader::Forge,
            &inst.mc_version,
            &loader_ver,
            &java_path,
            &client_jar_path,
            &versions_dir,
            &libraries_dir,
            &cache_dir,
            16,
            "test",
        )
        .await
        .expect("Forge install failed");
        println!("Forge mainClass: {}", loader_manifest.main_class);
        assert!(loader_manifest.main_class.contains("BootstrapLauncher"));
        merge_loader_manifest(&mut manifest, loader_manifest);

        let mut core_tasks = Vec::new();
        let mut classpath_entries = Vec::new();
        let mut native_jar_paths = Vec::new();
        let mut seen = HashSet::new();
        for lib in &manifest.libraries {
            if !evaluate_rules(&lib.rules) {
                continue;
            }
            if !seen.insert(library_dedup_key(&lib.name)) {
                continue;
            }
            if let Some((rel_path, url, sha1)) = resolve_library_artifact(lib) {
                if !is_native_matching_host_arch(&rel_path) {
                    continue;
                }
                let dest = libraries_dir.join(&rel_path);
                if rel_path.to_lowercase().contains("natives-") {
                    native_jar_paths.push(dest.clone());
                }
                classpath_entries.push(dest.clone());
                if !url.is_empty() {
                    core_tasks.push(DownloadTask {
                        url,
                        dest_path: dest,
                        expected_sha1: sha1,
                        expected_size: lib
                            .downloads
                            .as_ref()
                            .and_then(|d| d.artifact.as_ref())
                            .and_then(|a| a.size),
                        label: lib.name.clone(),
                    });
                }
            }
        }
        download_files_parallel(None, &state.http_client, core_tasks, 16, "test", "libs")
            .await
            .expect("libs download failed");

        let game_dir = PathBuf::from(&inst.game_dir);
        let natives_dir = game_dir.join("natives").join(&inst.mc_version);
        let extracted = extract_native_jars_cached(&native_jar_paths, &natives_dir)
            .expect("extract_native_jars_cached failed");
        println!("Extracted {} x64 native DLLs to {}", extracted, natives_dir.display());

        // Verify lwjgl.dll is x64 (PE machine 0x8664)!
        let lwjgl_dll = natives_dir.join("lwjgl.dll");
        assert!(lwjgl_dll.is_file(), "lwjgl.dll missing in natives dir");
        let bytes = fs::read(&lwjgl_dll).unwrap();
        let pe_off = u32::from_le_bytes(bytes[0x3C..0x40].try_into().unwrap()) as usize;
        let machine = u16::from_le_bytes(bytes[pe_off + 4..pe_off + 6].try_into().unwrap());
        println!("lwjgl.dll PE Machine = 0x{:04X}", machine);
        assert_eq!(machine, 0x8664, "Expected x64 lwjgl.dll (0x8664), got 0x{:04X}", machine);

        // Build Forge command & run for up to 12 seconds to verify ModLauncher starts
        let cp_sep = ";";
        let classpath = classpath_entries
            .iter()
            .filter(|p| p.is_file())
            .map(|p| p.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join(cp_sep);
        let natives_str = strip_windows_verbatim(&fs::canonicalize(&natives_dir).unwrap());
        let libraries_str = strip_windows_verbatim(&fs::canonicalize(&libraries_dir).unwrap());
        let assets_dir = state.storage.assets_dir();
        let asset_index_id = manifest
            .asset_index
            .as_ref()
            .map(|a| a.id.clone())
            .unwrap_or_else(|| "5".to_string());

        let mut vars: HashMap<&str, String> = HashMap::new();
        vars.insert("auth_player_name", "HyperTest".to_string());
        vars.insert("version_name", manifest.id.clone());
        vars.insert("game_directory", game_dir.to_string_lossy().to_string());
        vars.insert("assets_root", assets_dir.to_string_lossy().to_string());
        vars.insert("assets_index_name", asset_index_id);
        vars.insert("auth_uuid", "00000000000030008000000000000001".to_string());
        vars.insert("auth_access_token", "0".to_string());
        vars.insert("clientid", "0".to_string());
        vars.insert("auth_xuid", "0".to_string());
        vars.insert("user_type", "legacy".to_string());
        vars.insert("version_type", "HyperCraft".to_string());
        vars.insert("natives_directory", natives_str.clone());
        vars.insert("library_directory", libraries_str.clone());
        vars.insert("classpath_separator", cp_sep.to_string());
        vars.insert("classpath", classpath.clone());

        let (min_mem, max_mem, ram_warn) = resolve_launch_memory_mb(&inst, &settings, &game_dir);
        println!(
            "Resolved memory: Xms={}M, Xmx={}M, warning={:?}",
            min_mem, max_mem, ram_warn
        );

        let jvm_resp = build_jvm_flags_for_java(
            &JvmFlagsRequest {
                min_memory_mb: min_mem,
                max_memory_mb: max_mem,
                gc_profile: inst.gc_profile,
                cpu_threads: None,
                use_hypercraft_agent: inst.use_hypercraft_agent && settings.enable_hypercraft_agent,
                agent_jar_path: None,
                extra_args: inst.jvm_args.clone(),
            },
            Some(actual_major),
        );
        println!("Generated JVM flags ({}): {:?}", jvm_resp.flags.len(), jvm_resp.flags);

        let mut full_args: Vec<String> = Vec::new();
        full_args.extend(jvm_resp.flags);
        full_args.push(format!("-Djava.library.path={}", natives_str));
        full_args.push(format!("-Dorg.lwjgl.librarypath={}", natives_str));
        full_args.push(format!("-Djna.tmpdir={}", natives_str));
        if let Some(ref args_section) = manifest.arguments {
            let mut skip_next = false;
            for item in &args_section.jvm {
                for arg in expand_argument_item(item, &vars) {
                    if skip_next {
                        skip_next = false;
                        continue;
                    }
                    if arg == "-cp" {
                        skip_next = true;
                        continue;
                    }
                    if arg == classpath
                        || arg.starts_with("-Djava.library.path=")
                        || arg.starts_with("-Djna.tmpdir=")
                        || arg.starts_with("-Dorg.lwjgl.librarypath=")
                        || arg.starts_with("-Dminecraft.launcher.")
                    {
                        continue;
                    }
                    full_args.push(arg);
                }
            }
        }
        full_args.push("-cp".to_string());
        full_args.push(classpath);
        full_args.push(manifest.main_class.clone());
        full_args.extend(build_game_arguments(&manifest, &vars, &inst));

        let mut child = Command::new(&java_path)
            .args(&full_args)
            .current_dir(&game_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("Failed to spawn Forge test process");

        let pid = child.id().expect("missing pid");
        println!("Spawned Linggango PID {}", pid);

        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let out_lines = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
        let out_c1 = Arc::clone(&out_lines);
        let out_c2 = Arc::clone(&out_lines);

        tokio::spawn(async move {
            let mut r = BufReader::new(stdout).lines();
            while let Ok(Some(l)) = r.next_line().await {
                if l.contains("ModLauncher")
                    || l.contains("Game took")
                    || l.contains("Sound engine started")
                    || l.contains("HYPERCRAFT_TELEMETRY")
                    || l.contains("FATAL")
                    || l.contains("insufficient memory")
                {
                    println!("[OUT] {}", l);
                }
                out_c1.lock().await.push(l);
            }
        });
        tokio::spawn(async move {
            let mut r = BufReader::new(stderr).lines();
            while let Ok(Some(l)) = r.next_line().await {
                if l.contains("ERROR")
                    || l.contains("Exception")
                    || l.contains("insufficient memory")
                {
                    println!("[ERR] {}", l);
                }
                out_c2.lock().await.push(l);
            }
        });

        let start = tokio::time::Instant::now();
        let max_boot_wait = std::time::Duration::from_secs(240);
        let mut reached_menu_at: Option<tokio::time::Instant> = None;
        let mut peak_commit_mb: u64 = 0;
        let mut peak_rss_mb: u64 = 0;
        let mut sys = sysinfo::System::new();
        let sys_pid = sysinfo::Pid::from_u32(pid);
        let mut exited_early: Option<std::process::ExitStatus> = None;

        loop {
            if let Ok(Some(status)) = child.try_wait() {
                exited_early = Some(status);
                break;
            }

            sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[sys_pid]), true);
            if let Some(proc_info) = sys.process(sys_pid) {
                let commit_mb = proc_info.virtual_memory() / (1024 * 1024);
                let rss_mb = proc_info.memory() / (1024 * 1024);
                peak_commit_mb = peak_commit_mb.max(commit_mb);
                peak_rss_mb = peak_rss_mb.max(rss_mb);
            }

            if reached_menu_at.is_none() {
                let lines = out_lines.lock().await;
                if lines.iter().any(|l| {
                    l.contains("Game took")
                        || l.contains("Sound engine started")
                        || l.contains("OpenAL initialized")
                }) {
                    println!(
                        "Reached main menu at {:.1}s! Holding for 125s to verify stability...",
                        start.elapsed().as_secs_f64()
                    );
                    reached_menu_at = Some(tokio::time::Instant::now());
                } else if start.elapsed() > max_boot_wait {
                    println!("Timed out waiting for main menu after {}s", max_boot_wait.as_secs());
                    break;
                }
            } else if let Some(menu_t) = reached_menu_at {
                if menu_t.elapsed() >= std::time::Duration::from_secs(125) {
                    println!(
                        "Stayed alive for {:.1}s at main menu! Peak commit={} MB, Peak RSS={} MB",
                        menu_t.elapsed().as_secs_f64(),
                        peak_commit_mb,
                        peak_rss_mb
                    );
                    break;
                }
            }

            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        }

        let _ = child.kill().await;
        assert!(
            exited_early.is_none(),
            "Linggango crashed/exited early with {:?}! Peak commit={} MB, Peak RSS={} MB",
            exited_early,
            peak_commit_mb,
            peak_rss_mb
        );
        assert!(reached_menu_at.is_some(), "Linggango did not reach main menu");
        println!(
            "SUCCESS: Java {} | Xmx={}M | Peak commit={} MB | Peak RSS={} MB",
            actual_major, max_mem, peak_commit_mb, peak_rss_mb
        );
    }
}
