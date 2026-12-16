use std::path::{Path, PathBuf};

use crate::models::{GcProfile, JvmFlagsRequest, JvmFlagsResponse};

/// Locates `hypercraft-agent.jar` from explicit path, adjacent `java-agent/dist/`, or exe resource dirs.
pub fn resolve_hypercraft_agent_jar(explicit_path: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = explicit_path {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            let candidate = PathBuf::from(trimmed);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let mut search_roots: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        search_roots.push(cwd.clone());
        if let Some(parent) = cwd.parent() {
            search_roots.push(parent.to_path_buf());
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent().map(|p| p.to_path_buf());
        for _ in 0..5 {
            if let Some(dir) = cur {
                search_roots.push(dir.clone());
                cur = dir.parent().map(|p| p.to_path_buf());
            } else {
                break;
            }
        }
    }

    let relative_candidates = [
        "java-agent/dist/umelauncher-agent.jar",
        "resources/umelauncher-agent.jar",
        "umelauncher-agent.jar",
        "java-agent/dist/hypercraft-agent.jar",
        "resources/hypercraft-agent.jar",
        "hypercraft-agent.jar",
    ];

    for root in search_roots {
        for rel in &relative_candidates {
            let path = root.join(rel);
            if path.is_file() {
                return Some(path);
            }
        }
    }

    None
}

/// Generates lean, low-commit, FPS-optimized JVM arguments for the requested GC profile.
pub fn build_jvm_flags(req: &JvmFlagsRequest) -> JvmFlagsResponse {
    build_jvm_flags_for_java(req, None)
}

/// Generates lean, low-commit JVM arguments tailored to a specific Java major version (when known).
/// Matches SKlauncher/Mojang lean client G1GC + G1 periodic heap uncommit to keep Windows commit charge low.
pub fn build_jvm_flags_for_java(
    req: &JvmFlagsRequest,
    java_major: Option<u32>,
) -> JvmFlagsResponse {
    let max_mb = req.max_memory_mb.max(512);
    // Keep -Xms lazy/modest by default (512M, like CurseForge/SKlauncher) so Windows commit stays lean
    let min_mb = if req.min_memory_mb == 0 {
        512u32.min(max_mb)
    } else {
        req.min_memory_mb.clamp(256, max_mb)
    };

    // Never pre-touch the heap: committing the full -Xmx up front is a common cause of
    // Windows commit-limit exhaustion when a server or another game is running.
    let supports_g1_periodic_uncommit = java_major.map(|m| m >= 12).unwrap_or(true);
    let is_java_17_plus = java_major.map(|m| m >= 17).unwrap_or(true);
    let soft_max_mb = ((max_mb as u64 * 9 / 10) as u32).max(512);
    let ci_threads = req
        .cpu_threads
        .map(|threads| if threads <= 4 { 2 } else { 3 })
        .unwrap_or(3)
        .clamp(2, 3);

    let mut flags: Vec<String> = Vec::new();
    flags.push(format!("-Xms{}M", min_mb));
    flags.push(format!("-Xmx{}M", max_mb));

    let profile_summary = match req.gc_profile {
        GcProfile::G1LowLatency => {
            let region_size = if max_mb >= 8192 {
                "32M"
            } else if max_mb >= 4096 {
                "16M"
            } else {
                "8M"
            };
            flags.push("-XX:+UnlockExperimentalVMOptions".to_string());
            flags.push("-XX:+UseG1GC".to_string());
            if supports_g1_periodic_uncommit {
                flags.push(format!("-XX:SoftMaxHeapSize={}M", soft_max_mb));
            }
            flags.extend([
                "-XX:G1NewSizePercent=20".to_string(),
                "-XX:G1ReservePercent=20".to_string(),
                "-XX:MaxGCPauseMillis=50".to_string(),
                format!("-XX:G1HeapRegionSize={}", region_size),
                "-XX:+ParallelRefProcEnabled".to_string(),
                "-XX:+PerfDisableSharedMem".to_string(),
                "-XX:+ExplicitGCInvokesConcurrent".to_string(),
            ]);
            if supports_g1_periodic_uncommit {
                flags.push("-XX:G1PeriodicGCInterval=60000".to_string());
                flags.push("-XX:+G1PeriodicGCInvokesConcurrent".to_string());
            }
            if is_java_17_plus {
                flags.extend([
                    "-XX:+UseStringDeduplication".to_string(),
                    "-XX:+AlwaysActAsServerClassMachine".to_string(),
                    "-Dsun.rmi.dgc.server.gcInterval=2147483646".to_string(),
                ]);
            }
            flags.extend([
                "-Djava.net.preferIPv4Stack=true".to_string(),
                "-Dfml.ignorePatchDiscrepancies=true".to_string(),
                "-Dfml.ignoreInvalidMinecraftCertificates=true".to_string(),
            ]);
            format!(
                "Lean client G1GC profile (50ms pause target, {} regions, lazy {}MB Xms, concurrent periodic heap uncommit back to Windows, 256MB code cache).",
                region_size, min_mb
            )
        }
        GcProfile::Shenandoah => {
            flags.push("-XX:+UnlockExperimentalVMOptions".to_string());
            flags.push("-XX:+UseShenandoahGC".to_string());
            flags.extend([
                "-XX:ShenandoahGCMode=iu".to_string(),
                "-XX:ShenandoahGuaranteedGCInterval=1000000".to_string(),
                "-XX:+ParallelRefProcEnabled".to_string(),
                "-XX:+PerfDisableSharedMem".to_string(),
                "-XX:+ExplicitGCInvokesConcurrent".to_string(),
                "-Djava.net.preferIPv4Stack=true".to_string(),
            ]);
            format!(
                "Shenandoah low-stutter concurrent GC profile (IU mode, {}MB heap, lazy {}MB Xms, 256MB code cache).",
                max_mb, min_mb
            )
        }
        GcProfile::Zgc => {
            let supports_generational = java_major.map(|m| m >= 21).unwrap_or(true);
            let supports_compact_headers = java_major.map(|m| m >= 24).unwrap_or(false);

            flags.push("-XX:+UnlockExperimentalVMOptions".to_string());
            flags.push("-XX:+UseZGC".to_string());
            if supports_generational {
                flags.push("-XX:+ZGenerational".to_string());
            }
            flags.push("-XX:-ZProactive".to_string());
            if supports_compact_headers {
                flags.push("-XX:+UseCompactObjectHeaders".to_string());
            }
            flags.extend([
                "-XX:+ParallelRefProcEnabled".to_string(),
                "-XX:+PerfDisableSharedMem".to_string(),
                "-XX:+ExplicitGCInvokesConcurrent".to_string(),
                "-Djava.net.preferIPv4Stack=true".to_string(),
            ]);
            format!(
                "{}ZGC profile delivering sub-millisecond GC pauses ({}MB heap, lazy {}MB Xms, 256MB code cache).",
                if supports_generational { "Generational " } else { "" },
                max_mb,
                min_mb
            )
        }
        GcProfile::Aikar => {
            let high_mem = max_mb >= 12288;
            let new_size = if high_mem { 40 } else { 30 };
            let max_new_size = if high_mem { 50 } else { 40 };
            let region_size = if high_mem { "16M" } else { "8M" };
            let reserve = if high_mem { 15 } else { 20 };
            let ihop = if high_mem { 20 } else { 15 };

            flags.push("-XX:+UnlockExperimentalVMOptions".to_string());
            flags.push("-XX:+UseG1GC".to_string());
            if supports_g1_periodic_uncommit {
                flags.push(format!("-XX:SoftMaxHeapSize={}M", soft_max_mb));
            }
            flags.extend([
                "-XX:+ParallelRefProcEnabled".to_string(),
                "-XX:MaxGCPauseMillis=200".to_string(),
                "-XX:+ExplicitGCInvokesConcurrent".to_string(),
                format!("-XX:G1NewSizePercent={}", new_size),
                format!("-XX:G1MaxNewSizePercent={}", max_new_size),
                format!("-XX:G1HeapRegionSize={}", region_size),
                format!("-XX:G1ReservePercent={}", reserve),
                "-XX:G1HeapWastePercent=5".to_string(),
                "-XX:G1MixedGCCountTarget=4".to_string(),
                format!("-XX:InitiatingHeapOccupancyPercent={}", ihop),
                "-XX:G1MixedGCLiveThresholdPercent=90".to_string(),
                "-XX:G1RSetUpdatingPauseTimePercent=5".to_string(),
                "-XX:SurvivorRatio=32".to_string(),
                "-XX:+PerfDisableSharedMem".to_string(),
                "-XX:MaxTenuringThreshold=1".to_string(),
                "-Dusing.aikars.flags=https://mcflags.emc.gs".to_string(),
                "-Daikars.new.flags=true".to_string(),
                "-Djava.net.preferIPv4Stack=true".to_string(),
            ]);
            format!(
                "Aikar's G1GC flags (legacy/server-style) for {}MB heap ({} region size, IHOP {}%).",
                max_mb, region_size, ihop
            )
        }
        GcProfile::Custom => {
            flags.push("-Djava.net.preferIPv4Stack=true".to_string());
            format!(
                "Custom JVM profile with {}MB-{}MB heap and user-supplied arguments.",
                min_mb, max_mb
            )
        }
    };

    // Predictable native-memory ceiling. Without these caps, modded packs let metaspace and
    // direct buffers grow until Windows commit is exhausted (the "G1 virtual space" hs_err).
    let direct_mb = if max_mb >= 8192 { 2048 } else { 1536 };
    flags.extend([
        format!("-XX:MaxDirectMemorySize={}m", direct_mb),
        "-XX:MaxMetaspaceSize=1536m".to_string(),
        "-XX:CompressedClassSpaceSize=512m".to_string(),
        "-XX:ReservedCodeCacheSize=256m".to_string(),
        format!("-XX:CICompilerCount={}", ci_threads),
        "-Djdk.nio.maxCachedBufferSize=262144".to_string(),
    ]);

    let mut agent_note = String::new();
    if req.use_hypercraft_agent {
        if let Some(jar_path) = resolve_hypercraft_agent_jar(req.agent_jar_path.as_deref()) {
            let normalized = normalize_agent_path(&jar_path);
            // Telemetry-only by default (enableSoftGc=false) so it never introduces frame hitches
            flags.push(format!(
                "-javaagent:{}=intervalMs=2000,softGcThreshold=88,enableSoftGc=false",
                normalized
            ));
            agent_note = format!(
                " HyperCraft Telemetry Agent attached in zero-hitch telemetry-only mode ({}).",
                normalized
            );
        } else {
            agent_note =
                " HyperCraft Java Agent enabled, but hypercraft-agent.jar was not found on disk."
                    .to_string();
        }
    }

    for extra in &req.extra_args {
        let trimmed = extra.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Prevent user-supplied -Xmx / -Xms from colliding with the launcher's RAM Guard flags
        if trimmed.starts_with("-Xmx") || trimmed.starts_with("-Xms") {
            continue;
        }
        if !flags.iter().any(|existing| existing == trimmed) {
            flags.push(trimmed.to_string());
        }
    }

    JvmFlagsResponse {
        flags,
        gc_profile: req.gc_profile,
        explanation: format!("{}{}", profile_summary, agent_note),
    }
}

fn normalize_agent_path(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    #[cfg(target_os = "windows")]
    {
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return stripped.to_string();
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_zgc_flags_generation() {
        let req = JvmFlagsRequest {
            min_memory_mb: 0,
            max_memory_mb: 8192,
            gc_profile: GcProfile::Zgc,
            cpu_threads: Some(12),
            use_hypercraft_agent: false,
            agent_jar_path: None,
            extra_args: vec!["-Dcustom.flag=1".to_string()],
        };
        let res = build_jvm_flags(&req);
        assert!(res.flags.contains(&"-Xms512M".to_string()));
        assert!(res.flags.contains(&"-Xmx8192M".to_string()));
        assert!(res.flags.contains(&"-XX:+UseZGC".to_string()));
        assert!(res.flags.contains(&"-XX:+ZGenerational".to_string()));
        assert!(res.flags.contains(&"-XX:-ZProactive".to_string()));
        assert!(res.flags.contains(&"-XX:+ExplicitGCInvokesConcurrent".to_string()));
        assert!(res.flags.contains(&"-XX:ReservedCodeCacheSize=256m".to_string()));
        assert!(!res.flags.contains(&"-XX:+AlwaysPreTouch".to_string()));
        assert!(!res.flags.contains(&"-XX:-DontCompileHugeMethods".to_string()));
        assert!(!res.flags.contains(&"-XX:+DisableExplicitGC".to_string()));
        assert!(res.flags.contains(&"-Dcustom.flag=1".to_string()));

        // Java 17: no ZGenerational, no UseCompactObjectHeaders
        let res17 = build_jvm_flags_for_java(&req, Some(17));
        assert!(res17.flags.contains(&"-XX:+UseZGC".to_string()));
        assert!(!res17.flags.contains(&"-XX:+ZGenerational".to_string()));
        assert!(!res17.flags.contains(&"-XX:+UseCompactObjectHeaders".to_string()));

        // Java 24+: includes UseCompactObjectHeaders
        let res24 = build_jvm_flags_for_java(&req, Some(24));
        assert!(res24.flags.contains(&"-XX:+ZGenerational".to_string()));
        assert!(res24.flags.contains(&"-XX:+UseCompactObjectHeaders".to_string()));
    }

    #[test]
    fn test_g1_low_latency_lean_client_flags() {
        let req = JvmFlagsRequest {
            min_memory_mb: 512,
            max_memory_mb: 10240,
            gc_profile: GcProfile::G1LowLatency,
            cpu_threads: Some(12),
            use_hypercraft_agent: false,
            agent_jar_path: None,
            extra_args: vec![],
        };
        let res = build_jvm_flags_for_java(&req, Some(17));
        assert!(res.flags.contains(&"-Xms512M".to_string()));
        assert!(res.flags.contains(&"-Xmx10240M".to_string()));
        assert!(res.flags.contains(&"-XX:+UnlockExperimentalVMOptions".to_string()));
        assert!(res.flags.contains(&"-XX:+UseG1GC".to_string()));
        assert!(res.flags.contains(&"-XX:G1NewSizePercent=20".to_string()));
        assert!(res.flags.contains(&"-XX:G1ReservePercent=20".to_string()));
        assert!(res.flags.contains(&"-XX:MaxGCPauseMillis=50".to_string()));
        assert!(res.flags.contains(&"-XX:G1HeapRegionSize=32M".to_string()));
        assert!(res.flags.contains(&"-XX:+ParallelRefProcEnabled".to_string()));
        assert!(res.flags.contains(&"-XX:+PerfDisableSharedMem".to_string()));
        assert!(res.flags.contains(&"-XX:+ExplicitGCInvokesConcurrent".to_string()));
        assert!(res.flags.contains(&"-XX:G1PeriodicGCInterval=60000".to_string()));
        assert!(res.flags.contains(&"-XX:+G1PeriodicGCInvokesConcurrent".to_string()));
        assert!(res.flags.contains(&"-XX:ReservedCodeCacheSize=256m".to_string()));

        // Native-memory ceilings keep the process inside Windows commit limits.
        assert!(res.flags.contains(&"-XX:MaxDirectMemorySize=2048m".to_string()));
        assert!(res.flags.contains(&"-XX:MaxMetaspaceSize=1536m".to_string()));
        assert!(res.flags.contains(&"-XX:CompressedClassSpaceSize=512m".to_string()));
        assert!(res.flags.contains(&"-XX:CICompilerCount=3".to_string()));
        assert!(res.flags.contains(&"-XX:SoftMaxHeapSize=9216M".to_string()));

        // Verify commit-bloating C2 / diagnostic / thread flags are NOT present
        assert!(!res.flags.contains(&"-XX:-DontCompileHugeMethods".to_string()));
        assert!(!res.flags.contains(&"-XX:MaxNodeLimit=240000".to_string()));
        assert!(!res.flags.contains(&"-XX:+UnlockDiagnosticVMOptions".to_string()));
        assert!(!res.flags.contains(&"-XX:+DisableExplicitGC".to_string()));
        assert!(!res.flags.contains(&"-XX:+AlwaysPreTouch".to_string()));
        assert!(!res.flags.iter().any(|f| f.starts_with("-XX:ParallelGCThreads=")));

        // Region size scales down cleanly for 4-8GB (16M) and <4GB (8M)
        let mut req_6g = req.clone();
        req_6g.max_memory_mb = 6144;
        assert!(build_jvm_flags_for_java(&req_6g, Some(17))
            .flags
            .contains(&"-XX:G1HeapRegionSize=16M".to_string()));

        let mut req_3g = req;
        req_3g.max_memory_mb = 3072;
        assert!(build_jvm_flags_for_java(&req_3g, Some(17))
            .flags
            .contains(&"-XX:G1HeapRegionSize=8M".to_string()));
    }

    #[test]
    fn test_shenandoah_client_flags() {
        let req = JvmFlagsRequest {
            min_memory_mb: 512,
            max_memory_mb: 8192,
            gc_profile: GcProfile::Shenandoah,
            cpu_threads: Some(12),
            use_hypercraft_agent: false,
            agent_jar_path: None,
            extra_args: vec![],
        };
        let res = build_jvm_flags_for_java(&req, Some(17));
        assert!(res.flags.contains(&"-XX:+UseShenandoahGC".to_string()));
        assert!(res.flags.contains(&"-XX:ShenandoahGCMode=iu".to_string()));
        assert!(res.flags.contains(&"-XX:ShenandoahGuaranteedGCInterval=1000000".to_string()));
        assert!(res.flags.contains(&"-XX:+ExplicitGCInvokesConcurrent".to_string()));
        assert!(!res.flags.contains(&"-XX:+UseStringDeduplication".to_string()));
    }

    #[test]
    fn test_aikar_high_memory_drops_pretouch() {
        let req = JvmFlagsRequest {
            min_memory_mb: 16384,
            max_memory_mb: 16384,
            gc_profile: GcProfile::Aikar,
            cpu_threads: Some(16),
            use_hypercraft_agent: false,
            agent_jar_path: None,
            extra_args: vec![],
        };
        let res = build_jvm_flags(&req);
        assert!(res.flags.contains(&"-XX:G1HeapRegionSize=16M".to_string()));
        assert!(res.flags.contains(&"-XX:G1NewSizePercent=40".to_string()));
        assert!(res.flags.contains(&"-XX:+ExplicitGCInvokesConcurrent".to_string()));
        assert!(!res.flags.contains(&"-XX:+AlwaysPreTouch".to_string()));
    }

    #[test]
    fn test_g1_low_latency_smooth_frame_pacing_flags_java17_plus() {
        let req = JvmFlagsRequest {
            min_memory_mb: 512,
            max_memory_mb: 8192,
            gc_profile: GcProfile::G1LowLatency,
            cpu_threads: Some(8),
            use_hypercraft_agent: false,
            agent_jar_path: None,
            extra_args: vec![],
        };

        for java_ver in [Some(17), Some(21), None] {
            let res = build_jvm_flags_for_java(&req, java_ver);
            assert!(res.flags.contains(&"-XX:+UseStringDeduplication".to_string()));
            assert!(res.flags.contains(&"-XX:+AlwaysActAsServerClassMachine".to_string()));
            assert!(res
                .flags
                .contains(&"-Dsun.rmi.dgc.server.gcInterval=2147483646".to_string()));
        }

        for legacy_ver in [Some(8), Some(11)] {
            let res = build_jvm_flags_for_java(&req, legacy_ver);
            assert!(!res.flags.contains(&"-XX:+UseStringDeduplication".to_string()));
            assert!(!res.flags.contains(&"-XX:+AlwaysActAsServerClassMachine".to_string()));
            assert!(!res
                .flags
                .contains(&"-Dsun.rmi.dgc.server.gcInterval=2147483646".to_string()));
        }
    }
}
