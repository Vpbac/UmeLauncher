use sysinfo::{ProcessesToUpdate, System};

use crate::models::{GcProfile, SystemSpecs};

const MB: u64 = 1024 * 1024;

/// Live memory picture used to size the Minecraft heap without exhausting Windows commit.
#[derive(Debug, Clone, Copy)]
pub struct MemoryBudget {
    pub total_mb: u64,
    pub available_mb: u64,
    /// Commit limit minus current commit charge. This is the number that matters when a
    /// modded client (heap + metaspace + direct buffers + JIT arenas) runs next to a server.
    pub commit_available_mb: Option<u64>,
}

impl MemoryBudget {
    pub fn current() -> Self {
        let mut sys = System::new();
        sys.refresh_memory();
        Self {
            total_mb: sys.total_memory() / MB,
            available_mb: sys.available_memory() / MB,
            commit_available_mb: commit_available_mb(),
        }
    }

    /// Hard ceiling for `-Xmx` that keeps native JVM memory and Windows headroom intact.
    pub fn safe_max_xmx_mb(&self) -> u32 {
        compute_safe_max_xmx_mb_with_commit(self.available_mb, self.commit_available_mb)
            .min(compute_max_allowed_memory_mb(self.total_mb))
    }
}

pub fn get_system_specs_sync() -> SystemSpecs {
    let mut sys = System::new_all();
    sys.refresh_memory();
    sys.refresh_cpu_all();

    let os_name = System::name().unwrap_or_else(|| std::env::consts::OS.to_string());
    let os_version = System::os_version().unwrap_or_else(|| "Unknown".to_string());

    let cpu_brand = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "Unknown CPU".to_string());

    let cpu_threads = sys.cpus().len().max(1);
    let cpu_cores = sys.physical_core_count().unwrap_or(cpu_threads).max(1);

    let total_memory_mb = sys.total_memory() / MB;
    let available_memory_mb = sys.available_memory() / MB;
    let commit_available_mb = commit_available_mb();

    let budget = MemoryBudget {
        total_mb: total_memory_mb,
        available_mb: available_memory_mb,
        commit_available_mb,
    };
    let safe_max_memory_mb = budget.safe_max_xmx_mb();

    let recommended_mc_memory_mb =
        compute_recommended_memory_mb(total_memory_mb)
            .min(safe_max_memory_mb)
            .max(1024);
    let recommended_gc_profile = compute_recommended_gc_profile(total_memory_mb);

    SystemSpecs {
        os_name,
        os_version,
        cpu_brand,
        cpu_cores,
        cpu_threads,
        total_memory_mb,
        available_memory_mb,
        recommended_mc_memory_mb,
        recommended_gc_profile,
        max_safe_memory_mb: safe_max_memory_mb,
    }
}

/// Windows commit limit minus current commit charge, in MB.
/// Returns `None` on non-Windows systems or if the API call fails.
#[cfg(windows)]
pub fn commit_available_mb() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetPerformanceInfo, PERFORMANCE_INFORMATION,
    };

    let mut info: PERFORMANCE_INFORMATION = unsafe { std::mem::zeroed() };
    info.cb = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
    let ok = unsafe { GetPerformanceInfo(&mut info, info.cb) };
    if ok == 0 {
        return None;
    }

    let page_size = info.PageSize as u64;
    let limit = (info.CommitLimit as u64).saturating_mul(page_size);
    let total = (info.CommitTotal as u64).saturating_mul(page_size);
    Some(limit.saturating_sub(total) / MB)
}

#[cfg(not(windows))]
pub fn commit_available_mb() -> Option<u64> {
    None
}

/// Computes a safe, FPS-friendly Minecraft heap allocation leaving OS headroom.
pub fn compute_recommended_memory_mb(total_memory_mb: u64) -> u32 {
    if total_memory_mb <= 4096 {
        // Leave at least ~1.5-2 GB for OS on 4GB systems
        total_memory_mb.saturating_sub(2048).clamp(1024, 2048) as u32
    } else if total_memory_mb <= 8192 {
        // 8GB system -> 4GB for MC
        4096
    } else if total_memory_mb <= 16384 {
        // 16GB system -> 6GB for MC
        6144
    } else if total_memory_mb <= 32768 {
        // 32GB system -> 8GB for MC (sweet spot for modded MC without GC/native bloat)
        8192
    } else {
        // 64GB+ system -> 10GB for heavy modpacks
        10240
    }
}

/// Hard ceiling shown in the UI: never let a client reserve more than half of physical RAM.
/// This stops the old "set -Xmx to all 32 GB" foot-gun that caused native OOM crashes.
pub fn compute_max_allowed_memory_mb(total_memory_mb: u64) -> u32 {
    let half = total_memory_mb / 2;
    let rounded = (half / 256) * 256;
    rounded.clamp(1024, 10240) as u32
}

