use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use chrono::Utc;
use uuid::Uuid;

use crate::models::{
    default_skin_providers, Account, AccountType, CreateInstanceRequest, GcProfile, Instance,
    LauncherSettings, UpdateInstanceRequest,
};

/// Generates a deterministic offline UUID v3 from `OfflinePlayer:<name>`.
pub fn offline_player_uuid(username: &str) -> String {
    let seed = format!("OfflinePlayer:{}", username);
    Uuid::new_v3(&Uuid::nil(), seed.as_bytes()).to_string()
}

pub struct Storage {
    base_dir: PathBuf,
    accounts: Mutex<Vec<Account>>,
    instances: Mutex<Vec<Instance>>,
    settings: Mutex<LauncherSettings>,
}

impl Storage {
    pub fn init() -> Result<Self> {
        let base_dir = dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("hypercraft-launcher");

        Self::init_in(base_dir)
    }

    pub fn init_in(base_dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&base_dir)
            .with_context(|| format!("Failed to create app data dir: {}", base_dir.display()))?;

        let default_instances_dir = base_dir.join("instances");
        fs::create_dir_all(&default_instances_dir).with_context(|| {
            format!(
                "Failed to create instances dir: {}",
                default_instances_dir.display()
            )
        })?;

        let accounts_path = base_dir.join("accounts.json");
        let instances_path = base_dir.join("instances.json");
        let settings_path = base_dir.join("settings.json");

        let accounts: Vec<Account> = Self::load_json(&accounts_path).unwrap_or_default();
        let instances: Vec<Instance> = Self::load_json(&instances_path).unwrap_or_default();
        let settings: LauncherSettings = Self::load_json(&settings_path).unwrap_or_else(|| {
            LauncherSettings {
                instances_dir: default_instances_dir.to_string_lossy().to_string(),
                java_path: None,
                default_min_memory_mb: 1024,
                default_max_memory_mb: 4096,
                default_gc_profile: GcProfile::G1LowLatency,
                enable_hypercraft_agent: true,
                enable_high_priority: true,
                enable_gamemode_tweaks: true,
                close_launcher_on_launch: false,
                concurrent_downloads: 8,
                active_account_id: accounts.first().map(|a| a.id.clone()),
                enable_multi_platform_skins: true,
                skin_providers: default_skin_providers(),
            }
        });

        let storage = Self {
            base_dir,
            accounts: Mutex::new(accounts),
            instances: Mutex::new(instances),
            settings: Mutex::new(settings),
        };

        // Ensure JSON files exist on disk on first launch
        if !settings_path.exists() {
            let s = storage.settings.lock().unwrap().clone();
            let _ = storage.save_json(&settings_path, &s);
        }

