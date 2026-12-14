use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;

/// Direct public URL of UmeLauncher's app logo (displayed as `large_image` in Discord RPC).
pub const UMELAUNCHER_LOGO_URL: &str =
    "https://raw.githubusercontent.com/Vpbac/UmeLauncher/main/src-tauri/icons/icon.png";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RpcActivity {
    Idle,
    Playing {
        instance_name: String,
        mc_version: String,
        loader: String,
    },
}

struct RpcInner {
    enabled: bool,
    client_id: Option<String>,
    activity: RpcActivity,
    start_timestamp: u64,
    #[cfg(windows)]
    pipe: Option<std::fs::File>,
    connected_client_id: Option<String>,
}

/// Zero-dependency Discord Rich Presence IPC client over Windows named pipes (`\\.\pipe\discord-ipc-0..9`).
pub struct DiscordRpcManager {
    inner: Arc<Mutex<RpcInner>>,
}

impl DiscordRpcManager {
    pub fn new(enabled: bool, client_id: Option<String>) -> Self {
        let env_client_id = std::env::var("UMELAUNCHER_DISCORD_CLIENT_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let effective_id = client_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or(env_client_id);

        let inner = Arc::new(Mutex::new(RpcInner {
            enabled,
            client_id: effective_id,
            activity: RpcActivity::Idle,
            start_timestamp: unix_now_secs(),
            #[cfg(windows)]
            pipe: None,
            connected_client_id: None,
        }));

        spawn_reconnect_worker(Arc::clone(&inner));

        Self { inner }
    }

    pub fn update_config(&self, enabled: bool, client_id: Option<String>) {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return,
        };

        let cleaned = client_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var("UMELAUNCHER_DISCORD_CLIENT_ID")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            });

        let id_changed = guard.client_id != cleaned;
        guard.enabled = enabled;
        guard.client_id = cleaned;

        if !enabled || guard.client_id.is_none() || id_changed {
            Self::disconnect_locked(&mut guard);
        }

        if guard.enabled && guard.client_id.is_some() {
            let _ = Self::sync_locked(&mut guard);
        }
    }

    pub fn set_idle(&self) {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        guard.activity = RpcActivity::Idle;
        guard.start_timestamp = unix_now_secs();
        if guard.enabled && guard.client_id.is_some() {
            let _ = Self::sync_locked(&mut guard);
        }
    }

    pub fn set_playing(&self, instance_name: String, mc_version: String, loader: String) {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        guard.activity = RpcActivity::Playing {
            instance_name,
            mc_version,
            loader,
        };
        guard.start_timestamp = unix_now_secs();
        if guard.enabled && guard.client_id.is_some() {
            let _ = Self::sync_locked(&mut guard);
        }
    }

    fn disconnect_locked(guard: &mut RpcInner) {
        #[cfg(windows)]
        {
            if let Some(mut pipe) = guard.pipe.take() {
                let clear = build_clear_activity_payload(std::process::id());
                let _ = write_ipc_frame(&mut pipe, 1, &clear);
            }
        }
        guard.connected_client_id = None;
    }

    #[cfg(windows)]
    fn sync_locked(guard: &mut RpcInner) -> Result<(), String> {
        let Some(client_id) = guard.client_id.clone() else {
            return Ok(());
        };

        if guard.pipe.is_none() || guard.connected_client_id.as_deref() != Some(client_id.as_str())
        {
            guard.pipe = None;
            guard.connected_client_id = None;

            let mut pipe = open_discord_pipe().ok_or_else(|| "Discord IPC pipe not found".to_string())?;
            let handshake = json!({
                "v": 1,
                "client_id": client_id,
            })
            .to_string();
            // Discord answers with a READY frame, but the IPC stream is ordered and the reply is
            // not required. Skipping the blocking read keeps updates from stalling if Discord
            // stops responding; failed writes are detected and retried by the worker thread.
            write_ipc_frame(&mut pipe, 0, &handshake)?;

            guard.pipe = Some(pipe);
            guard.connected_client_id = Some(client_id);
        }

        let payload = build_set_activity_payload(
            std::process::id(),
            &guard.activity,
            guard.start_timestamp,
        );

        if let Some(ref mut pipe) = guard.pipe {
            if write_ipc_frame(pipe, 1, &payload).is_err() {
                guard.pipe = None;
                guard.connected_client_id = None;
                return Err("Discord IPC write failed".to_string());
            }
        }

        Ok(())
    }

    #[cfg(not(windows))]
    fn sync_locked(_guard: &mut RpcInner) -> Result<(), String> {
        Ok(())
    }
}

