pub mod downloader;
pub mod forge;
pub mod launcher;
pub mod manifest;
pub mod versions;

use tauri::{AppHandle, State};

use crate::models::{LaunchResult, LoaderVersionInfo, LogEntry, McVersionInfo, ModLoader};
use crate::AppState;

#[tauri::command]
pub async fn list_mc_versions(
    state: State<'_, AppState>,
    include_snapshots: Option<bool>,
) -> Result<Vec<McVersionInfo>, String> {
    let cache_dir = state.storage.cache_dir();
    versions::list_mc_versions_impl(
        &state.http_client,
        &cache_dir,
        include_snapshots.unwrap_or(false),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_loader_versions(
    state: State<'_, AppState>,
    loader: ModLoader,
    mc_version: String,
) -> Result<Vec<LoaderVersionInfo>, String> {
    versions::list_loader_versions_impl(&state.http_client, loader, &mc_version)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn launch_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    account_id: Option<String>,
) -> Result<LaunchResult, String> {
    launcher::launch_instance_impl(Some(app), &state, &instance_id, account_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_instance(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<(), String> {
    launcher::stop_instance_impl(&state, &instance_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_instance_logs(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<LogEntry>, String> {
    let logs = state.instance_logs.lock().await;
    Ok(logs.get(&instance_id).cloned().unwrap_or_default())
}
