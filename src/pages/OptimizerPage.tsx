import { useEffect, useState } from "react";
import {
  Cpu,
  MemoryStick,
  Zap,
  Copy,
  Check,
  Download,
  Loader2,
  Coffee,
  ShieldCheck,
  Sparkles,
  Wrench,
  RefreshCw,
} from "lucide-react";
import type {
  GcProfile,
  Instance,
  JavaInstallation,
  JvmFlagsResponse,
  LauncherSettings,
  ModLoader,
  PrelaunchOptimizationResult,
  RecommendedFpsMod,
  SystemSpecs,
} from "../types/launcher";
import { api } from "../api/safeTauri";
import {
  extractErrorMessage,
  formatMb,
  getGcProfileMeta,
} from "../utils/format";
import { useToast } from "../components/ToastProvider";

interface OptimizerPageProps {
  systemSpecs: SystemSpecs | null;
  settings: LauncherSettings | null;
  instances: Instance[];
  onApplyRecommended: (ramMb: number, gcProfile: GcProfile) => Promise<void>;
}

const GC_PROFILES: GcProfile[] = ["g1LowLatency", "shenandoah", "zgc", "aikar", "custom"];

export function OptimizerPage({
  systemSpecs,
  settings,
  instances,
  onApplyRecommended,
}: OptimizerPageProps) {
  const { notify } = useToast();

  // JVM Flag Generator state
  const [gcProfile, setGcProfile] = useState<GcProfile>(
    settings?.defaultGcProfile ?? systemSpecs?.recommendedGcProfile ?? "g1LowLatency"
  );
  const [minMem, setMinMem] = useState(settings?.defaultMinMemoryMb ?? 1024);
  const [maxMem, setMaxMem] = useState(
    settings?.defaultMaxMemoryMb ?? systemSpecs?.recommendedMcMemoryMb ?? 4096
  );
  const [useAgent, setUseAgent] = useState(settings?.enableHypercraftAgent ?? true);
  const [flagsResp, setFlagsResp] = useState<JvmFlagsResponse | null>(null);
  const [copiedFlags, setCopiedFlags] = useState(false);

  // Java Runtime Manager state
  const [javas, setJavas] = useState<JavaInstallation[]>([]);
  const [loadingJava, setLoadingJava] = useState(false);
  const [installingJdk, setInstallingJdk] = useState<number | null>(null);

  // Recommended FPS Mods state
  const [fpsLoader, setFpsLoader] = useState<ModLoader>("fabric");
  const [fpsMcVersion, setFpsMcVersion] = useState("1.21.4");
  const [fpsMods, setFpsMods] = useState<RecommendedFpsMod[]>([]);
  const [targetInstanceId, setTargetInstanceId] = useState<string>(instances[0]?.id ?? "");
  const [installingModSlug, setInstallingModSlug] = useState<string | null>(null);

  // Pre-launch Optimizer state
  const [testingPrelaunch, setTestingPrelaunch] = useState(false);
  const [prelaunchResult, setPrelaunchResult] = useState<PrelaunchOptimizationResult | null>(null);

  useEffect(() => {
    if (!targetInstanceId && instances.length > 0) {
      setTargetInstanceId(instances[0].id);
    }
  }, [instances, targetInstanceId]);

  const loadJavas = async () => {
    setLoadingJava(true);
    try {
      const list = await api.detectJavaInstallations();
      setJavas(list);
    } catch (err) {
      notify("Java detection failed", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setLoadingJava(false);
    }
  };

  useEffect(() => {
    loadJavas();
  }, []);

  useEffect(() => {
    let cancelled = false;
    const safeMax = Math.max(1024, systemSpecs?.maxSafeMemoryMb ?? 8192);
    const effectiveMax = Math.min(maxMem, safeMax);
    api
      .generateJvmFlags({
        minMemoryMb: Math.min(minMem, effectiveMax),
        maxMemoryMb: effectiveMax,
        gcProfile,
        cpuThreads: systemSpecs?.cpuThreads ?? null,
        useHypercraftAgent: useAgent,
        agentJarPath: null,
        extraArgs: [],
      })
      .then((res) => {
        if (!cancelled) setFlagsResp(res);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [minMem, maxMem, gcProfile, useAgent, systemSpecs?.cpuThreads, systemSpecs?.maxSafeMemoryMb]);

  useEffect(() => {
    let cancelled = false;
    api
      .getRecommendedFpsMods(fpsLoader, fpsMcVersion)
      .then((list) => {
        if (!cancelled) setFpsMods(list);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [fpsLoader, fpsMcVersion]);

  const handleInstallAdoptium = async (major: number) => {
    setInstallingJdk(major);
    try {
      const installed = await api.installAdoptiumJava(major);
      notify(`Installed Eclipse Adoptium JDK ${major}`, {
        description: installed.path,
        variant: "success",
      });
      await loadJavas();
    } catch (err) {
      notify(`Failed to install JDK ${major}`, {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setInstallingJdk(null);
    }
  };

  const handleQuickInstallFpsMod = async (mod: RecommendedFpsMod) => {
    if (!targetInstanceId) {
      notify("Select a target instance first", { variant: "warning" });
      return;
    }
    setInstallingModSlug(mod.slug);
    try {
      const installed = await api.installModrinthMod(targetInstanceId, mod.slug, null);
      notify(`Installed ${installed.name}`, {
        description: `Added to your selected instance`,
        variant: "success",
      });
    } catch (err) {
      notify(`Failed to install ${mod.name}`, {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setInstallingModSlug(null);
    }
  };

  const handleTestPrelaunch = async () => {
    setTestingPrelaunch(true);
    try {
      const res = await api.optimizeSystemPrelaunch(null);
      setPrelaunchResult(res);
      notify("Pre-Launch Optimization Verified", {
        description: `${res.appliedTweaks.length} system optimizations ready.`,
        variant: "success",
      });
    } catch (err) {
      notify("Pre-launch check failed", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setTestingPrelaunch(false);
    }
  };

  const maxSystemRam = Math.max(1024, systemSpecs?.maxSafeMemoryMb ?? 8192);

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <header className="px-7 pt-6 pb-4 border-b border-hyper-border/70 flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight text-slate-100 flex items-center gap-2">
            <Zap className="w-6 h-6 text-emerald-400" />
            FPS Optimizer Studio
          </h1>
          <p className="text-xs text-slate-400 mt-1">
            Hardware-aware JVM tuning, Adoptium Java runtime management, FPS mod catalog &amp;
            Windows pre-launch tweaks.
          </p>
        </div>

        {systemSpecs && (
          <button
            onClick={() =>
              onApplyRecommended(
                systemSpecs.recommendedMcMemoryMb,
                systemSpecs.recommendedGcProfile
              )
            }
            className="hc-btn-primary"
          >
            <Sparkles className="w-4 h-4" />
            Apply Recommended ({formatMb(systemSpecs.recommendedMcMemoryMb)} •{" "}
            {getGcProfileMeta(systemSpecs.recommendedGcProfile).shortLabel})
          </button>
        )}
      </header>

      <div className="flex-1 overflow-y-auto px-7 py-6 space-y-6">
        {/* System Specs Row */}
        <section className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-4 gap-4">
          <div className="hc-card p-4">
            <div className="flex items-center gap-2 text-xs text-slate-400 mb-1.5">
              <Cpu className="w-4 h-4 text-cyan-400" />
              Processor
            </div>
            <div className="text-sm font-bold text-slate-100 truncate" title={systemSpecs?.cpuBrand}>
              {systemSpecs?.cpuBrand ?? "Detecting..."}
            </div>
            <div className="text-xs text-cyan-300 font-mono mt-1">
              {systemSpecs ? `${systemSpecs.cpuCores} Cores / ${systemSpecs.cpuThreads} Threads` : "—"}
            </div>
          </div>

          <div className="hc-card p-4">
            <div className="flex items-center gap-2 text-xs text-slate-400 mb-1.5">
              <MemoryStick className="w-4 h-4 text-emerald-400" />
              System Memory
            </div>
            <div className="text-sm font-bold text-slate-100 font-mono">
              {systemSpecs
                ? `${formatMb(systemSpecs.availableMemoryMb)} Free`
                : "Detecting..."}
            </div>
            <div className="text-xs text-slate-400 font-mono mt-1">
              Total: {systemSpecs ? formatMb(systemSpecs.totalMemoryMb) : "—"}
            </div>
          </div>

          <div className="hc-card p-4">
            <div className="flex items-center gap-2 text-xs text-slate-400 mb-1.5">
              <Zap className="w-4 h-4 text-amber-400" />
              Recommended MC RAM
            </div>
            <div className="text-lg font-bold text-emerald-400 font-mono">
              {systemSpecs ? formatMb(systemSpecs.recommendedMcMemoryMb) : "4 GB"}
            </div>
            <div className="text-[11px] text-slate-400 mt-0.5">
              Leaves safe headroom for Windows &amp; GPU drivers
            </div>
          </div>

          <div className="hc-card p-4">
            <div className="flex items-center gap-2 text-xs text-slate-400 mb-1.5">
              <ShieldCheck className="w-4 h-4 text-purple-400" />
              Recommended GC Profile
            </div>
            <div className="text-sm font-bold text-purple-300">
              {systemSpecs
                ? getGcProfileMeta(systemSpecs.recommendedGcProfile).label
                : "G1 Low-Latency"}
            </div>
            <div className="text-[11px] text-slate-400 mt-1">
              OS: {systemSpecs ? `${systemSpecs.osName} ${systemSpecs.osVersion}` : "Windows"}
            </div>
          </div>
        </section>

        {/* Interactive JVM Flag Generator */}
        <section className="hc-card p-5 space-y-4">
          <div className="flex items-center justify-between flex-wrap gap-2">
            <div>
              <h2 className="text-base font-bold text-slate-100">
                Interactive Client JVM Flag Generator
              </h2>
              <p className="text-xs text-slate-400">
                Benchmarked client GC presets with C2 JIT vectorization, native memory caps &amp;
                telemetry-only Java Agent.
              </p>
            </div>
            <label className="inline-flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
              <input
                type="checkbox"
                checked={useAgent}
                onChange={(e) => setUseAgent(e.target.checked)}
                className="rounded border-hyper-border bg-hyper-bg text-emerald-500"
              />
              Include HyperCraft Java Agent
            </label>
          </div>

          {/* Client C2 JIT & Engine Optimization Highlights */}
          <div className="flex items-center gap-2 flex-wrap">
            <span className="hc-badge bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
              C2 JIT Tuned (-XX:-DontCompileHugeMethods • VectorCmov)
            </span>
            <span className="hc-badge bg-cyan-500/15 text-cyan-300 border border-cyan-500/30">
              Native Memory Guard (MaxDirectMemorySize &amp; 512m CodeCache)
            </span>
            <span className="hc-badge bg-purple-500/15 text-purple-300 border border-purple-500/30">
              Zero-Hitch Telemetry Agent
            </span>
          </div>

          {/* Profile Cards */}
          <div className="grid grid-cols-2 lg:grid-cols-5 gap-2.5">
            {GC_PROFILES.map((prof) => {
              const meta = getGcProfileMeta(prof);
              const selected = gcProfile === prof;
              return (
                <button
                  key={prof}
                  onClick={() => setGcProfile(prof)}
                  className={`p-3 rounded-xl border text-left transition-all ${
                    selected
                      ? "bg-hyper-accent/15 border-hyper-accent shadow-glow"
                      : "bg-hyper-bg/60 border-hyper-border hover:border-slate-600"
                  }`}
                >
                  <div className="text-xs font-bold text-slate-100">{meta.label}</div>
                  <div className="text-[11px] text-slate-400 mt-1 leading-snug">{meta.tagline}</div>
                </button>
              );
            })}
          </div>

          {/* RAM Sliders */}
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 p-3.5 rounded-xl bg-hyper-bg/70 border border-hyper-border">
            <div className="space-y-1.5">
              <div className="flex justify-between text-xs">
                <span className="text-slate-300 font-medium">Min Heap (-Xms)</span>
                <span className="font-mono text-cyan-300 font-bold">{formatMb(minMem)}</span>
              </div>
              <input
                type="range"
                min={512}
                max={maxMem}
                step={256}
                value={Math.min(minMem, maxMem)}
                onChange={(e) => setMinMem(Number(e.target.value))}
                className="w-full hc-slider"
              />
            </div>
            <div className="space-y-1.5">
              <div className="flex justify-between text-xs">
                <span className="text-slate-300 font-medium">Max Heap (-Xmx)</span>
                <span className="font-mono text-emerald-400 font-bold">{formatMb(maxMem)}</span>
              </div>
              <input
                type="range"
                min={1024}
                max={maxSystemRam}
                step={512}
                value={maxMem}
                onChange={(e) => {
                  const val = Number(e.target.value);
                  setMaxMem(val);
                  if (minMem > val) setMinMem(val);
                }}
                className="w-full hc-slider"
              />
            </div>
          </div>

          {/* Live Copyable Flags Preview */}
          <div className="rounded-xl bg-[#06080d] border border-hyper-border p-4 space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                Generated JVM Arguments ({flagsResp?.flags.length ?? 0} flags)
              </span>
              <button
                onClick={() => {
                  if (!flagsResp) return;
                  navigator.clipboard.writeText(flagsResp.flags.join(" "));
                  setCopiedFlags(true);
                  setTimeout(() => setCopiedFlags(false), 1800);
                }}
                className="hc-btn-secondary py-1 px-2.5 text-xs"
              >
                {copiedFlags ? (
                  <>
                    <Check className="w-3.5 h-3.5 text-emerald-400" />
                    Copied
                  </>
                ) : (
                  <>
                    <Copy className="w-3.5 h-3.5" />
                    Copy Flags
                  </>
                )}
              </button>
            </div>
            <pre className="text-xs font-mono text-emerald-300/90 whitespace-pre-wrap break-all leading-relaxed select-text">
              {flagsResp ? flagsResp.flags.join(" ") : "Generating flags..."}
            </pre>
            {flagsResp?.explanation && (
              <p className="text-xs text-slate-400 pt-2 border-t border-hyper-border/60">
                {flagsResp.explanation}
              </p>
            )}
          </div>
        </section>

        {/* Java Runtime Manager + Pre-Launch Optimizer */}
        <div className="grid grid-cols-1 xl:grid-cols-2 gap-6">
          {/* Java Runtime Manager */}
          <section className="hc-card p-5 space-y-4">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Coffee className="w-5 h-5 text-amber-400" />
                <div>
                  <h2 className="text-base font-bold text-slate-100">Java Runtime Manager</h2>
                  <p className="text-xs text-slate-400">
                    MC 1.20.5+ needs Java 21 • MC 1.17–1.20.4 needs Java 17 • MC ≤1.16 needs Java 8
                  </p>
                </div>
              </div>
              <button onClick={loadJavas} className="hc-btn-secondary p-2" title="Rescan JDKs">
                <RefreshCw className={`w-4 h-4 ${loadingJava ? "animate-spin" : ""}`} />
              </button>
            </div>

            {/* 1-Click Adoptium Install Buttons */}
            <div className="grid grid-cols-3 gap-2">
              {[8, 17, 21].map((ver) => (
                <button
                  key={ver}
                  onClick={() => handleInstallAdoptium(ver)}
                  disabled={installingJdk !== null}
                  className="hc-btn-secondary py-2.5 text-xs flex-col gap-1 hover:border-emerald-500/40"
                >
                  {installingJdk === ver ? (
                    <Loader2 className="w-4 h-4 animate-spin text-emerald-400" />
                  ) : (
                    <Download className="w-4 h-4 text-emerald-400" />
                  )}
                  <span>Install JDK {ver}</span>
                </button>
              ))}
            </div>

            {/* Detected Installations */}
            <div className="space-y-2 max-h-56 overflow-y-auto">
              {javas.length === 0 ? (
                <div className="text-xs text-slate-500 p-4 text-center rounded-xl bg-hyper-bg border border-hyper-border">
                  No Java installations detected yet. Click an Adoptium button above to install.
                </div>
              ) : (
                javas.map((j) => (
                  <div
                    key={j.path}
                    className="p-3 rounded-xl bg-hyper-bg/80 border border-hyper-border flex items-center justify-between gap-3"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="hc-badge bg-emerald-500/15 text-emerald-300 border border-emerald-500/30 font-mono">
                          Java {j.majorVersion}
                        </span>
                        <span className="text-xs font-semibold text-slate-200 truncate">
                          {j.vendor} ({j.version})
                        </span>
                        {j.is64bit && (
                          <span className="text-[10px] px-1.5 py-0.5 rounded bg-hyper-panel text-cyan-300 font-mono">
                            64-bit
                          </span>
                        )}
                      </div>
                      <div className="text-[11px] text-slate-500 font-mono truncate mt-1">
                        {j.path}
                      </div>
                    </div>
                  </div>
                ))
              )}
            </div>
          </section>

          {/* Pre-Launch Windows Optimizer */}
          <section className="hc-card p-5 space-y-4">
            <div className="flex items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                <Wrench className="w-5 h-5 text-cyan-400" />
                <div>
                  <h2 className="text-base font-bold text-slate-100">Windows Pre-Launch Optimizer</h2>
                  <p className="text-xs text-slate-400">
                    Dedicated High-Performance GPU preference, Above-Normal scheduler priority &amp;
                    RAM headroom guard.
                  </p>
                </div>
              </div>
              <button
                onClick={handleTestPrelaunch}
                disabled={testingPrelaunch}
                className="hc-btn-primary text-xs shrink-0"
              >
                {testingPrelaunch ? (
                  <Loader2 className="w-4 h-4 animate-spin" />
                ) : (
                  <Zap className="w-4 h-4" />
                )}
                Run Check
              </button>
            </div>

            {prelaunchResult ? (
              <div className="p-4 rounded-xl bg-hyper-bg/80 border border-emerald-500/30 space-y-2.5">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-semibold text-emerald-300">Applied Tweaks</span>
                  {prelaunchResult.freedMemoryMb !== null && (
                    <span className="font-mono text-cyan-300">
                      Freed ~{prelaunchResult.freedMemoryMb} MB
                    </span>
                  )}
                </div>
                <ul className="space-y-1.5 text-xs text-slate-300">
                  {prelaunchResult.appliedTweaks.map((t, i) => (
                    <li key={i} className="flex items-start gap-2">
                      <Check className="w-3.5 h-3.5 text-emerald-400 shrink-0 mt-0.5" />
                      <span>{t}</span>
                    </li>
                  ))}
                </ul>
                {prelaunchResult.warnings.length > 0 && (
                  <div className="pt-2 border-t border-hyper-border text-xs text-amber-300 space-y-1">
                    {prelaunchResult.warnings.map((w, i) => (
                      <div key={i}>⚠ {w}</div>
                    ))}
                  </div>
                )}
              </div>
            ) : (
              <div className="p-5 rounded-xl bg-hyper-bg/60 border border-dashed border-hyper-border space-y-3 text-xs text-slate-400">
                <div className="flex items-center gap-2 flex-wrap">
                  <span className="hc-badge bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                    High-Performance GPU (DirectX Registry)
                  </span>
                  <span className="hc-badge bg-cyan-500/15 text-cyan-300 border border-cyan-500/30">
                    Above-Normal Process Scheduler
                  </span>
                </div>
                <p>
                  Click <strong className="text-slate-200">Run Check</strong> to register dedicated
                  NVIDIA/AMD GPU preference for Java, verify memory headroom, and clean stale temp
                  cache.
                </p>
              </div>
            )}
          </section>
        </div>

        {/* Recommended FPS Mods Catalog */}
        <section className="hc-card p-5 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <h2 className="text-base font-bold text-slate-100">Recommended FPS Mods Catalog</h2>
              <p className="text-xs text-slate-400">
                Curated high-impact optimization mods — quick-install directly to any instance.
              </p>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <select
                value={fpsLoader}
                onChange={(e) => setFpsLoader(e.target.value as ModLoader)}
                className="hc-select py-1.5 w-32 text-xs"
              >
                <option value="fabric">Fabric</option>
                <option value="quilt">Quilt</option>
                <option value="neoforge">NeoForge</option>
                <option value="forge">Forge</option>
              </select>
              <select
                value={fpsMcVersion}
                onChange={(e) => setFpsMcVersion(e.target.value)}
                className="hc-select py-1.5 w-28 text-xs"
              >
                <option value="1.21.4">1.21.4</option>
                <option value="1.21.1">1.21.1</option>
                <option value="1.20.4">1.20.4</option>
                <option value="1.20.1">1.20.1</option>
              </select>
              <select
                value={targetInstanceId}
                onChange={(e) => setTargetInstanceId(e.target.value)}
                className="hc-select py-1.5 w-48 text-xs"
              >
                {instances.length === 0 ? (
                  <option value="">No instances</option>
                ) : (
                  instances.map((inst) => (
                    <option key={inst.id} value={inst.id}>
                      → {inst.name}
                    </option>
                  ))
                )}
              </select>
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3">
            {fpsMods.map((mod) => (
              <div
                key={mod.slug}
                className="p-4 rounded-xl bg-hyper-bg/70 border border-hyper-border flex flex-col justify-between gap-3"
              >
                <div>
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-sm font-bold text-slate-100">{mod.name}</span>
                    <span className="hc-badge bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                      {mod.fpsImpact}
                    </span>
                  </div>
                  <div className="text-[11px] text-cyan-400 font-medium mt-0.5">{mod.category}</div>
                  <p className="text-xs text-slate-400 mt-1.5 leading-relaxed">{mod.description}</p>
                </div>

                <div className="flex items-center justify-between pt-2 border-t border-hyper-border/50">
                  <span className="text-[11px] text-slate-500 font-mono">{mod.slug}</span>
                  <button
                    onClick={() => handleQuickInstallFpsMod(mod)}
                    disabled={installingModSlug === mod.slug || !targetInstanceId}
                    className="hc-btn-secondary py-1 px-2.5 text-xs hover:border-emerald-500/50"
                  >
                    {installingModSlug === mod.slug ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Download className="w-3.5 h-3.5 text-emerald-400" />
                    )}
                    Install
                  </button>
                </div>
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}