/// Retries the Discord IPC connection every 15 seconds while Rich Presence is enabled. This
/// covers Discord being started after UmeLauncher (or restarted while the launcher is open)
/// without blocking any UI thread.
fn spawn_reconnect_worker(inner: Arc<Mutex<RpcInner>>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(15));
        let Ok(mut guard) = inner.lock() else {
            continue;
        };
        if !guard.enabled {
            continue;
        }
        let Some(client_id) = guard.client_id.clone() else {
            continue;
        };
        let connected = guard.pipe.is_some()
            && guard.connected_client_id.as_deref() == Some(client_id.as_str());
        if !connected {
            let _ = DiscordRpcManager::sync_locked(&mut guard);
        }
    });
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(windows)]
fn open_discord_pipe() -> Option<std::fs::File> {
    for idx in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{}", idx);
        if let Ok(file) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
        {
            return Some(file);
        }
    }
    None
}

pub fn encode_ipc_frame(opcode: u32, payload: &str) -> Vec<u8> {
    let bytes = payload.as_bytes();
    let mut frame = Vec::with_capacity(8 + bytes.len());
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    frame.extend_from_slice(bytes);
    frame
}

fn write_ipc_frame<W: Write>(writer: &mut W, opcode: u32, payload: &str) -> Result<(), String> {
    let frame = encode_ipc_frame(opcode, payload);
    writer
        .write_all(&frame)
        .and_then(|_| writer.flush())
        .map_err(|e| e.to_string())
}

pub fn build_set_activity_payload(pid: u32, activity: &RpcActivity, start_ts: u64) -> String {
    let (details, state) = match activity {
        RpcActivity::Idle => (
            "Using UmeLauncher".to_string(),
            "Browsing Instances".to_string(),
        ),
        RpcActivity::Playing {
            instance_name,
            mc_version,
            loader,
        } => (
            format!("Playing {}", instance_name),
            format!("Minecraft {} ({}) • UmeLauncher", mc_version, loader),
        ),
    };

    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": {
                "details": details,
                "state": state,
                "timestamps": {
                    "start": start_ts
                },
                "assets": {
                    "large_image": UMELAUNCHER_LOGO_URL,
                    "large_text": "UmeLauncher by VPBAC"
                }
            }
        },
        "nonce": format!("ume-rpc-{}", start_ts)
    })
    .to_string()
}

pub fn build_clear_activity_payload(pid: u32) -> String {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": serde_json::Value::Null
        },
        "nonce": format!("ume-rpc-clear-{}", unix_now_secs())
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encode_ipc_frame_and_activity_payload() {
        let payload = build_set_activity_payload(
            1234,
            &RpcActivity::Playing {
                instance_name: "Linggango".to_string(),
                mc_version: "1.20.1".to_string(),
                loader: "Forge".to_string(),
            },
            1700000000,
        );
        let parsed: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(parsed["cmd"], "SET_ACTIVITY");
        assert_eq!(parsed["args"]["activity"]["details"], "Playing Linggango");
        assert_eq!(
            parsed["args"]["activity"]["assets"]["large_image"],
            UMELAUNCHER_LOGO_URL
        );

        let frame = encode_ipc_frame(1, &payload);
        assert_eq!(u32::from_le_bytes(frame[0..4].try_into().unwrap()), 1);
        assert_eq!(
            u32::from_le_bytes(frame[4..8].try_into().unwrap()) as usize,
            payload.len()
        );
    }
}
