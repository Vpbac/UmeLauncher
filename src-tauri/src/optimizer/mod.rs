pub mod fps_mods;
pub mod hardware;
pub mod java;
pub mod jvm;
pub mod windows_tweaks;

use tauri::{AppHandle, State};

use crate::models::{
    JavaInstallation, JvmFlagsRequest, JvmFlagsResponse, ModLoader, PrelaunchOptimizationResult,
    RecommendedFpsMod, SystemSpecs,
};
use crate::AppState;

pub use hardware::{
    commit_available_mb, compute_max_allowed_memory_mb, compute_recommended_memory_mb_with_available,
    compute_safe_max_xmx_mb, compute_safe_max_xmx_mb_with_commit, top_memory_consumers_mb,
    MemoryBudget,
};
pub use java::{
    detect_java_installations_sync, install_adoptium_java_impl, probe_java_binary,
    recommended_java_major_for_mc,
};
pub use jvm::{build_jvm_flags, build_jvm_flags_for_java, resolve_hypercraft_agent_jar};
pub use windows_tweaks::{
    apply_smooth_game_runtime_tweaks, disable_process_eco_qos, elevate_process_priority,
    ensure_high_performance_gpu_for_java, optimize_system_prelaunch_sync,
    register_windows_high_perf_gpu, TimerResolutionGuard,
};

#[tauri::command]
pub async fn get_system_specs() -> Result<SystemSpecs, String> {
    tokio::task::spawn_blocking(hardware::get_system_specs_sync)
        .await
        .map_err(|e| format!("Failed to collect system specs: {}", e))
}

#[tauri::command]
pub async fn detect_java_installations(
    state: State<'_, AppState>,
) -> Result<Vec<JavaInstallation>, String> {
    let runtime_dir = state.storage.runtime_dir();
    tokio::task::spawn_blocking(move || java::detect_java_installations_sync(Some(&runtime_dir)))
        .await
        .map_err(|e| format!("Failed to detect Java installations: {}", e))
}

#[tauri::command]
pub async fn install_adoptium_java(
    app: AppHandle,
    state: State<'_, AppState>,
    major_version: u32,
) -> Result<JavaInstallation, String> {
    let runtime_dir = state.storage.runtime_dir();
    java::install_adoptium_java_impl(Some(&app), &state.http_client, &runtime_dir, major_version)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn generate_jvm_flags(request: JvmFlagsRequest) -> Result<JvmFlagsResponse, String> {
    Ok(jvm::build_jvm_flags(&request))
}

#[tauri::command]
pub async fn get_recommended_fps_mods(
    loader: ModLoader,
    mc_version: String,
) -> Result<Vec<RecommendedFpsMod>, String> {
    Ok(fps_mods::get_recommended_fps_mods_list(loader, &mc_version))
}

#[tauri::command]
pub async fn optimize_system_prelaunch(
    state: State<'_, AppState>,
    pid: Option<u32>,
) -> Result<PrelaunchOptimizationResult, String> {
    let cache_dir = state.storage.cache_dir();
    tokio::task::spawn_blocking(move || {
        windows_tweaks::optimize_system_prelaunch_sync(&cache_dir, pid)
    })
    .await
    .map_err(|e| format!("Failed to run pre-launch optimizer: {}", e))
}
