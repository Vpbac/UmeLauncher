pub mod auth;
pub mod background;
pub mod discord_rpc;
pub mod minecraft;
pub mod models;
pub mod modpack;
pub mod optimizer;
pub mod skins;
pub mod storage;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use tauri::State;
use tokio::sync::Mutex;

use crate::discord_rpc::DiscordRpcManager;
use crate::models::{
    Account, CreateInstanceRequest, Instance, LauncherSettings, LogEntry, MicrosoftDeviceCode,
    ResolvedSkin, UpdateInstanceRequest,
};
use crate::storage::Storage;

#[derive(Debug, Clone)]
pub struct RunningProcess {
    pub pid: u32,
    pub instance_id: String,
    pub started_at: String,
}

pub struct AppState {
    pub storage: Arc<Storage>,
    pub http_client: reqwest::Client,
    pub running_processes: Arc<Mutex<HashMap<String, RunningProcess>>>,
    pub launching_instances: Arc<Mutex<HashSet<String>>>,
    pub instance_logs: Arc<Mutex<HashMap<String, Vec<LogEntry>>>>,
    pub discord_rpc: Arc<DiscordRpcManager>,
    pub microsoft_flows: Arc<Mutex<HashMap<String, auth::PendingDeviceFlow>>>,
}

impl AppState {
    pub fn new() -> anyhow::Result<Self> {
        let storage = Arc::new(Storage::init()?);
        let settings = storage.get_settings();
        let discord_rpc = Arc::new(DiscordRpcManager::new(
            settings.enable_discord_rpc,
            settings.discord_client_id.clone(),
        ));
        let rpc_init = Arc::clone(&discord_rpc);
        std::thread::spawn(move || {
            rpc_init.set_idle();
        });

        let http_client = reqwest::Client::builder()
            .user_agent(format!("UmeLauncher/{} (by VPBAC)", env!("CARGO_PKG_VERSION")))
            .tcp_nodelay(true)
            .pool_max_idle_per_host(16)
            .pool_idle_timeout(std::time::Duration::from_secs(60))
            .connect_timeout(std::time::Duration::from_secs(15))
            .build()?;

        Ok(Self {
            storage,
            http_client,
            running_processes: Arc::new(Mutex::new(HashMap::new())),
            launching_instances: Arc::new(Mutex::new(HashSet::new())),
            instance_logs: Arc::new(Mutex::new(HashMap::new())),
            discord_rpc,
            microsoft_flows: Arc::new(Mutex::new(HashMap::new())),
        })
    }
}

// ============================================================================
// Account CRUD Commands
// ============================================================================

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> Result<Vec<Account>, String> {
    Ok(state.storage.list_accounts())
}

