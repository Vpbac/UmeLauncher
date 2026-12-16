use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::Result;
use sysinfo::System;

use crate::models::PrelaunchOptimizationResult;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(target_os = "windows")]
const GPU_PREFERENCES_REG_KEY: &str = r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences";

#[cfg(target_os = "windows")]
const HIGH_PERF_GPU_VALUE: &str = "GpuPreference=2;";

#[cfg(target_os = "windows")]
#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(uPeriod: u32) -> u32;
    fn timeEndPeriod(uPeriod: u32) -> u32;
}

/// RAII guard that requests higher Windows multimedia timer resolution (`timeBeginPeriod`)
/// for the lifetime of a game session, dropping sleep/frame-limiter jitter from 15.6ms to ~1ms.
/// Automatically restores resolution via `timeEndPeriod` on drop. No-op on non-Windows.
pub struct TimerResolutionGuard {
    #[cfg(target_os = "windows")]
    period_ms: Option<u32>,
}

impl TimerResolutionGuard {
    /// Requests `period_ms` timer resolution (typically `1` ms).
    /// Never fails: if the OS rejects the request or `period_ms == 0`, drop is a no-op.
    pub fn new(period_ms: u32) -> Self {
        #[cfg(target_os = "windows")]
        {
            if period_ms == 0 {
                return Self { period_ms: None };
            }
            // TIMERR_NOERROR == 0
            let ok = unsafe { timeBeginPeriod(period_ms) } == 0;
            Self {
                period_ms: if ok { Some(period_ms) } else { None },
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = period_ms;
            Self {}
        }
    }

    /// Requests 1ms timer resolution for smooth frame pacing.
    pub fn acquire_1ms() -> Self {
        Self::new(1)
    }

    /// Returns `true` if the timer resolution boost is currently active.
    pub fn is_active(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            self.period_ms.is_some()
        }

        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }
}

impl Drop for TimerResolutionGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        if let Some(period_ms) = self.period_ms.take() {
            unsafe {
                timeEndPeriod(period_ms);
            }
        }
    }
}

