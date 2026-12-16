use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use chrono::Utc;
use uuid::Uuid;

use crate::models::{
    default_skin_providers, Account, AccountType, CreateInstanceRequest, GcProfile, Instance,
    LauncherSettings, UpdateInstanceRequest, DEFAULT_DISCORD_CLIENT_ID,
};

/// RFC 1321 MD5 digest (zero external dependencies).
fn md5_digest(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];

    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0): (u32, u32, u32, u32) =
        (0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476);

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

/// Generates a deterministic offline UUID v3 matching Java's
/// `UUID.nameUUIDFromBytes(("OfflinePlayer:" + username).getBytes(UTF_8))`.
pub fn offline_player_uuid(username: &str) -> String {
    let seed = format!("OfflinePlayer:{}", username);
    let mut digest = md5_digest(seed.as_bytes());
    digest[6] = (digest[6] & 0x0f) | 0x30; // version 3
    digest[8] = (digest[8] & 0x3f) | 0x80; // RFC 4122 variant
    Uuid::from_bytes(digest).to_string()
}

pub struct Storage {
    base_dir: PathBuf,
    accounts: Mutex<Vec<Account>>,
    instances: Mutex<Vec<Instance>>,
    settings: Mutex<LauncherSettings>,
}

impl Storage {
    pub fn init() -> Result<Self> {
        let data_root = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
        let base_dir = data_root.join("UmeLauncher");
        let legacy_dir = data_root.join("hypercraft-launcher");

        // Seamlessly migrate legacy `%APPDATA%\hypercraft-launcher` -> `%APPDATA%\UmeLauncher` once
        if !base_dir.exists() && legacy_dir.exists() {
            if fs::rename(&legacy_dir, &base_dir).is_ok() {
                let old_str = legacy_dir.to_string_lossy().to_string();
                let new_str = base_dir.to_string_lossy().to_string();
                let old_escaped = old_str.replace('\\', "\\\\");
                let new_escaped = new_str.replace('\\', "\\\\");
                for name in ["accounts.json", "instances.json", "settings.json"] {
                    let p = base_dir.join(name);
                    if let Ok(raw) = fs::read_to_string(&p) {
                        let updated = raw
                            .replace(&old_escaped, &new_escaped)
                            .replace(&old_str, &new_str);
                        if updated != raw {
                            let _ = fs::write(&p, updated);
                        }
                    }
                }
            }
        }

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

        let mut accounts: Vec<Account> = Self::load_json(&accounts_path).unwrap_or_default();
        let mut accounts_migrated = false;
        for acc in &mut accounts {
            if acc.account_type == AccountType::Offline {
                let expected_uuid = offline_player_uuid(&acc.username);
                if acc.uuid != expected_uuid {
                    acc.uuid = expected_uuid;
                    accounts_migrated = true;
                }
            }
        }
        let instances: Vec<Instance> = Self::load_json(&instances_path).unwrap_or_default();
        let mut settings: LauncherSettings = Self::load_json(&settings_path).unwrap_or_else(|| {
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
                enable_discord_rpc: true,
                discord_client_id: Some(DEFAULT_DISCORD_CLIENT_ID.to_string()),
                curseforge_api_key: None,
                language: "vi".to_string(),
                background_image_path: None,
                background_opacity: 70,
                background_brightness: 100,
                background_blur: 0,
            }
        });

        // Older settings files stored no client ID (or an explicit null). Fill in the bundled
        // UmeLauncher application ID so Rich Presence works without manual setup.
        let mut settings_migrated = false;
        if settings
            .discord_client_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .is_none()
        {
            settings.discord_client_id = Some(DEFAULT_DISCORD_CLIENT_ID.to_string());
            settings_migrated = true;
        }

        let storage = Self {
            base_dir,
            accounts: Mutex::new(accounts),
            instances: Mutex::new(instances),
            settings: Mutex::new(settings),
        };

        // Persist migrated offline account UUIDs if any were updated
        if accounts_migrated {
            let a = storage.accounts.lock().unwrap().clone();
            let _ = storage.save_json(&accounts_path, &a);
        }