#[tauri::command]
fn create_offline_account(
    state: State<'_, AppState>,
    username: String,
) -> Result<Account, String> {
    state
        .storage
        .create_offline_account(&username)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_account(state: State<'_, AppState>, account_id: String) -> Result<(), String> {
    state
        .storage
        .delete_account(&account_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_active_account(
    state: State<'_, AppState>,
    account_id: Option<String>,
) -> Result<LauncherSettings, String> {
    state
        .storage
        .set_active_account(account_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resolve_player_skin(
    state: State<'_, AppState>,
    username: String,
    preferred_source: Option<String>,
) -> Result<ResolvedSkin, String> {
    let cache_dir = state.storage.cache_dir();
    let providers = state.storage.get_settings().skin_providers;
    skins::resolve_player_skin_impl(
        &state.http_client,
        &cache_dir,
        &username,
        preferred_source.as_deref(),
        &providers,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_account_skin(
    state: State<'_, AppState>,
    account_id: String,
    skin_path: Option<String>,
    skin_model: Option<String>,
    skin_source: Option<String>,
    skin_username_override: Option<String>,
) -> Result<Account, String> {
    let persisted_path = match skin_path.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(src) => Some(
            skins::copy_skin_to_account_storage(state.storage.base_dir(), &account_id, src)
                .map_err(|e| e.to_string())?,
        ),
        None => None,
    };

    state
        .storage
        .set_account_skin(
            &account_id,
            persisted_path,
            skin_model,
            skin_source,
            skin_username_override,
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_local_skin_data_url(skin_path: String) -> Result<Option<String>, String> {
    skins::read_local_skin_data_url(&skin_path).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_account_cape(
    state: State<'_, AppState>,
    account_id: String,
    cape_path: Option<String>,
) -> Result<Account, String> {
    let persisted_path = match cape_path.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(src) => Some(
            skins::copy_cape_to_account_storage(state.storage.base_dir(), &account_id, src)
                .map_err(|e| e.to_string())?,
        ),
        None => None,
    };
    let source = persisted_path.as_ref().map(|_| "local".to_string());
    state
        .storage
        .set_account_cape(&account_id, persisted_path, source)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_cape_data_url(cape_path: String) -> Result<Option<String>, String> {
    skins::read_local_skin_data_url(&cape_path).map_err(|e| e.to_string())
}

// ============================================================================
// Microsoft (Premium) Account Login
// ============================================================================

#[tauri::command]
async fn start_microsoft_login(
    state: State<'_, AppState>,
) -> Result<MicrosoftDeviceCode, String> {
    let (code, flow) = auth::start_device_code(&state.http_client)
        .await
        .map_err(|e| e.to_string())?;
    state
        .microsoft_flows
        .lock()
        .await
        .insert(code.flow_id.clone(), flow);
    Ok(code)
}

#[tauri::command]
async fn poll_microsoft_login(
    state: State<'_, AppState>,
    flow_id: String,
) -> Result<auth::MicrosoftPollResult, String> {
    let flow = state
        .microsoft_flows
        .lock()
        .await
        .get(&flow_id)
        .cloned()
        .ok_or_else(|| "Phiên đăng nhập Microsoft không tồn tại hoặc đã kết thúc".to_string())?;

    let result = auth::poll_device_code(&state.storage, &state.http_client, &flow)
        .await
        .map_err(|e| e.to_string())?;

    if result.status != "pending" {
        state.microsoft_flows.lock().await.remove(&flow_id);
    }
    if let Some(ref account) = result.account {
        let _ = state.storage.set_active_account(Some(account.id.clone()));
    }
    Ok(result)
}

#[tauri::command]
async fn login_custom_auth_server(
    state: State<'_, AppState>,
    server_url: String,
    username: String,
    password: String,
) -> Result<Account, String> {
    auth::yggdrasil_authenticate(
        &state.storage,
        &state.http_client,
        &server_url,
        &username,
        &password,
        false,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn register_custom_auth_server(
    state: State<'_, AppState>,
    server_url: String,
    username: String,
    password: String,
) -> Result<Account, String> {
    auth::yggdrasil_authenticate(
        &state.storage,
        &state.http_client,
        &server_url,
        &username,
        &password,
        true,
    )
    .await
    .map_err(|e| e.to_string())
}

// ============================================================================
// Background Image
// ============================================================================

#[tauri::command]
fn save_background_image(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<String, String> {
    background::save_background_image(state.storage.base_dir(), &source_path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_background_image_data_url(image_path: String) -> Result<Option<String>, String> {
    background::read_image_data_url(&image_path).map_err(|e| e.to_string())
}

// ============================================================================
// Instance & Settings CRUD Commands
// ============================================================================

#[tauri::command]
fn list_instances(state: State<'_, AppState>) -> Result<Vec<Instance>, String> {
    Ok(state.storage.list_instances())
}

#[tauri::command]
fn create_instance(
    state: State<'_, AppState>,
    request: CreateInstanceRequest,
) -> Result<Instance, String> {
    state
        .storage
        .create_instance(request)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_instance(
    state: State<'_, AppState>,
    request: UpdateInstanceRequest,
) -> Result<Instance, String> {
    state
        .storage
        .update_instance(request)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_instance(state: State<'_, AppState>, instance_id: String) -> Result<(), String> {
    state
        .storage
        .delete_instance(&instance_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<LauncherSettings, String> {
    Ok(state.storage.get_settings())
}

#[tauri::command]
fn save_settings(
    state: State<'_, AppState>,
    settings: LauncherSettings,
) -> Result<LauncherSettings, String> {
    let saved = state
        .storage
        .save_settings(settings)
        .map_err(|e| e.to_string())?;
    let rpc = Arc::clone(&state.discord_rpc);
    let enabled = saved.enable_discord_rpc;
    let client_id = saved.discord_client_id.clone();
    std::thread::spawn(move || {
        rpc.update_config(enabled, client_id);
    });
    Ok(saved)
}

#[tauri::command]
fn open_instance_folder(state: State<'_, AppState>, instance_id: String) -> Result<(), String> {
    let instance = state
        .storage
        .get_instance(&instance_id)
        .ok_or_else(|| format!("Instance not found: {}", instance_id))?;

    let path = PathBuf::from(&instance.game_dir);
    if !path.exists() {
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("Failed to open folder in Explorer: {}", e))?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("Failed to open folder in Finder: {}", e))?;
    }

    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("Failed to open folder: {}", e))?;
    }

    Ok(())
}

// ============================================================================
// Tauri Application Entry
// ============================================================================

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state = AppState::new().expect("Failed to initialize UmeLauncher state");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            // Accounts & Skins
            list_accounts,
            create_offline_account,
            delete_account,
            set_active_account,
            resolve_player_skin,
            set_account_skin,
            get_local_skin_data_url,
            set_account_cape,
            get_cape_data_url,
            // Microsoft premium login
            start_microsoft_login,
            poll_microsoft_login,
            // Custom Yggdrasil / UmeAuth server login
            login_custom_auth_server,
            register_custom_auth_server,
            // Background image
            save_background_image,
            get_background_image_data_url,
            // Instances & Settings
            list_instances,
            create_instance,
            update_instance,
            delete_instance,
            get_settings,
            save_settings,
            open_instance_folder,
            // Minecraft
            minecraft::list_mc_versions,
            minecraft::list_loader_versions,
            minecraft::launch_instance,
            minecraft::stop_instance,
            minecraft::get_instance_logs,
            // Optimizer
            optimizer::get_system_specs,
            optimizer::detect_java_installations,
            optimizer::install_adoptium_java,
            optimizer::generate_jvm_flags,
            optimizer::get_recommended_fps_mods,
            optimizer::optimize_system_prelaunch,
            // Modpacks, Modrinth & CurseForge
            modpack::import_modpack_file,
            modpack::search_modrinth,
            modpack::get_modrinth_versions,
            modpack::install_modrinth_modpack,
            modpack::install_modrinth_mod,
            modpack::install_modrinth_asset,
            modpack::search_curseforge,
            modpack::install_curseforge_mod,
            modpack::install_curseforge_asset,
            modpack::install_curseforge_modpack,
            modpack::install_fps_mod_pack,
            modpack::list_instance_mods,
            modpack::toggle_instance_mod,
            modpack::remove_instance_mod,
            modpack::list_instance_worlds,
            modpack::check_mod_updates,
            modpack::apply_mod_update,
            modpack::link_instance_modpack,
            modpack::check_modpack_update,
            modpack::update_instance_modpack_online,
            modpack::update_instance_modpack_from_file,
            modpack::check_server_mods,
        ])
        .run(tauri::generate_context!())
        .expect("error while running UmeLauncher");
}