/// Disables Windows 11 EcoQoS / Efficiency Mode power throttling for `pid` so the OS scheduler
/// never parks Minecraft render or chunk threads onto slow E-cores.
pub fn disable_process_eco_qos(pid: u32) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::c_void;
        use std::mem::size_of;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, ProcessPowerThrottling, SetProcessInformation, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
            PROCESS_SET_INFORMATION,
        };

        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: 0,
        };

        unsafe {
            let handle = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
            if handle.is_null() {
                anyhow::bail!(
                    "OpenProcess failed for PID {} (insufficient permissions or process exited)",
                    pid
                );
            }
            let ok = SetProcessInformation(
                handle,
                ProcessPowerThrottling,
                (&state as *const PROCESS_POWER_THROTTLING_STATE).cast::<c_void>(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            );
            CloseHandle(handle);
            if ok == 0 {
                anyhow::bail!(
                    "SetProcessInformation(ProcessPowerThrottling) failed for PID {}",
                    pid
                );
            }
        }
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = pid;
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn normalize_windows_registry_path(path: &Path) -> String {
    let resolved: PathBuf = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = resolved.to_string_lossy().to_string();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

#[cfg(target_os = "windows")]
fn collect_java_gpu_targets(java_path: &Path) -> Vec<String> {
    let primary = normalize_windows_registry_path(java_path);
    if primary.trim().is_empty() {
        return Vec::new();
    }

    let mut targets = vec![primary.clone()];
    let resolved = Path::new(&primary);
    if let Some(parent) = resolved.parent() {
        let file_lower = resolved
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase();
        let sibling_name = if file_lower == "java.exe" {
            Some("javaw.exe")
        } else if file_lower == "javaw.exe" {
            Some("java.exe")
        } else {
            None
        };
        if let Some(sib) = sibling_name {
            let sib_path = parent.join(sib);
            if sib_path.is_file() {
                let sib_str = normalize_windows_registry_path(&sib_path);
                if !targets.iter().any(|t| t.eq_ignore_ascii_case(&sib_str)) {
                    targets.push(sib_str);
                }
            }
        }
    }
    targets
}

/// Idempotently sets `GpuPreference=2;` (High Performance dGPU) for the resolved `java.exe`
/// (and sibling `javaw.exe` if present) in `HKCU\Software\Microsoft\DirectX\UserGpuPreferences`.
/// Returns `Ok(true)` if any registry entry was written/updated, or `Ok(false)` if already set
/// (or on non-Windows).
pub fn ensure_high_performance_gpu_for_java(java_path: &Path) -> Result<bool> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        let targets = collect_java_gpu_targets(java_path);
        if targets.is_empty() {
            return Ok(false);
        }

        let mut updated = false;
        for target in &targets {
            let mut query = Command::new("reg.exe");
            query
                .args(["query", GPU_PREFERENCES_REG_KEY, "/v", target])
                .creation_flags(CREATE_NO_WINDOW);
            if let Ok(out) = query.output() {
                if out.status.success() {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    if stdout.contains(HIGH_PERF_GPU_VALUE) {
                        continue;
                    }
                }
            }

            let mut add = Command::new("reg.exe");
            add.args([
                "add",
                GPU_PREFERENCES_REG_KEY,
                "/v",
                target,
                "/t",
                "REG_SZ",
                "/d",
                HIGH_PERF_GPU_VALUE,
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW);

            let out = add
                .output()
                .map_err(|e| anyhow::anyhow!("Failed to invoke reg.exe for GPU preference: {}", e))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                anyhow::bail!(
                    "Failed to set High-Performance GPU preference for {}: {}",
                    target,
                    err.trim()
                );
            }
            updated = true;
        }

        Ok(updated)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = java_path;
        Ok(false)
    }
}

/// Applies safe runtime smoothness tweaks to a launched game process (EcoQoS disable +
/// High-Performance GPU registry preference). Never fails launch if an OS call is unavailable;
/// returns human-readable descriptions of the tweaks applied.
pub fn apply_smooth_game_runtime_tweaks(pid: u32, java_path: &Path) -> Vec<String> {
    let mut applied = Vec::new();

    #[cfg(target_os = "windows")]
    {
        if disable_process_eco_qos(pid).is_ok() {
            applied.push(format!(
                "Disabled Windows EcoQoS power throttling for PID {}",
                pid
            ));
        }

        if let Ok(updated) = ensure_high_performance_gpu_for_java(java_path) {
            if updated {
                applied.push(format!(
                    "Configured Windows High-Performance GPU (GpuPreference=2) for {}",
                    java_path.display()
                ));
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (pid, java_path);
    }

    applied
}

/// Elevates the priority class of a spawned game process on Windows.
/// Uses `ABOVE_NORMAL_PRIORITY_CLASS` by default (`high = false`) to boost frame pacing
/// without starving Windows DWM / audio threads; `HIGH_PRIORITY_CLASS` when `high = true`.
pub fn elevate_process_priority(pid: u32, high: bool) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, SetPriorityClass, ABOVE_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS,
            PROCESS_SET_INFORMATION,
        };

        let priority_class = if high {
            HIGH_PRIORITY_CLASS
        } else {
            ABOVE_NORMAL_PRIORITY_CLASS
        };
        let label = if high {
            "HIGH_PRIORITY_CLASS"
        } else {
            "ABOVE_NORMAL_PRIORITY_CLASS"
        };

        unsafe {
            let handle = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
            if handle.is_null() {
                return Err(format!(
                    "OpenProcess failed for PID {} (insufficient permissions or process exited)",
                    pid
                ));
            }
            let ok = SetPriorityClass(handle, priority_class);
            CloseHandle(handle);
            if ok == 0 {
                return Err(format!("SetPriorityClass({}) failed for PID {}", label, pid));
            }
        }
        Ok(label.to_string())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (pid, high);
        Err("Windows process priority elevation is only supported on Windows".to_string())
    }
}