        // Ensure JSON files exist on disk on first launch, and persist new default settings.
        if settings_migrated || !settings_path.exists() {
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
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("data.json");
        let tmp_path = path.with_file_name(format!(
            "{}.tmp.{}",
            file_name,
            Uuid::new_v4().simple()
        ));
        fs::write(&tmp_path, json.as_bytes())
            .with_context(|| format!("Failed to write temp JSON file: {}", tmp_path.display()))?;
        if let Err(rename_err) = fs::rename(&tmp_path, path) {
            // Windows fallback if destination is transiently locked: direct write then remove temp
            let write_res = fs::write(path, json.as_bytes());
            let _ = fs::remove_file(&tmp_path);
            write_res.with_context(|| {
                format!(
                    "Failed to save JSON file {} (rename: {})",
                    path.display(),
                    rename_err
                )
            })?;
        }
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
            cape_path: None,
            cape_source: None,
            access_token: None,
            refresh_token: None,
            expires_at: None,
            xuid: None,
            auth_server_url: None,
            client_token: None,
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

    /// Creates or refreshes a Microsoft (premium) account after the OAuth/Xbox/Minecraft chain
    /// succeeds. Local custom skin & cape selections are preserved across re-logins.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_microsoft_account(
        &self,
        username: &str,
        uuid: &str,
        skin_url: Option<String>,
        access_token: String,
        refresh_token: Option<String>,
        expires_at: i64,
        xuid: Option<String>,
    ) -> Result<Account> {
        let mut accounts = self.accounts.lock().unwrap();
        let normalized_uuid = uuid.replace('-', "").to_ascii_lowercase();
        let existing_idx = accounts.iter().position(|a| {
            a.account_type == AccountType::Microsoft
                && a.uuid.replace('-', "").eq_ignore_ascii_case(&normalized_uuid)
        });

        let account = if let Some(idx) = existing_idx {
            let acc = &mut accounts[idx];
            acc.username = username.to_string();
            acc.uuid = uuid.to_string();
            acc.skin_url = skin_url;
            acc.access_token = Some(access_token);
            if refresh_token.is_some() {
                acc.refresh_token = refresh_token;
            }
            acc.expires_at = Some(expires_at);
            acc.xuid = xuid;
            acc.clone()
        } else {
            let acc = Account {
                id: Uuid::new_v4().to_string(),
                username: username.to_string(),
                uuid: uuid.to_string(),
                account_type: AccountType::Microsoft,
                skin_url,
                skin_path: None,
                skin_model: Some("classic".to_string()),
                skin_source: None,
                skin_username_override: None,
                cape_path: None,
                cape_source: None,
                access_token: Some(access_token),
                refresh_token,
                expires_at: Some(expires_at),
                xuid,
                auth_server_url: None,
                client_token: None,
                created_at: Utc::now().to_rfc3339(),
                last_used_at: None,
            };
            accounts.push(acc.clone());
            acc
        };

        self.save_json(&self.accounts_path(), &*accounts)?;
        Ok(account)
    }

    pub fn update_account_tokens(
        &self,
        account_id: &str,
        access_token: String,
        refresh_token: Option<String>,
        expires_at: i64,
    ) -> Result<Account> {
        let mut accounts = self.accounts.lock().unwrap();
        let acc = accounts
            .iter_mut()
            .find(|a| a.id == account_id)
            .with_context(|| format!("Account not found: {}", account_id))?;
        acc.access_token = Some(access_token);
        if refresh_token.is_some() {
            acc.refresh_token = refresh_token;
        }
        acc.expires_at = Some(expires_at);
        let updated = acc.clone();
        self.save_json(&self.accounts_path(), &*accounts)?;
        Ok(updated)
    }

    pub fn upsert_custom_server_account(
        &self,
        username: &str,
        uuid: &str,
        auth_server_url: &str,
        access_token: String,
        client_token: String,
    ) -> Result<Account> {
        let mut accounts = self.accounts.lock().unwrap();
        let norm_url = auth_server_url.trim().trim_end_matches('/').to_string();
        let existing_idx = accounts.iter().position(|a| {
            a.account_type == AccountType::Custom
                && a.username.eq_ignore_ascii_case(username)
                && a.auth_server_url
                    .as_deref()
                    .map(|u| u.trim_end_matches('/').eq_ignore_ascii_case(&norm_url))
                    .unwrap_or(false)
        });

        let account = if let Some(idx) = existing_idx {
            let acc = &mut accounts[idx];
            acc.username = username.to_string();
            acc.uuid = uuid.to_string();
            acc.access_token = Some(access_token);
            acc.client_token = Some(client_token);
            acc.auth_server_url = Some(norm_url);
            acc.clone()
        } else {
            let acc = Account {
                id: Uuid::new_v4().to_string(),
                username: username.to_string(),
                uuid: uuid.to_string(),
                account_type: AccountType::Custom,
                skin_url: None,
                skin_path: None,
                skin_model: Some("classic".to_string()),
                skin_source: None,
                skin_username_override: None,
                cape_path: None,
                cape_source: None,
                access_token: Some(access_token),
                refresh_token: None,
                expires_at: None,
                xuid: None,
                auth_server_url: Some(norm_url),
                client_token: Some(client_token),
                created_at: Utc::now().to_rfc3339(),
                last_used_at: None,
            };
            accounts.push(acc.clone());
            acc
        };

        self.save_json(&self.accounts_path(), &*accounts)?;
        Ok(account)
    }

