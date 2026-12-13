use sysinfo::System;

use crate::models::{GcProfile, SystemSpecs};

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

    let total_memory_mb = sys.total_memory() / (1024 * 1024);
    let available_memory_mb = sys.available_memory() / (1024 * 1024);

    let recommended_mc_memory_mb =
        compute_recommended_memory_mb_with_available(total_memory_mb, available_memory_mb);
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
    }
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

/// Computes safe maximum Xmx leaving room for ~1.6x total process footprint (heap + off-heap/direct/C2)
/// plus 4 GB OS headroom: `(available_ram_mb - 4096) / 1.6`, rounded down to 256 MB.
pub fn compute_safe_max_xmx_mb(available_memory_mb: u64) -> u32 {
    if available_memory_mb <= 4096 {
        return available_memory_mb.saturating_sub(1536).clamp(1024, 2048) as u32;
    }
    let raw = ((available_memory_mb.saturating_sub(4096)) as f64 / 1.6).floor() as u32;
    let rounded = (raw / 256) * 256;
    rounded.clamp(1024, 10240)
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
    fn test_recommended_gc_profile() {
        assert_eq!(compute_recommended_gc_profile(6144), GcProfile::G1LowLatency);
        assert_eq!(compute_recommended_gc_profile(8192), GcProfile::G1LowLatency);
        assert_eq!(compute_recommended_gc_profile(16384), GcProfile::G1LowLatency);
    }
}