/// Registers a Java executable (`java.exe` and sibling `javaw.exe` if present) in
/// `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` with `"GpuPreference=2;"` (High Performance GPU).
/// Non-admin per-user registry key that forces NVIDIA/AMD dGPU on hybrid laptops/desktops.
pub fn register_windows_high_perf_gpu(java_path: &str) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        let path = Path::new(java_path);
        let mut targets: Vec<String> = vec![java_path.to_string()];

        // Also register sibling javaw.exe / java.exe if it exists
        if let Some(parent) = path.parent() {
            let file_lower = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_lowercase();
            let sibling_name = if file_lower == "java.exe" {
                Some("javaw.exe")
            } else if file_lower == "javaw.exe" {
                Some("java.exe")
            } else {
                None
            };
            if let Some(sib) = sibling_name {
                let sib_path = parent.join(sib);
                if sib_path.is_file() {
                    targets.push(sib_path.to_string_lossy().to_string());
                }
            }
        }

        let mut registered = 0usize;
        for target in &targets {
            let mut cmd = Command::new("reg.exe");
            cmd.args([
                "add",
                r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences",
                "/v",
                target,
                "/t",
                "REG_SZ",
                "/d",
                "GpuPreference=2;",
                "/f",
            ]);
            cmd.creation_flags(CREATE_NO_WINDOW);
            match cmd.output() {
                Ok(out) if out.status.success() => registered += 1,
                Ok(out) => {
                    let err = String::from_utf8_lossy(&out.stderr);
                    return Err(format!(
                        "Failed to set High-Performance GPU preference for {}: {}",
                        target,
                        err.trim()
                    ));
                }
                Err(e) => {
                    return Err(format!("Failed to invoke reg.exe for GPU preference: {}", e));
                }
            }
        }

        Ok(format!(
            "Registered {} Java runtime executable(s) for Windows High-Performance GPU (GpuPreference=2)",
            registered
        ))
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = java_path;
        Err("Windows DirectX GPU preference is only supported on Windows".to_string())
    }
}