/// Safe maximum Xmx from currently available RAM, reserving ~4.5 GB for Windows, the launcher,
/// and capped JVM native memory (metaspace, direct buffers, code cache, GC/JIT threads).
pub fn compute_safe_max_xmx_mb(available_memory_mb: u64) -> u32 {
    compute_safe_max_xmx_mb_with_commit(available_memory_mb, None)
}

/// Same as [`compute_safe_max_xmx_mb`], but also honors the Windows commit limit.
/// On a machine running a server or a large game, physical free RAM can look fine while the
/// commit charge is already near its ceiling; using the tighter of the two prevents native OOM.
pub fn compute_safe_max_xmx_mb_with_commit(
    available_memory_mb: u64,
    commit_available_mb: Option<u64>,
) -> u32 {
    let effective_available = match commit_available_mb {
        Some(commit) if commit > 0 => available_memory_mb.min(commit),
        _ => available_memory_mb,
    };
    if effective_available == 0 {
        return 1024;
    }

    let raw = effective_available.saturating_sub(4608);
    let rounded = (raw / 256) * 256;
    rounded.clamp(1024, 10240) as u32
}

/// Top memory consumers in MB (working set). Used to warn when a server or another game is
/// hogging RAM before launching a heavy modpack.
pub fn top_memory_consumers_mb(limit: usize) -> Vec<(String, u64)> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let own_pid = sysinfo::get_current_pid().ok();

    let mut consumers: Vec<(String, u64)> = Vec::new();
    for (pid, process) in sys.processes() {
        if Some(*pid) == own_pid {
            continue;
        }
        let name = process.name().to_string_lossy().to_string();
        let lower = name.to_lowercase();
        if lower.contains("memory compression")
            || lower == "system"
            || lower == "registry"
            || lower.contains("hypercraft-launcher")
            || lower.contains("msedgewebview2")
        {
            continue;
        }
        let mb = process.memory() / MB;
        if mb >= 1024 {
            consumers.push((name, mb));
        }
    }

    consumers.sort_by(|a, b| b.1.cmp(&a.1));
    consumers.truncate(limit);
    consumers
}

/// Computes recommended MC memory accounting for BOTH total RAM and currently available RAM.
pub fn compute_recommended_memory_mb_with_available(
    total_memory_mb: u64,
    available_memory_mb: u64,
) -> u32 {
    let by_total = compute_recommended_memory_mb(total_memory_mb);
    let by_avail = compute_safe_max_xmx_mb(available_memory_mb);
    by_total.min(by_avail).max(1024)
}

/// Recommends the best client GC profile (G1LowLatency is safe across Java 17 & 21+ with top frame pacing).
pub fn compute_recommended_gc_profile(_total_memory_mb: u64) -> GcProfile {
    GcProfile::G1LowLatency
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_recommended_memory_headroom() {
        assert_eq!(compute_recommended_memory_mb(4096), 2048);
        assert_eq!(compute_recommended_memory_mb(8192), 4096);
        assert_eq!(compute_recommended_memory_mb(16384), 6144);
        assert_eq!(compute_recommended_memory_mb(32768), 8192);
        assert_eq!(compute_recommended_memory_mb(65536), 10240);
    }

    #[test]
    fn test_safe_max_xmx_reserves_native_headroom() {
        // 12 GB available -> (12000 - 4608) = 7392, rounded down to 7168
        assert_eq!(compute_safe_max_xmx_mb(12000), 7168);
        // 24 GB available -> capped at 10 GB
        assert_eq!(compute_safe_max_xmx_mb(24000), 10240);
        // 4 GB available -> minimum 1 GB
        assert_eq!(compute_safe_max_xmx_mb(4096), 1024);
    }

    #[test]
    fn test_safe_max_xmx_honors_commit_limit() {
        // Commit headroom is tighter than physical free RAM.
        assert_eq!(
            compute_safe_max_xmx_mb_with_commit(24000, Some(12000)),
            7168
        );
        // Near commit exhaustion -> clamp to the 1 GB floor.
        assert_eq!(
            compute_safe_max_xmx_mb_with_commit(24000, Some(5000)),
            1024
        );
    }

    #[test]
    fn test_max_allowed_memory_never_exceeds_half_ram() {
        assert_eq!(compute_max_allowed_memory_mb(32768), 10240);
        assert_eq!(compute_max_allowed_memory_mb(16384), 8192);
        assert_eq!(compute_max_allowed_memory_mb(8192), 4096);
        assert_eq!(compute_max_allowed_memory_mb(4096), 2048);
    }

    #[test]
    fn test_recommended_gc_profile() {
        assert_eq!(compute_recommended_gc_profile(6144), GcProfile::G1LowLatency);
        assert_eq!(compute_recommended_gc_profile(8192), GcProfile::G1LowLatency);
        assert_eq!(compute_recommended_gc_profile(16384), GcProfile::G1LowLatency);
    }
}
