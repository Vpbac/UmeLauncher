use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModLoader {
    Vanilla,
    Fabric,
    Forge,
    NeoForge,
    Quilt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountType {
    Offline,
    Microsoft,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GcProfile {
    Aikar,
    Zgc,
    Shenandoah,
    G1LowLatency,
    Custom,
}

impl Default for GcProfile {
    fn default() -> Self {
        Self::G1LowLatency
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModpackFormat {
    Modrinth,
    CurseForge,
    SkLauncher,
    MultiMc,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub username: String,
    pub uuid: String,
    pub account_type: AccountType,
    pub skin_url: Option<String>,
    #[serde(default)]
    pub skin_path: Option<String>,
    #[serde(default)]
    pub skin_model: Option<String>,
    #[serde(default)]
    pub skin_source: Option<String>,
    #[serde(default)]
    pub skin_username_override: Option<String>,
    #[serde(default)]
    pub cape_path: Option<String>,
    #[serde(default)]
    pub cape_source: Option<String>,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub xuid: Option<String>,
    #[serde(default)]
    pub auth_server_url: Option<String>,
    #[serde(default)]
    pub client_token: Option<String>,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrosoftDeviceCode {
    pub flow_id: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedSkin {
    pub username: String,
    pub found: bool,
    pub source: Option<String>,
    pub model: String,
    pub skin_data_url: Option<String>,
    pub saved_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    pub loader: ModLoader,
    pub loader_version: Option<String>,
    pub icon_path: Option<String>,
    pub game_dir: String,
    pub java_path: Option<String>,
    pub min_memory_mb: Option<u32>,
    pub max_memory_mb: Option<u32>,
    pub jvm_args: Vec<String>,
    pub gc_profile: GcProfile,
    pub use_hypercraft_agent: bool,
    pub resolution_width: Option<u32>,
    pub resolution_height: Option<u32>,
    pub fullscreen: bool,
    pub modpack_source: Option<String>,
    pub modpack_version: Option<String>,
    #[serde(default)]
    pub modpack_platform: Option<String>,
    #[serde(default)]
    pub modpack_project_id: Option<String>,
    #[serde(default)]
    pub modpack_file_id: Option<String>,
    pub play_time_seconds: u64,
    pub created_at: String,
    pub last_played_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateInstanceRequest {
    pub name: String,
    pub mc_version: String,
    pub loader: ModLoader,
    pub loader_version: Option<String>,
    pub max_memory_mb: Option<u32>,
    pub gc_profile: Option<GcProfile>,
    pub use_hypercraft_agent: Option<bool>,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::deserialize(deserializer)?))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstanceRequest {
    pub id: String,
    pub name: Option<String>,
    pub mc_version: Option<String>,
    pub loader: Option<ModLoader>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub loader_version: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub icon_path: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub java_path: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub min_memory_mb: Option<Option<u32>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub max_memory_mb: Option<Option<u32>>,
    pub jvm_args: Option<Vec<String>>,
    pub gc_profile: Option<GcProfile>,
    pub use_hypercraft_agent: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub resolution_width: Option<Option<u32>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub resolution_height: Option<Option<u32>>,
    pub fullscreen: Option<bool>,
}

fn default_true() -> bool {
    true
}

pub fn default_skin_providers() -> Vec<String> {
    vec![
        "mojang".to_string(),
        "elyby".to_string(),
        "littleskin".to_string(),
        "tlauncher".to_string(),
    ]
}

/// Public Discord Application ID owned by UmeLauncher. Used when the user has not configured
/// their own application, so Rich Presence works out of the box.
pub const DEFAULT_DISCORD_CLIENT_ID: &str = "1581740882393047211";

fn default_discord_client_id() -> Option<String> {
    Some(DEFAULT_DISCORD_CLIENT_ID.to_string())
}

fn default_language() -> String {
    "vi".to_string()
}

fn default_background_opacity() -> u32 {
    70
}

fn default_background_brightness() -> u32 {
    100
}

fn default_background_blur() -> u32 {
    0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherSettings {
    pub instances_dir: String,
    pub java_path: Option<String>,
    pub default_min_memory_mb: u32,
    pub default_max_memory_mb: u32,
    pub default_gc_profile: GcProfile,
    pub enable_hypercraft_agent: bool,
    pub enable_high_priority: bool,
    pub enable_gamemode_tweaks: bool,
    pub close_launcher_on_launch: bool,
    pub concurrent_downloads: u32,
    pub active_account_id: Option<String>,
    #[serde(default = "default_true")]
    pub enable_multi_platform_skins: bool,
    #[serde(default = "default_skin_providers")]
    pub skin_providers: Vec<String>,
    #[serde(default = "default_true")]
    pub enable_discord_rpc: bool,
    #[serde(default = "default_discord_client_id")]
    pub discord_client_id: Option<String>,
    #[serde(default)]
    pub curseforge_api_key: Option<String>,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub background_image_path: Option<String>,
    #[serde(default = "default_background_opacity")]
    pub background_opacity: u32,
    #[serde(default = "default_background_brightness")]
    pub background_brightness: u32,
    #[serde(default = "default_background_blur")]
    pub background_blur: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McVersionInfo {
    pub id: String,
    pub version_type: String,
    pub release_time: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderVersionInfo {
    pub version: String,
    pub stable: bool,
    pub mc_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResult {
    pub instance_id: String,
    pub pid: u32,
    pub command_preview: String,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub timestamp: String,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSpecs {
    pub os_name: String,
    pub os_version: String,
    pub cpu_brand: String,
    pub cpu_cores: usize,
    pub cpu_threads: usize,
    pub total_memory_mb: u64,
    pub available_memory_mb: u64,
    pub recommended_mc_memory_mb: u32,
    pub recommended_gc_profile: GcProfile,
    /// Hard ceiling for the per-instance `-Xmx` slider (never more than half of physical RAM).
    pub max_safe_memory_mb: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaInstallation {
    pub path: String,
    pub version: String,
    pub major_version: u32,
    pub vendor: String,
    pub arch: String,
    pub is_64bit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JvmFlagsRequest {
    pub min_memory_mb: u32,
    pub max_memory_mb: u32,
    pub gc_profile: GcProfile,
    pub cpu_threads: Option<usize>,
    pub use_hypercraft_agent: bool,
    pub agent_jar_path: Option<String>,
    pub extra_args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JvmFlagsResponse {
    pub flags: Vec<String>,
    pub gc_profile: GcProfile,
    pub explanation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendedFpsMod {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub loaders: Vec<ModLoader>,
    pub required: bool,
    pub fps_impact: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrelaunchOptimizationResult {
    pub applied_tweaks: Vec<String>,
    pub freed_memory_mb: Option<u64>,
    pub priority_set: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackImportResult {
    pub instance: Instance,
    pub format: ModpackFormat,
    pub mods_installed: usize,
    pub overrides_copied: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthSearchResult {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub follows: u64,
    pub categories: Vec<String>,
    pub versions: Vec<String>,
    pub project_type: String,
    pub date_modified: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthSearchResponse {
    pub hits: Vec<ModrinthSearchResult>,
    pub offset: u32,
    pub limit: u32,
    pub total_hits: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthFile {
    pub url: String,
    pub filename: String,
    pub primary: bool,
    pub size: u64,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthVersion {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub version_number: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub version_type: String,
    pub files: Vec<ModrinthFile>,
    pub date_published: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledMod {
    pub filename: String,
    pub name: String,
    pub enabled: bool,
    pub size_bytes: u64,
    pub path: String,
    pub mod_id: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdateInfo {
    pub filename: String,
    pub name: String,
    pub project_id: String,
    pub current_version: String,
    pub latest_version: String,
    pub new_filename: String,
    pub download_urls: Vec<String>,
    pub sha1: Option<String>,
    pub source: String,
    pub version_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdateCheckResult {
    pub updates: Vec<ModUpdateInfo>,
    pub checked: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackVersionOption {
    pub version_id: String,
    pub version_name: String,
    pub file_name: Option<String>,
    pub mc_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub published_at: Option<String>,
    pub release_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackUpdateCheckResult {
    pub linked: bool,
    pub platform: Option<String>,
    pub project_id: Option<String>,
    pub modpack_name: Option<String>,
    pub current_version: Option<String>,
    pub current_file_id: Option<String>,
    pub latest_version: Option<String>,
    pub latest_file_id: Option<String>,
    pub has_update: bool,
    pub available_versions: Vec<ModpackVersionOption>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackUpdateApplyResult {
    pub instance: Instance,
    pub mods_installed: usize,
    pub mods_failed: usize,
    pub overrides_applied: usize,
    pub backup_path: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerModDiff {
    pub mod_id: String,
    pub server_version: String,
    pub client_version: Option<String>,
    pub client_filename: Option<String>,
    pub disabled_filename: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerModCheckResult {
    pub server_address: String,
    pub server_version: Option<String>,
    pub motd: Option<String>,
    pub players_online: Option<u64>,
    pub players_max: Option<u64>,
    pub server_mod_count: usize,
    pub client_mod_count: usize,
    pub server_exposes_mods: bool,
    pub ready_to_join: bool,
    pub missing_mods: Vec<ServerModDiff>,
    pub version_mismatches: Vec<ServerModDiff>,
    #[serde(default)]
    pub server_only_mods: Vec<ServerModDiff>,
    #[serde(default)]
    pub client_only_mods: Vec<String>,
    pub note: Option<String>,
}

