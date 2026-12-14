import { useEffect, useState } from "react";
import { X, Loader2, Sparkles, Cpu, Boxes, Check } from "lucide-react";
import type {
  CreateInstanceRequest,
  GcProfile,
  LauncherSettings,
  LoaderVersionInfo,
  McVersionInfo,
  ModLoader,
  SystemSpecs,
} from "../types/launcher";
import { api } from "../api/safeTauri";
import { extractErrorMessage, formatMb, getGcProfileMeta, getLoaderMeta } from "../utils/format";

interface CreateInstanceModalProps {
  open: boolean;
  onClose: () => void;
  onCreated: (req: CreateInstanceRequest) => Promise<void>;
  settings: LauncherSettings | null;
  systemSpecs: SystemSpecs | null;
}

const LOADERS: ModLoader[] = ["fabric", "vanilla", "forge", "neoforge", "quilt"];
const GC_PROFILES: GcProfile[] = ["g1LowLatency", "zgc", "aikar", "shenandoah"];

export function CreateInstanceModal({
  open,
  onClose,
  onCreated,
  settings,
  systemSpecs,
}: CreateInstanceModalProps) {
  const [name, setName] = useState("");
  const [mcVersions, setMcVersions] = useState<McVersionInfo[]>([]);
  const [includeSnapshots, setIncludeSnapshots] = useState(false);
  const [loadingMc, setLoadingMc] = useState(false);
  const [mcVersion, setMcVersion] = useState("1.21.4");
  const [loader, setLoader] = useState<ModLoader>("fabric");
  const [loaderVersions, setLoaderVersions] = useState<LoaderVersionInfo[]>([]);
  const [loadingLoader, setLoadingLoader] = useState(false);
  const [loaderVersion, setLoaderVersion] = useState<string>("");
  const [maxMemoryMb, setMaxMemoryMb] = useState<number>(
    settings?.defaultMaxMemoryMb ?? systemSpecs?.recommendedMcMemoryMb ?? 4096
  );
  const [autoMemory, setAutoMemory] = useState(true);
  const [gcProfile, setGcProfile] = useState<GcProfile>(
    settings?.defaultGcProfile ?? systemSpecs?.recommendedGcProfile ?? "g1LowLatency"
  );
  const [useAgent, setUseAgent] = useState<boolean>(settings?.enableHypercraftAgent ?? true);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setError(null);
    setAutoMemory(true);
    setMaxMemoryMb(settings?.defaultMaxMemoryMb ?? systemSpecs?.recommendedMcMemoryMb ?? 4096);
    setGcProfile(settings?.defaultGcProfile ?? systemSpecs?.recommendedGcProfile ?? "g1LowLatency");
    setUseAgent(settings?.enableHypercraftAgent ?? true);
  }, [open, settings, systemSpecs]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setLoadingMc(true);
    api
      .listMcVersions(includeSnapshots)
      .then((versions) => {
        if (cancelled) return;
        setMcVersions(versions);
        if (versions.length > 0 && !versions.some((v) => v.id === mcVersion)) {
          setMcVersion(versions[0].id);
        }
      })
      .catch((err) => {
        if (!cancelled) setError(extractErrorMessage(err));
      })
      .finally(() => {
        if (!cancelled) setLoadingMc(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, includeSnapshots]);

  useEffect(() => {
    if (!open || !mcVersion) return;
    if (loader === "vanilla") {
      setLoaderVersions([]);
      setLoaderVersion("");
      return;
    }
    let cancelled = false;
    setLoadingLoader(true);
    api
      .listLoaderVersions(loader, mcVersion)
      .then((vers) => {
        if (cancelled) return;
        setLoaderVersions(vers);
        const preferred = vers.find((v) => v.stable) ?? vers[0];
        setLoaderVersion(preferred?.version ?? "");
      })
      .catch(() => {
        if (!cancelled) {
          setLoaderVersions([]);
          setLoaderVersion("");
        }
      })
      .finally(() => {
        if (!cancelled) setLoadingLoader(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, loader, mcVersion]);

  if (!open) return null;

  const maxSystemRam = Math.max(1024, Math.min(32768, systemSpecs?.totalMemoryMb ?? 16384));
  const safeLimit = Math.max(1024, systemSpecs?.maxSafeMemoryMb ?? maxSystemRam);
  const recommendedMem = Math.min(
    systemSpecs?.recommendedMcMemoryMb ?? 4096,
    maxSystemRam
  );
  const effectiveMaxMem = autoMemory ? recommendedMem : Math.min(maxMemoryMb, maxSystemRam);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const finalName = name.trim() || `${getLoaderMeta(loader).label} ${mcVersion}`;
    setSubmitting(true);
    setError(null);
    try {
      await onCreated({
        name: finalName,
        mcVersion,
        loader,
        loaderVersion: loader === "vanilla" ? null : loaderVersion || null,
        maxMemoryMb: autoMemory ? null : effectiveMaxMem,
        gcProfile,
        useHypercraftAgent: useAgent,
      });
      setName("");
      onClose();
    } catch (err) {
      setError(extractErrorMessage(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-40 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-2xl bg-hyper-surface border border-hyper-border rounded-2xl shadow-2xl overflow-hidden flex flex-col max-h-[90vh]">
        {/* Header */}
        <div className="px-6 py-4 border-b border-hyper-border flex items-center justify-between bg-hyper-panel/60">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-hyper-accent/15 border border-hyper-accent/30 flex items-center justify-center text-emerald-400">
              <Boxes className="w-5 h-5" />
            </div>
            <div>
              <h2 className="text-base font-bold text-slate-100">Create New Instance</h2>
              <p className="text-xs text-slate-400">
                Configure Minecraft version, mod loader, and FPS optimization preset
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="p-1.5 rounded-lg text-slate-400 hover:text-slate-100 hover:bg-hyper-border/50 transition-colors"
          >
            <X className="w-5 h-5" />
          </button>
        </div>

        {/* Body */}
        <form onSubmit={handleSubmit} className="p-6 space-y-5 overflow-y-auto">
          {error && (
            <div className="p-3 rounded-xl bg-red-500/10 border border-red-500/30 text-xs text-red-300">
              {error}
            </div>
          )}

          {/* Instance Name */}
          <div>
            <label className="block text-xs font-semibold text-slate-300 mb-1.5">
              Instance Name
            </label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={`e.g. ${getLoaderMeta(loader).label} ${mcVersion} FPS`}
              className="hc-input"
              autoFocus
            />
          </div>

          {/* Minecraft Version + Snapshots */}
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
            <div>
              <div className="flex items-center justify-between mb-1.5">
                <label className="text-xs font-semibold text-slate-300">Minecraft Version</label>
                <label className="inline-flex items-center gap-1.5 text-[11px] text-slate-400 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={includeSnapshots}
                    onChange={(e) => setIncludeSnapshots(e.target.checked)}
                    className="rounded border-hyper-border bg-hyper-bg text-emerald-500 focus:ring-0"
                  />
                  Snapshots
                </label>
              </div>
              <div className="relative">
                <select
                  value={mcVersion}
                  onChange={(e) => setMcVersion(e.target.value)}
                  disabled={loadingMc}
                  className="hc-select"
                >
                  {mcVersions.length === 0 ? (
                    <option value={mcVersion}>{mcVersion}</option>
                  ) : (
                    mcVersions.map((v) => (
                      <option key={v.id} value={v.id}>
                        {v.id} {v.versionType !== "release" ? `(${v.versionType})` : ""}
                      </option>
                    ))
                  )}
                </select>
                {loadingMc && (
                  <Loader2 className="w-4 h-4 animate-spin text-emerald-400 absolute right-8 top-2.5" />
                )}
              </div>
            </div>

            {/* Loader Version */}
            <div>
              <label className="block text-xs font-semibold text-slate-300 mb-1.5">
                Loader Version
              </label>
              <div className="relative">
                <select
                  value={loaderVersion}
                  onChange={(e) => setLoaderVersion(e.target.value)}
                  disabled={loader === "vanilla" || loadingLoader}
                  className="hc-select disabled:opacity-50"
                >
                  {loader === "vanilla" ? (
                    <option value="">None (Vanilla)</option>
                  ) : loaderVersions.length === 0 ? (
                    <option value="">{loadingLoader ? "Loading..." : "Latest compatible"}</option>
                  ) : (
                    loaderVersions.map((lv) => (
                      <option key={lv.version} value={lv.version}>
                        {lv.version} {lv.stable ? "(Stable)" : "(Beta)"}
                      </option>
                    ))
                  )}
                </select>
                {loadingLoader && (
                  <Loader2 className="w-4 h-4 animate-spin text-cyan-400 absolute right-8 top-2.5" />
                )}
              </div>
            </div>
          </div>

          {/* Mod Loader Selector */}
          <div>
            <label className="block text-xs font-semibold text-slate-300 mb-2">Mod Loader</label>
            <div className="grid grid-cols-5 gap-2">
              {LOADERS.map((item) => {
                const meta = getLoaderMeta(item);
                const selected = loader === item;
                return (
                  <button
                    key={item}
                    type="button"
                    onClick={() => setLoader(item)}
                    className={`px-3 py-2.5 rounded-xl border text-xs font-semibold transition-all flex flex-col items-center gap-1 ${
                      selected
                        ? "bg-hyper-accent/15 border-hyper-accent text-emerald-300 shadow-glow"
                        : "bg-hyper-bg border-hyper-border text-slate-400 hover:text-slate-200 hover:border-slate-600"
                    }`}
                  >
                    <span className={`w-2 h-2 rounded-full ${meta.dotClass}`} />
                    {meta.label}
                  </button>
                );
              })}
            </div>
          </div>

          {/* RAM Allocation */}
          <div className="p-4 rounded-xl bg-hyper-bg/70 border border-hyper-border space-y-3">
            <div className="flex items-center justify-between gap-3">
              <div className="flex items-center gap-2 text-xs font-semibold text-slate-200">
                <Cpu className="w-4 h-4 text-cyan-400" />
                RAM Allocation
              </div>
              <label className="inline-flex items-center gap-2 text-[11px] font-semibold text-emerald-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={autoMemory}
                  onChange={(e) => {
                    const enabled = e.target.checked;
                    setAutoMemory(enabled);
                    if (!enabled) {
                      setMaxMemoryMb((prev) =>
                        Math.min(Math.max(prev, 1024), maxSystemRam)
                      );
                    }
                  }}
                  className="w-4 h-4 rounded border-hyper-border bg-hyper-bg text-emerald-500"
                />
                Auto (recommended)
              </label>
            </div>
            <div className="flex items-center justify-between text-[11px] text-slate-400">
              <span>Max RAM Allocation (-Xmx)</span>
              <span className="font-mono text-sm font-bold text-emerald-400">
                {formatMb(effectiveMaxMem)}
                {autoMemory ? " (auto)" : ""}
              </span>
            </div>
            <input
              type="range"
              min={1024}
              max={maxSystemRam}
              step={512}
              value={effectiveMaxMem}
              disabled={autoMemory}
              onChange={(e) => setMaxMemoryMb(Number(e.target.value))}
              className="w-full hc-slider disabled:cursor-not-allowed disabled:opacity-60"
            />
            <div className="flex justify-between text-[11px] text-slate-500 font-mono">
              <span>1 GB</span>
              <span>Recommended: {formatMb(recommendedMem)}</span>
              <span>{formatMb(maxSystemRam)}</span>
            </div>
            {!autoMemory && effectiveMaxMem > safeLimit && (
              <p className="text-[11px] text-amber-400 leading-snug">
                -Xmx đang cao hơn mức an toàn hiện tại ({formatMb(safeLimit)}). Vẫn cho phép,
                nhưng nên đóng bớt ứng dụng nền để tránh crash.
              </p>
            )}
          </div>

          {/* GC Profile Presets */}
          <div>
            <label className="block text-xs font-semibold text-slate-300 mb-2">
              JVM GC Performance Profile
            </label>
            <div className="grid grid-cols-2 gap-2.5">
              {GC_PROFILES.map((prof) => {
                const meta = getGcProfileMeta(prof);
                const selected = gcProfile === prof;
                return (
                  <button
                    key={prof}
                    type="button"
                    onClick={() => setGcProfile(prof)}
                    className={`p-3 rounded-xl border text-left transition-all ${
                      selected
                        ? "bg-hyper-accent/10 border-hyper-accent/60"
                        : "bg-hyper-bg/60 border-hyper-border hover:border-slate-600"
                    }`}
                  >
                    <div className="flex items-center justify-between">
                      <span className="text-xs font-bold text-slate-100">{meta.label}</span>
                      {selected && <Check className="w-3.5 h-3.5 text-emerald-400" />}
                    </div>
                    <p className="text-[11px] text-slate-400 mt-1 leading-snug">{meta.tagline}</p>
                  </button>
                );
              })}
            </div>
          </div>

          {/* HyperCraft Java Agent Toggle */}
          <label className="flex items-center justify-between p-3.5 rounded-xl bg-hyper-bg/70 border border-hyper-border cursor-pointer">
            <div className="flex items-center gap-3">
              <Sparkles className="w-4 h-4 text-emerald-400 shrink-0" />
              <div>
                <div className="text-xs font-semibold text-slate-100">
                  Attach UmeLauncher Java Agent
                </div>
                <div className="text-[11px] text-slate-400">
                  Enables live heap/GC/CPU telemetry &amp; safe soft-GC memory guard
                </div>
              </div>
            </div>
            <input
              type="checkbox"
              checked={useAgent}
              onChange={(e) => setUseAgent(e.target.checked)}
              className="w-4 h-4 rounded border-hyper-border bg-hyper-panel text-emerald-500 focus:ring-0"
            />
          </label>

          {/* Footer Buttons */}
          <div className="flex items-center justify-end gap-2.5 pt-2 border-t border-hyper-border">
            <button type="button" onClick={onClose} className="hc-btn-secondary">
              Cancel
            </button>
            <button type="submit" disabled={submitting} className="hc-btn-primary">
              {submitting ? (
                <>
                  <Loader2 className="w-4 h-4 animate-spin" />
                  Creating...
                </>
              ) : (
                <>
                  <Boxes className="w-4 h-4" />
                  Create Instance
                </>
              )}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