/// Runs pre-launch system checks, registers detected Java runtimes for High-Performance GPU,
/// cleans stale launcher temp cache files, and optionally elevates a PID to `ABOVE_NORMAL_PRIORITY_CLASS`.
pub fn optimize_system_prelaunch_sync(
    cache_dir: &Path,
    pid: Option<u32>,
) -> PrelaunchOptimizationResult {
    let mut applied_tweaks: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut priority_set = false;

    // 1. Memory headroom check
    let mut sys = System::new();
    sys.refresh_memory();
    let total_mb = sys.total_memory() / (1024 * 1024);
    let available_mb = sys.available_memory() / (1024 * 1024);

    applied_tweaks.push(format!(
        "Verified system RAM headroom: {} MB available / {} MB total",
        available_mb, total_mb
    ));

    if available_mb < 2048 {
        warnings.push(format!(
            "Low available RAM ({} MB). Consider closing background browsers or apps before launching.",
            available_mb
        ));
    }

    // 2. Clean stale temporary download files in launcher cache directory
    let freed_bytes = clean_stale_cache_files(cache_dir);
    let freed_mb = freed_bytes / (1024 * 1024);
    if freed_bytes > 0 {
        applied_tweaks.push(format!(
            "Cleared {:.1} MB of stale temporary files from launcher cache",
            freed_bytes as f64 / (1024.0 * 1024.0)
        ));
    } else {
        applied_tweaks.push("Launcher cache is clean (no stale temporary files found)".to_string());
    }

    // 3. Process priority elevation (ABOVE_NORMAL_PRIORITY_CLASS avoids starving Windows DWM/audio)
    if let Some(target_pid) = pid {
        match elevate_process_priority(target_pid, false) {
            Ok(label) => {
                priority_set = true;
                applied_tweaks.push(format!(
                    "Elevated game process PID {} to {}",
                    target_pid, label
                ));
            }
            Err(err) => {
                warnings.push(err);
            }
        }
    } else {
        applied_tweaks.push(
            "Windows Above-Normal process priority (ABOVE_NORMAL_PRIORITY_CLASS) armed for next launch"
                .to_string(),
        );
    }

    // 4. Register detected Java runtimes for Windows High-Performance GPU (dGPU)
    #[cfg(target_os = "windows")]
    {
        let runtime_dir = cache_dir.parent().map(|p| p.join("runtimes"));
        let detected = crate::optimizer::java::detect_java_installations_sync(
            runtime_dir.as_deref(),
        );
        let mut gpu_count = 0usize;
        for java in detected.iter().take(4) {
            if register_windows_high_perf_gpu(&java.path).is_ok() {
                gpu_count += 1;
            }
        }
        if gpu_count > 0 {
            applied_tweaks.push(format!(
                "Configured Windows High-Performance GPU (GpuPreference=2) for {} Java runtime(s)",
                gpu_count
            ));
        }
        applied_tweaks.push(
            "IPv4 network stack preference (-Djava.net.preferIPv4Stack=true) & C2 JIT flags enabled"
                .to_string(),
        );
    }

    PrelaunchOptimizationResult {
        applied_tweaks,
        freed_memory_mb: Some(freed_mb),
        priority_set,
        warnings,
    }
}

fn clean_stale_cache_files(cache_dir: &Path) -> u64 {
    if !cache_dir.exists() {
        return 0;
    }

    let now = SystemTime::now();
    let max_age = Duration::from_secs(3600);
    let mut freed_bytes: u64 = 0;

    if let Ok(entries) = fs::read_dir(cache_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_lowercase();

            let is_temp = name.ends_with(".tmp") || name.ends_with(".part");
            if !is_temp {
                continue;
            }

            let is_stale = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|mod_time| now.duration_since(mod_time).ok())
                .map(|age| age >= max_age)
                .unwrap_or(true);

            if is_stale {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                if fs::remove_file(&path).is_ok() {
                    freed_bytes += size;
                }
            }
        }
    }

    freed_bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_timer_resolution_guard_lifecycle() {
        let guard = TimerResolutionGuard::acquire_1ms();
        #[cfg(target_os = "windows")]
        assert!(guard.is_active());
        #[cfg(not(target_os = "windows"))]
        assert!(!guard.is_active());
        drop(guard);

        let zero_guard = TimerResolutionGuard::new(0);
        assert!(!zero_guard.is_active());
    }

    #[test]
    fn test_disable_eco_qos_current_process() {
        let pid = std::process::id();
        let res = disable_process_eco_qos(pid);
        assert!(res.is_ok(), "Expected EcoQoS disable to succeed on current PID: {:?}", res);
    }

    #[test]
    fn test_apply_smooth_game_runtime_tweaks_is_safe() {
        // Empty path ensures no registry pollution during unit tests while exercising EcoQoS.
        let pid = std::process::id();
        let applied = apply_smooth_game_runtime_tweaks(pid, Path::new(""));
        #[cfg(target_os = "windows")]
        assert!(applied.iter().any(|s| s.contains("EcoQoS")));
        #[cfg(not(target_os = "windows"))]
        assert!(applied.is_empty());

        // Invalid PID must never panic or fail.
        let _ = apply_smooth_game_runtime_tweaks(u32::MAX, Path::new(""));
    }

    #[test]
    fn test_ensure_high_performance_gpu_empty_path_noop() {
        let res = ensure_high_performance_gpu_for_java(Path::new(""));
        assert!(matches!(res, Ok(false)));
    }
}