    /// Updates only the skin model for an account whose skin texture is managed remotely
    /// (Microsoft premium profile), without touching the local skin path/source.
    pub fn set_account_skin_model_only(&self, account_id: &str, skin_model: &Option<String>) -> Result<()> {
        let mut accounts = self.accounts.lock().unwrap();
        let acc = accounts
            .iter_mut()
            .find(|a| a.id == account_id)
            .with_context(|| format!("Account not found: {}", account_id))?;
        acc.skin_model = skin_model.clone();
        self.save_json(&self.accounts_path(), &*accounts)?;
        Ok(())
    }

    pub fn set_account_cape(
        &self,
        account_id: &str,
        cape_path: Option<String>,
        cape_source: Option<String>,
    ) -> Result<Account> {
        let mut accounts = self.accounts.lock().unwrap();
        let acc = accounts
            .iter_mut()
            .find(|a| a.id == account_id)
            .with_context(|| format!("Account not found: {}", account_id))?;

        let cleaned_path = cape_path
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty());
        if let Some(ref p) = cleaned_path {
            if !Path::new(p).is_file() {
                anyhow::bail!("Cape PNG file not found: {}", p);
            }
        }

        acc.cape_path = cleaned_path;
        acc.cape_source = cape_source
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let updated = acc.clone();
        self.save_json(&self.accounts_path(), &*accounts)?;
        Ok(updated)
    }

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
            modpack_platform: None,
            modpack_project_id: None,
            modpack_file_id: None,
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

    pub fn update_instance_modpack_metadata(
        &self,
        instance_id: &str,
        mc_version: Option<String>,
        loader: Option<crate::models::ModLoader>,
        loader_version: Option<Option<String>>,
        modpack_source: Option<String>,
        modpack_version: Option<String>,
        modpack_platform: Option<String>,
        modpack_project_id: Option<String>,
        modpack_file_id: Option<String>,
    ) -> Result<Instance> {
        let mut instances = self.instances.lock().unwrap();
        let inst = instances
            .iter_mut()
            .find(|i| i.id == instance_id)
            .with_context(|| format!("Instance not found: {}", instance_id))?;

        if let Some(mc) = mc_version {
            inst.mc_version = mc;
        }
        if let Some(ld) = loader {
            inst.loader = ld;
        }
        if let Some(lv) = loader_version {
            inst.loader_version = lv;
        }
        if let Some(src) = modpack_source {
            inst.modpack_source = Some(src);
        }
        if let Some(ver) = modpack_version {
            inst.modpack_version = Some(ver);
        }
        if let Some(plat) = modpack_platform {
            inst.modpack_platform = Some(plat);
        }
        if let Some(pid) = modpack_project_id {
            inst.modpack_project_id = Some(pid);
        }
        if let Some(fid) = modpack_file_id {
            inst.modpack_file_id = Some(fid);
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

    #[test]
    fn test_offline_player_uuid_matches_minecraft_java() {
        assert_eq!(
            offline_player_uuid("FBK72"),
            "a819a576-c730-3883-9105-ccd98c6da922"
        );
        assert_eq!(
            offline_player_uuid("Notch"),
            "b50ad385-829d-3141-a216-7e7d7539ba7f"
        );
    }

    #[test]
    fn test_storage_migrates_legacy_offline_account_uuid() {
        let temp_dir =
            std::env::temp_dir().join(format!("hypercraft-uuid-migrate-{}", Uuid::new_v4()));
        fs::create_dir_all(&temp_dir).expect("create temp dir");

        let legacy_accounts = serde_json::json!([
            {
                "id": "acc-1",
                "username": "FBK72",
                "uuid": "cd5936b7-db22-3add-a0ca-4b30a8b719ee",
                "accountType": "offline",
                "skinUrl": null,
                "createdAt": "2026-12-13T00:00:00Z",
                "lastUsedAt": null
            }
        ]);
        fs::write(
            temp_dir.join("accounts.json"),
            serde_json::to_string_pretty(&legacy_accounts).unwrap(),
        )
        .expect("write legacy accounts.json");

        let storage = Storage::init_in(temp_dir.clone()).expect("init storage");
        let migrated = storage.get_account("acc-1").expect("account exists");
        assert_eq!(migrated.uuid, "a819a576-c730-3883-9105-ccd98c6da922");

        // Verify persisted on disk
        let disk: Vec<Account> =
            serde_json::from_str(&fs::read_to_string(temp_dir.join("accounts.json")).unwrap())
                .expect("parse accounts.json");
        assert_eq!(disk[0].uuid, "a819a576-c730-3883-9105-ccd98c6da922");

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