        Ok(storage)
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    pub fn cache_dir(&self) -> PathBuf {
        let dir = self.base_dir.join("cache");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    pub fn runtime_dir(&self) -> PathBuf {
        let dir = self.base_dir.join("runtimes");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    pub fn assets_dir(&self) -> PathBuf {
        let dir = self.base_dir.join("assets");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    pub fn libraries_dir(&self) -> PathBuf {
        let dir = self.base_dir.join("libraries");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    pub fn versions_dir(&self) -> PathBuf {
        let dir = self.base_dir.join("versions");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn accounts_path(&self) -> PathBuf {
        self.base_dir.join("accounts.json")
    }

    fn instances_path(&self) -> PathBuf {
        self.base_dir.join("instances.json")
    }

    fn settings_path(&self) -> PathBuf {
        self.base_dir.join("settings.json")
    }

    fn load_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
        let data = fs::read_to_string(path).ok()?;
        serde_json::from_str(&data).ok()
    }

    fn save_json<T: serde::Serialize>(&self, path: &Path, value: &T) -> Result<()> {
        let json = serde_json::to_string_pretty(value)?;
        fs::write(path, json)
            .with_context(|| format!("Failed to write JSON file: {}", path.display()))?;
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Accounts
    // ------------------------------------------------------------------------

    pub fn list_accounts(&self) -> Vec<Account> {
        self.accounts.lock().unwrap().clone()
    }

    pub fn get_account(&self, account_id: &str) -> Option<Account> {
        self.accounts
            .lock()
            .unwrap()
            .iter()
            .find(|a| a.id == account_id)
            .cloned()
    }

    pub fn create_offline_account(&self, username: &str) -> Result<Account> {
        let trimmed = username.trim();
        if trimmed.is_empty() || trimmed.len() > 16 {
            anyhow::bail!("Username must be between 1 and 16 characters");
        }
        if !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            anyhow::bail!("Username may only contain letters, numbers, and underscores");
        }

        let mut accounts = self.accounts.lock().unwrap();
        if accounts
            .iter()
            .any(|a| a.username.eq_ignore_ascii_case(trimmed))
        {
            anyhow::bail!("An account with username '{}' already exists", trimmed);
        }

        let account = Account {
            id: Uuid::new_v4().to_string(),
            username: trimmed.to_string(),
            uuid: offline_player_uuid(trimmed),
            account_type: AccountType::Offline,
            skin_url: None,
            skin_path: None,
            skin_model: Some("classic".to_string()),
            skin_source: None,
            skin_username_override: None,
            created_at: Utc::now().to_rfc3339(),
            last_used_at: None,
        };

        accounts.push(account.clone());
        self.save_json(&self.accounts_path(), &*accounts)?;
        drop(accounts);

        // Auto-select if no active account is set
        let mut settings = self.settings.lock().unwrap();
        if settings.active_account_id.is_none() {
            settings.active_account_id = Some(account.id.clone());
            self.save_json(&self.settings_path(), &*settings)?;
        }

        Ok(account)
    }

    pub fn delete_account(&self, account_id: &str) -> Result<()> {
        let mut accounts = self.accounts.lock().unwrap();
        let before = accounts.len();
        accounts.retain(|a| a.id != account_id);
        if accounts.len() == before {
            anyhow::bail!("Account not found: {}", account_id);
        }
        self.save_json(&self.accounts_path(), &*accounts)?;
        let fallback_id = accounts.first().map(|a| a.id.clone());
        drop(accounts);

        let mut settings = self.settings.lock().unwrap();
        if settings.active_account_id.as_deref() == Some(account_id) {
            settings.active_account_id = fallback_id;
            self.save_json(&self.settings_path(), &*settings)?;
        }

        Ok(())
    }

    pub fn set_active_account(&self, account_id: Option<String>) -> Result<LauncherSettings> {
        if let Some(ref id) = account_id {
            let exists = self.accounts.lock().unwrap().iter().any(|a| a.id == *id);
            if !exists {
                anyhow::bail!("Account not found: {}", id);
            }
        }
        let mut settings = self.settings.lock().unwrap();
        settings.active_account_id = account_id;
        self.save_json(&self.settings_path(), &*settings)?;
        Ok(settings.clone())
    }

    pub fn set_account_skin(
        &self,
        account_id: &str,
        skin_path: Option<String>,
        skin_model: Option<String>,
        skin_source: Option<String>,
        skin_username_override: Option<String>,
    ) -> Result<Account> {
        let mut accounts = self.accounts.lock().unwrap();
        let acc = accounts
            .iter_mut()
            .find(|a| a.id == account_id)
            .with_context(|| format!("Account not found: {}", account_id))?;

        let cleaned_path = skin_path
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty());

        if let Some(ref p) = cleaned_path {
            if !Path::new(p).is_file() {
                anyhow::bail!("Skin PNG file not found: {}", p);
            }
        }

        acc.skin_path = cleaned_path;
        acc.skin_model = Some(
            skin_model
                .as_deref()
                .map(|m| if m.eq_ignore_ascii_case("slim") { "slim" } else { "classic" })
                .unwrap_or("classic")
                .to_string(),
        );
        acc.skin_source = skin_source
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        acc.skin_username_override = skin_username_override
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty());

        let updated = acc.clone();
        self.save_json(&self.accounts_path(), &*accounts)?;
        Ok(updated)
    }

    // ------------------------------------------------------------------------
    // Instances
    // ------------------------------------------------------------------------

    pub fn list_instances(&self) -> Vec<Instance> {
        self.instances.lock().unwrap().clone()
    }

    pub fn get_instance(&self, instance_id: &str) -> Option<Instance> {
        self.instances
            .lock()
            .unwrap()
            .iter()
            .find(|i| i.id == instance_id)
            .cloned()
    }

    pub fn create_instance(&self, req: CreateInstanceRequest) -> Result<Instance> {
        let name = req.name.trim().to_string();
        if name.is_empty() {
            anyhow::bail!("Instance name cannot be empty");
        }

        let settings = self.settings.lock().unwrap().clone();
        let id = Uuid::new_v4().to_string();
        let safe_slug: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let folder_name = format!("{}-{}", safe_slug, &id[..8]);
        let game_dir = PathBuf::from(&settings.instances_dir).join(folder_name);

        fs::create_dir_all(game_dir.join("mods"))
            .with_context(|| format!("Failed to create instance dir: {}", game_dir.display()))?;

        let instance = Instance {
            id,
            name,
            mc_version: req.mc_version,
            loader: req.loader,
            loader_version: req.loader_version,
            icon_path: None,
            game_dir: game_dir.to_string_lossy().to_string(),
            java_path: None,
            min_memory_mb: None,
            max_memory_mb: req.max_memory_mb,
            jvm_args: Vec::new(),
            gc_profile: req.gc_profile.unwrap_or(settings.default_gc_profile),
            use_hypercraft_agent: req
                .use_hypercraft_agent
                .unwrap_or(settings.enable_hypercraft_agent),
            resolution_width: None,
            resolution_height: None,
            fullscreen: false,
            modpack_source: None,
            modpack_version: None,
            play_time_seconds: 0,
            created_at: Utc::now().to_rfc3339(),
            last_played_at: None,
        };

        let mut instances = self.instances.lock().unwrap();
        instances.push(instance.clone());
        self.save_json(&self.instances_path(), &*instances)?;

        Ok(instance)
    }

    pub fn add_instance(&self, instance: Instance) -> Result<Instance> {
        let mut instances = self.instances.lock().unwrap();
        instances.push(instance.clone());
        self.save_json(&self.instances_path(), &*instances)?;
        Ok(instance)
    }

    pub fn update_instance(&self, req: UpdateInstanceRequest) -> Result<Instance> {
        let mut instances = self.instances.lock().unwrap();
        let inst = instances
            .iter_mut()
            .find(|i| i.id == req.id)
            .with_context(|| format!("Instance not found: {}", req.id))?;

        if let Some(name) = req.name {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                inst.name = trimmed.to_string();
            }
        }
        if let Some(mc_version) = req.mc_version {
            inst.mc_version = mc_version;
        }
        if let Some(loader) = req.loader {
            inst.loader = loader;
        }
        if let Some(loader_version) = req.loader_version {
            inst.loader_version = loader_version;
        }
        if let Some(icon_path) = req.icon_path {
            inst.icon_path = icon_path;
        }
        if let Some(java_path) = req.java_path {
            inst.java_path = java_path;
        }
        if let Some(min_memory_mb) = req.min_memory_mb {
            inst.min_memory_mb = min_memory_mb;
        }
        if let Some(max_memory_mb) = req.max_memory_mb {
            inst.max_memory_mb = max_memory_mb;
        }
        if let Some(jvm_args) = req.jvm_args {
            inst.jvm_args = jvm_args;
        }
        if let Some(gc_profile) = req.gc_profile {
            inst.gc_profile = gc_profile;
        }
        if let Some(use_agent) = req.use_hypercraft_agent {
            inst.use_hypercraft_agent = use_agent;
        }
        if let Some(resolution_width) = req.resolution_width {
            inst.resolution_width = resolution_width;
        }
        if let Some(resolution_height) = req.resolution_height {
            inst.resolution_height = resolution_height;
        }
        if let Some(fullscreen) = req.fullscreen {
            inst.fullscreen = fullscreen;
        }

        let updated = inst.clone();
        self.save_json(&self.instances_path(), &*instances)?;
        Ok(updated)
    }

    pub fn delete_instance(&self, instance_id: &str) -> Result<()> {
        let mut instances = self.instances.lock().unwrap();
        let idx = instances
            .iter()
            .position(|i| i.id == instance_id)
            .with_context(|| format!("Instance not found: {}", instance_id))?;

        let removed = instances.remove(idx);
        self.save_json(&self.instances_path(), &*instances)?;

        let game_dir = PathBuf::from(&removed.game_dir);
        if game_dir.exists() {
            let _ = fs::remove_dir_all(&game_dir);
        }

        Ok(())
    }

    // ------------------------------------------------------------------------
    // Settings
    // ------------------------------------------------------------------------

    pub fn get_settings(&self) -> LauncherSettings {
        self.settings.lock().unwrap().clone()
    }

    pub fn save_settings(&self, new_settings: LauncherSettings) -> Result<LauncherSettings> {
        let instances_dir = PathBuf::from(&new_settings.instances_dir);
        if !instances_dir.exists() {
            fs::create_dir_all(&instances_dir).with_context(|| {
                format!(
                    "Failed to create instances directory: {}",
                    instances_dir.display()
                )
            })?;
        }
        let mut settings = self.settings.lock().unwrap();
        *settings = new_settings.clone();
        self.save_json(&self.settings_path(), &*settings)?;
        Ok(new_settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ModLoader;

    #[test]
    fn test_update_instance_clears_explicit_null_and_preserves_omitted() {
        let temp_dir =
            std::env::temp_dir().join(format!("hypercraft-storage-test-{}", Uuid::new_v4()));
        let storage = Storage::init_in(temp_dir.clone()).expect("init temp storage");

        let created = storage
            .create_instance(CreateInstanceRequest {
                name: "Test Pack".to_string(),
                mc_version: "1.21.4".to_string(),
                loader: ModLoader::Fabric,
                loader_version: Some("0.16.10".to_string()),
                max_memory_mb: Some(4096),
                gc_profile: Some(GcProfile::G1LowLatency),
                use_hypercraft_agent: Some(true),
            })
            .expect("create instance");

        // Step 1: Set resolution and javaPath via JSON
        let set_req: UpdateInstanceRequest = serde_json::from_value(serde_json::json!({
            "id": created.id,
            "resolutionWidth": 1280,
            "resolutionHeight": 720,
            "javaPath": "C:\\Program Files\\Java\\jdk-21\\bin\\java.exe"
        }))
        .expect("deserialize set request");

        let updated = storage.update_instance(set_req).expect("set fields");
        assert_eq!(updated.resolution_width, Some(1280));
        assert_eq!(updated.resolution_height, Some(720));
        assert_eq!(
            updated.java_path.as_deref(),
            Some("C:\\Program Files\\Java\\jdk-21\\bin\\java.exe")
        );
        assert_eq!(updated.max_memory_mb, Some(4096));

        // Step 2: Explicitly clear resolutionWidth, resolutionHeight, and javaPath with JSON null,
        // while omitting maxMemoryMb and loaderVersion (which must be preserved).
        let clear_req: UpdateInstanceRequest = serde_json::from_value(serde_json::json!({
            "id": created.id,
            "resolutionWidth": null,
            "resolutionHeight": null,
            "javaPath": null
        }))
        .expect("deserialize clear request");

        let cleared = storage.update_instance(clear_req).expect("clear fields");
        assert_eq!(cleared.resolution_width, None);
        assert_eq!(cleared.resolution_height, None);
        assert_eq!(cleared.java_path, None);
        assert_eq!(cleared.max_memory_mb, Some(4096));
        assert_eq!(cleared.loader_version.as_deref(), Some("0.16.10"));

        // Verify persisted state on reload
        let reloaded = Storage::init_in(temp_dir.clone()).expect("reload storage");
        let inst = reloaded
            .get_instance(&created.id)
            .expect("instance persisted");
        assert_eq!(inst.resolution_width, None);
        assert_eq!(inst.resolution_height, None);
        assert_eq!(inst.java_path, None);
        assert_eq!(inst.max_memory_mb, Some(4096));

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
