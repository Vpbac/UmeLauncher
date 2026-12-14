import { useEffect, useState } from "react";
import {
  Upload,
  Search,
  Download,
  Package,
  Layers,
  Loader2,
  CheckCircle2,
  AlertTriangle,
  FileArchive,
  Sparkles,
  ExternalLink,
  Gauge,
  Image as ImageIcon,
  Sun,
  Database,
} from "lucide-react";
import type {
  AssetType,
  Instance,
  LauncherSettings,
  ModLoader,
  ModpackImportResult,
  ModrinthSearchResult,
} from "../types/launcher";
import { api, type ImportProgressStage, type LiveImportState } from "../api/safeTauri";
import {
  extractErrorMessage,
  formatBytes,
  formatDownloads,
  getModpackFormatLabel,
} from "../utils/format";
import { useToast } from "../components/ToastProvider";
import { useI18n } from "../i18n";

interface DiscoverPageProps {
  instances: Instance[];
  settings: LauncherSettings | null;
  importState: LiveImportState | null;
  lastImportResult: ModpackImportResult | null;
  onStartLocalImport: (filePath: string, customName?: string | null) => Promise<void>;
  onStartModrinthModpackInstall: (projectId: string, title: string) => Promise<void>;
  onStartCurseForgeModpackInstall: (projectId: number, title: string) => Promise<void>;
  onOpenSettings: () => void;
  onOpenInstance: (instance: Instance) => void;
}

const MC_FILTER_VERSIONS = ["", "1.21.4", "1.21.1", "1.20.4", "1.20.1", "1.19.4", "1.18.2", "1.16.5"];
const LOADER_FILTERS: { value: "" | ModLoader; label: string }[] = [
  { value: "", label: "All Loaders" },
  { value: "fabric", label: "Fabric" },
  { value: "forge", label: "Forge" },
  { value: "neoforge", label: "NeoForge" },
  { value: "quilt", label: "Quilt" },
];

type BrowserProjectType = "modpack" | "mod" | AssetType;

const PROJECT_TYPE_OPTIONS: {
  id: BrowserProjectType;
  labelKey: string;
  icon: typeof Layers;
}[] = [
  { id: "modpack", labelKey: "discover.pack", icon: Layers },
  { id: "mod", labelKey: "discover.mod", icon: Package },
  { id: "resourcepack", labelKey: "discover.resourcepack", icon: ImageIcon },
  { id: "shader", labelKey: "discover.shader", icon: Sun },
  { id: "datapack", labelKey: "discover.datapack", icon: Database },
];

function projectTypeIcon(type: BrowserProjectType) {
  return PROJECT_TYPE_OPTIONS.find((t) => t.id === type)?.icon ?? Package;
}

function getStageMeta(stage: ImportProgressStage): {
  label: string;
  badgeClass: string;
} {
  switch (stage) {
    case "resolving":
      return {
        label: "Resolving Metadata",
        badgeClass: "bg-purple-500/15 text-purple-300 border border-purple-500/30",
      };
    case "downloading":
      return {
        label: "Downloading Mods",
        badgeClass: "bg-cyan-500/15 text-cyan-300 border border-cyan-500/30",
      };
    case "extracting":
      return {
        label: "Extracting Overrides",
        badgeClass: "bg-amber-500/15 text-amber-300 border border-amber-500/30",
      };
    case "finalizing":
      return {
        label: "Finalizing Instance",
        badgeClass: "bg-emerald-500/15 text-emerald-300 border border-emerald-500/30",
      };
    case "done":
      return {
        label: "Complete",
        badgeClass: "bg-emerald-500/20 text-emerald-300 border border-emerald-500/40",
      };
    default:
      return {
        label: stage ? String(stage).charAt(0).toUpperCase() + String(stage).slice(1) : "Processing",
        badgeClass: "bg-cyan-500/15 text-cyan-300 border border-cyan-500/30",
      };
  }
}

export function DiscoverPage({
  instances,
  settings,
  importState,
  lastImportResult,
  onStartLocalImport,
  onStartModrinthModpackInstall,
  onStartCurseForgeModpackInstall,
  onOpenSettings,
  onOpenInstance,
}: DiscoverPageProps) {
  const { notify } = useToast();
  const { t } = useI18n();

  // Importer form state
  const [customImportName, setCustomImportName] = useState("");
  const [manualPath, setManualPath] = useState("");

  // Live browser state (Modrinth + CurseForge)
  const [platform, setPlatform] = useState<"modrinth" | "curseforge">("modrinth");
  const [projectType, setProjectType] = useState<BrowserProjectType>("modpack");
  const [query, setQuery] = useState("");
  const [mcVersion, setMcVersion] = useState("");
  const [loader, setLoader] = useState<"" | ModLoader>("");
  const [results, setResults] = useState<ModrinthSearchResult[]>([]);
  const [totalHits, setTotalHits] = useState(0);
  const [searching, setSearching] = useState(false);
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [targetInstanceId, setTargetInstanceId] = useState<string>(instances[0]?.id ?? "");
  const [worlds, setWorlds] = useState<string[]>([]);
  const [targetWorld, setTargetWorld] = useState<string>("");
  const [loadingWorlds, setLoadingWorlds] = useState(false);

  const isImporting = Boolean(importState?.active);
  const hasCurseForgeKey = Boolean(settings?.curseforgeApiKey?.trim());
  const needsInstance = projectType !== "modpack";
  const needsWorld = projectType === "datapack";

  useEffect(() => {
    if (!targetInstanceId && instances.length > 0) {
      setTargetInstanceId(instances[0].id);
    }
  }, [instances, targetInstanceId]);

  // Load the selected instance's worlds whenever a datapack install target changes.
  useEffect(() => {
    if (!needsWorld || !targetInstanceId) {
      setWorlds([]);
      setTargetWorld("");
      return;
    }
    let cancelled = false;
    setLoadingWorlds(true);
    api
      .listInstanceWorlds(targetInstanceId)
      .then((list) => {
        if (cancelled) return;
        setWorlds(list);
        setTargetWorld((prev) => (prev && list.includes(prev) ? prev : list[0] ?? ""));
      })
      .catch(() => {
        if (!cancelled) setWorlds([]);
      })
      .finally(() => {
        if (!cancelled) setLoadingWorlds(false);
      });
    return () => {
      cancelled = true;
    };
  }, [needsWorld, targetInstanceId]);

  const runSearch = async (
    searchQuery = query,
    type = projectType,
    mc = mcVersion,
    ldr = loader,
    plat = platform
  ) => {
    // Avoid auto-erroring when switching to CurseForge without an API key and empty query
    if (plat === "curseforge" && !hasCurseForgeKey && !searchQuery.trim()) {
      setResults([]);
      setTotalHits(0);
      return;
    }

    setSearching(true);
    try {
      const res =
        plat === "curseforge"
          ? await api.searchCurseForge({
              query: searchQuery,
              projectType: type,
              mcVersion: mc || null,
              loader: ldr || null,
              limit: 18,
              offset: 0,
            })
          : await api.searchModrinth({
              query: searchQuery,
              projectType: type,
              mcVersion: mc || null,
              loader: ldr || null,
              limit: 18,
              offset: 0,
            });
      setResults(res.hits);
      setTotalHits(res.totalHits);
    } catch (err) {
      notify(plat === "curseforge" ? "CurseForge search failed" : "Modrinth search failed", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setSearching(false);
    }
  };

  useEffect(() => {
    runSearch(query, projectType, mcVersion, loader, platform);
  }, [projectType, mcVersion, loader, platform]);

  const handleImportFile = async (filePath: string) => {
    const trimmedName = customImportName.trim() || null;
    setCustomImportName("");
    setManualPath("");
    await onStartLocalImport(filePath, trimmedName);
  };

  const handlePickAndImport = async () => {
    try {
      const picked = await api.pickModpackFile();
      if (!picked) {
        if (manualPath.trim()) {
          await handleImportFile(manualPath.trim());
        } else {
          notify("Select a .mrpack or .zip file", {
            description: "Use the file picker in the desktop app or paste a local file path.",
            variant: "info",
          });
        }
        return;
      }
      await handleImportFile(picked);
    } catch (err) {
      notify("File picker error", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const handleInstallItem = async (item: ModrinthSearchResult) => {
    if (projectType === "modpack") {
      setInstallingId(item.projectId);
      try {
        if (platform === "curseforge") {
          const cfId = Number(item.projectId);
          if (!Number.isFinite(cfId) || cfId <= 0) {
            throw new Error(`Invalid CurseForge Project ID: ${item.projectId}`);
          }
          await onStartCurseForgeModpackInstall(cfId, item.title);
        } else {
          await onStartModrinthModpackInstall(item.projectId, item.title);
        }
      } finally {
        setInstallingId(null);
      }
      return;
    }

    if (!targetInstanceId) {
      notify("Create an instance first", {
        description: "Select a target instance to install this content into.",
        variant: "warning",
      });
      return;
    }
    if (needsWorld && !targetWorld) {
      notify(t("discover.worldRequired"), {
        description: "Datapacks are installed per-world. Choose a world in the dropdown.",
        variant: "warning",
      });
      return;
    }

    setInstallingId(item.projectId);
    try {
      const world = needsWorld ? targetWorld : null;
      const installed =
        platform === "curseforge"
          ? projectType === "mod"
            ? await api.installCurseForgeMod(targetInstanceId, Number(item.projectId), null)
            : await api.installCurseForgeAsset(
                targetInstanceId,
                Number(item.projectId),
                null,
                projectType,
                world
              )
          : projectType === "mod"
            ? await api.installModrinthMod(targetInstanceId, item.projectId, null)
            : await api.installModrinthAsset(
                targetInstanceId,
                item.projectId,
                null,
                projectType,
                world
              );
      const instName = instances.find((i) => i.id === targetInstanceId)?.name ?? "instance";
      notify(`Installed ${installed.name}`, {
        description: `Added to "${instName}"${world ? ` • ${world}` : ""}`,
        variant: "success",
      });
    } catch (err) {
      notify(`Failed to install ${item.title}`, {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setInstallingId(null);
    }
  };

  const progressPct =
    importState && importState.total > 0
      ? Math.min(100, Math.max(0, Math.round((importState.current / importState.total) * 100)))
      : importState?.stage === "done"
        ? 100
        : null;

  const speedMbPerSec =
    importState && importState.speedBytesPerSec > 0
      ? (importState.speedBytesPerSec / (1024 * 1024)).toFixed(2)
      : null;

  return (
    <div className="h-full flex flex-col overflow-hidden">
      {/* Header */}
      <header className="px-7 pt-6 pb-4 border-b border-hyper-border/70">
        <h1 className="text-2xl font-bold tracking-tight text-slate-100">
          {t("discover.title")}
        </h1>
        <p className="text-xs text-slate-400 mt-1">{t("discover.subtitle")}</p>
      </header>

      <div className="flex-1 overflow-y-auto px-7 py-6 space-y-6">
        {/* Prominent Import Modpack Card */}
        <section className="hc-card p-5 border-cyan-500/30 bg-gradient-to-br from-hyper-panel via-hyper-panel to-cyan-950/20">
          <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-5">
            <div className="space-y-2 max-w-2xl">
              <div className="inline-flex items-center gap-2 text-xs font-bold text-cyan-300">
                <FileArchive className="w-4 h-4" />
                Universal Modpack Importer (No Official Account Required)
              </div>
              <h2 className="text-lg font-bold text-slate-100">
                Import CurseForge, Modrinth, or SKlauncher Modpack
              </h2>
              <div className="flex items-center gap-2 flex-wrap pt-0.5">
                <span className="hc-badge bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                  Modrinth .mrpack
                </span>
                <span className="hc-badge bg-orange-500/15 text-orange-300 border border-orange-500/30">
                  CurseForge .zip
                </span>
                <span className="hc-badge bg-purple-500/15 text-purple-300 border border-purple-500/30">
                  SKlauncher / MultiMC .zip
                </span>
              </div>
            </div>

            <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-2.5 shrink-0">
              <input
                type="text"
                value={customImportName}
                onChange={(e) => setCustomImportName(e.target.value)}
                placeholder="Optional custom name..."
                className="hc-input sm:w-48"
              />
              <button
                onClick={handlePickAndImport}
                disabled={isImporting}
                className="hc-btn-primary py-2.5 px-5"
              >
                {isImporting ? (
                  <>
                    <Loader2 className="w-4 h-4 animate-spin" />
                    Importing...
                  </>
                ) : (
                  <>
                    <Upload className="w-4 h-4" />
                    Choose Archive File
                  </>
                )}
              </button>
            </div>
          </div>

          {/* Optional Direct Path Input */}
          <div className="mt-4 pt-3 border-t border-hyper-border/60 flex items-center gap-2">
            <input
              type="text"
              value={manualPath}
              onChange={(e) => setManualPath(e.target.value)}
              placeholder="Or paste full path to .mrpack / .zip file and click Import Path..."
              className="hc-input text-xs font-mono"
            />
            <button
              onClick={() => manualPath.trim() && handleImportFile(manualPath.trim())}
              disabled={isImporting || !manualPath.trim()}
              className="hc-btn-secondary shrink-0 text-xs"
            >
              Import Path
            </button>
          </div>

          {/* Live Non-Blocking Import Progress Bar */}
          {importState && importState.active && (
            <div className="mt-4 p-4 rounded-xl bg-hyper-bg/95 border border-cyan-500/40 space-y-2.5">
              <div className="flex items-center justify-between gap-3 flex-wrap">
                <div className="flex items-center gap-2.5 min-w-0">
                  <Loader2 className="w-4 h-4 animate-spin text-cyan-400 shrink-0" />
                  <span className="text-sm font-bold text-slate-100 truncate">
                    {importState.label}
                  </span>
                  <span className={`hc-badge ${getStageMeta(importState.stage).badgeClass}`}>
                    {getStageMeta(importState.stage).label}
                  </span>
                </div>

                <div className="flex items-center gap-3 text-xs font-mono text-slate-300 shrink-0">
                  {importState.total > 0 && (
                    <span>
                      <strong className="text-emerald-300">{importState.current}</strong> /{" "}
                      {importState.total}
                      {progressPct !== null ? ` (${progressPct}%)` : ""}
                    </span>
                  )}
                  {importState.bytesDownloaded > 0 && (
                    <span className="text-cyan-300">
                      {formatBytes(importState.bytesDownloaded)}
                    </span>
                  )}
                  {speedMbPerSec && (
                    <span className="inline-flex items-center gap-1 text-emerald-400">
                      <Gauge className="w-3.5 h-3.5" />
                      {speedMbPerSec} MB/s
                    </span>
                  )}
                </div>
              </div>

              {/* Progress Bar */}
              <div className="h-2.5 w-full rounded-full bg-hyper-panel overflow-hidden border border-hyper-border">
                {progressPct !== null ? (
                  <div
                    className="h-full rounded-full bg-gradient-to-r from-emerald-500 via-cyan-400 to-emerald-400 transition-all duration-200"
                    style={{ width: `${progressPct}%` }}
                  />
                ) : (
                  <div className="h-full w-1/3 rounded-full bg-gradient-to-r from-emerald-500 to-cyan-400 animate-pulse" />
                )}
              </div>

              {/* Current File / Status Message */}
              <div className="flex items-center justify-between gap-2 text-[11px] text-slate-400">
                <span className="font-mono truncate">
                  {importState.message || "Preparing modpack..."}
                </span>
                <span className="text-slate-500 shrink-0">
                  You can keep browsing while importing
                </span>
              </div>
            </div>
          )}

          {/* Import Result Summary */}
          {lastImportResult && !isImporting && (
            <div className="mt-4 p-4 rounded-xl bg-hyper-bg/90 border border-emerald-500/40 space-y-2.5">
              <div className="flex items-center justify-between gap-3 flex-wrap">
                <div className="flex items-center gap-2 text-emerald-300 font-semibold text-sm">
                  <CheckCircle2 className="w-4 h-4" />
                  Imported &ldquo;{lastImportResult.instance.name}&rdquo; (
                  {getModpackFormatLabel(lastImportResult.format)})
                </div>
                <button
                  onClick={() => onOpenInstance(lastImportResult.instance)}
                  className="hc-btn-secondary py-1 px-3 text-xs"
                >
                  Open Instance
                  <ExternalLink className="w-3 h-3" />
                </button>
              </div>
              <div className="flex items-center gap-4 text-xs text-slate-300">
                <span>
                  MC <strong className="font-mono">{lastImportResult.instance.mcVersion}</strong>
                </span>
                <span>•</span>
                <span>
                  <strong>{lastImportResult.modsInstalled}</strong> mods installed
                </span>
                <span>•</span>
                <span>
                  <strong>{lastImportResult.overridesCopied}</strong> override files copied
                </span>
              </div>
              {lastImportResult.warnings.length > 0 && (
                <div className="p-3 rounded-lg bg-amber-500/10 border border-amber-500/30 space-y-1">
                  <div className="flex items-center gap-1.5 text-xs font-semibold text-amber-300">
                    <AlertTriangle className="w-3.5 h-3.5" />
                    {lastImportResult.warnings.length} Import Warning(s)
                  </div>
                  <ul className="text-[11px] text-amber-200/80 list-disc pl-4 space-y-0.5 max-h-28 overflow-y-auto">
                    {lastImportResult.warnings.map((w, i) => (
                      <li key={i}>{w}</li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}
        </section>

        {/* Live Browser (Modrinth + CurseForge) */}
        <section className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-2">
              {/* Platform Switcher */}
              <div className="inline-flex p-1 rounded-xl bg-hyper-surface border border-hyper-border">
                <button
                  onClick={() => setPlatform("modrinth")}
                  className={`inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg text-xs font-semibold transition-all ${
                    platform === "modrinth"
                      ? "bg-emerald-500 text-slate-950 shadow"
                      : "text-slate-400 hover:text-slate-100"
                  }`}
                >
                  Modrinth
                </button>
                <button
                  onClick={() => setPlatform("curseforge")}
                  className={`inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg text-xs font-semibold transition-all ${
                    platform === "curseforge"
                      ? "bg-amber-500 text-slate-950 shadow"
                      : "text-slate-400 hover:text-slate-100"
                  }`}
                >
                  CurseForge
                </button>
              </div>

              <div className="inline-flex p-1 rounded-xl bg-hyper-surface border border-hyper-border flex-wrap">
                {PROJECT_TYPE_OPTIONS.map((option) => {
                  const Icon = option.icon;
                  const active = projectType === option.id;
                  return (
                    <button
                      key={option.id}
                      onClick={() => setProjectType(option.id)}
                      className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-semibold transition-all ${
                        active
                          ? "bg-hyper-accent text-slate-950 shadow"
                          : "text-slate-400 hover:text-slate-100"
                      }`}
                    >
                      <Icon className="w-3.5 h-3.5" />
                      {t(option.labelKey)}
                    </button>
                  );
                })}
              </div>
              <span className="text-xs text-slate-400">
                {totalHits > 0
                  ? `${totalHits.toLocaleString()} results on ${platform === "curseforge" ? "CurseForge" : "Modrinth"}`
                  : platform === "curseforge"
                    ? "CurseForge"
                    : "Modrinth"}
              </span>
            </div>

            {/* Target Instance / World Picker for non-modpack content */}
            {needsInstance && (
              <div className="flex items-center gap-2 flex-wrap">
                <span className="text-xs text-slate-400">{t("discover.installInto")}</span>
                <select
                  value={targetInstanceId}
                  onChange={(e) => setTargetInstanceId(e.target.value)}
                  className="hc-select py-1.5 w-52 text-xs"
                >
                  {instances.length === 0 ? (
                    <option value="">{t("discover.noInstances")}</option>
                  ) : (
                    instances.map((inst) => (
                      <option key={inst.id} value={inst.id}>
                        {inst.name} ({inst.mcVersion})
                      </option>
                    ))
                  )}
                </select>
                {needsWorld && (
                  <>
                    <span className="text-xs text-slate-400">{t("discover.world")}</span>
                    <select
                      value={targetWorld}
                      onChange={(e) => setTargetWorld(e.target.value)}
                      disabled={loadingWorlds || worlds.length === 0}
                      className="hc-select py-1.5 w-44 text-xs"
                    >
                      {loadingWorlds ? (
                        <option value="">Loading worlds...</option>
                      ) : worlds.length === 0 ? (
                        <option value="">{t("discover.worldRequired")}</option>
                      ) : (
                        worlds.map((world) => (
                          <option key={world} value={world}>
                            {world}
                          </option>
                        ))
                      )}
                    </select>
                  </>
                )}
              </div>
            )}
          </div>

          {platform === "curseforge" && !hasCurseForgeKey && (
            <div className="p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/30 flex flex-wrap items-center justify-between gap-3 text-xs">
              <div className="text-amber-200/90 leading-relaxed">
                <strong className="text-amber-300">CurseForge Direct Link (không cần key):</strong> Dán
                trực tiếp link CurseForge (vd. <span className="font-mono">https://www.curseforge.com/minecraft/mc-mods/jei</span>) hoặc Project ID vào ô tìm kiếm bên dưới để cài ngay. Muốn tìm theo từ khóa, nhập API key miễn phí trong Settings.
              </div>
              <button
                type="button"
                onClick={onOpenSettings}
                className="hc-btn-secondary py-1.5 px-3 text-xs shrink-0"
              >
                Open Settings
              </button>
            </div>
          )}

          {/* Search Bar & Filters */}
          <form
            onSubmit={(e) => {
              e.preventDefault();
              runSearch(query, projectType, mcVersion, loader, platform);
            }}
            className="flex flex-wrap items-center gap-2.5"
          >
            <div className="relative flex-1 min-w-[220px]">
              <Search className="w-4 h-4 text-slate-500 absolute left-3 top-2.5" />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={
                  platform === "curseforge"
                    ? hasCurseForgeKey
                      ? projectType === "modpack"
                        ? "Search CurseForge modpacks or paste CurseForge URL / Project ID..."
                        : "Search CurseForge content or paste CurseForge URL / Project ID..."
                      : "Paste CurseForge URL (e.g. https://www.curseforge.com/minecraft/mc-mods/jei) or Project ID..."
                    : projectType === "modpack"
                      ? "Search Modrinth modpacks (e.g. Fabulously Optimized, Cobblemon, Better MC)..."
                      : projectType === "mod"
                        ? "Search Modrinth mods (e.g. Sodium, Iris, Create, JEI)..."
                        : projectType === "resourcepack"
                          ? "Search Modrinth resource packs (e.g. Fresh Animations, Stay True)..."
                          : projectType === "shader"
                            ? "Search Modrinth shaders (e.g. Complementary, BSL, MakeUp)..."
                            : "Search Modrinth datapacks (e.g. Terralith, Incendium, Nullscape)..."
                }
                className="hc-input pl-9"
              />
            </div>

            <select
              value={mcVersion}
              onChange={(e) => setMcVersion(e.target.value)}
              className="hc-select w-36"
            >
              <option value="">All Versions</option>
              {MC_FILTER_VERSIONS.filter(Boolean).map((v) => (
                <option key={v} value={v}>
                  MC {v}
                </option>
              ))}
            </select>

            <select
              value={loader}
              onChange={(e) => setLoader(e.target.value as "" | ModLoader)}
              className={`hc-select w-36 ${projectType === "resourcepack" || projectType === "shader" || projectType === "datapack" ? "hidden" : ""}`}
            >
              {LOADER_FILTERS.map((l) => (
                <option key={l.label} value={l.value}>
                  {l.label}
                </option>
              ))}
            </select>

            <button type="submit" disabled={searching} className="hc-btn-primary">
              {searching ? <Loader2 className="w-4 h-4 animate-spin" /> : <Search className="w-4 h-4" />}
              Search
            </button>
          </form>

          {/* Results Grid */}
          {searching ? (
            <div className="py-16 flex items-center justify-center gap-2.5 text-sm text-slate-400">
              <Loader2 className="w-5 h-5 animate-spin text-emerald-400" />
              Querying {platform === "curseforge" ? "CurseForge" : "Modrinth"} catalog...
            </div>
          ) : results.length === 0 ? (
            <div className="py-14 text-center hc-card">
              <Sparkles className="w-7 h-7 text-slate-600 mx-auto mb-2" />
              <div className="text-sm font-semibold text-slate-300">No results found</div>
              <p className="text-xs text-slate-500 mt-1">
                Try clearing version or loader filters, or search another keyword.
              </p>
            </div>
          ) : (
            <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
              {results.map((item) => {
                const isInstalling = installingId === item.projectId;
                const disablePackBtn = projectType === "modpack" && isImporting;
                const TypeIcon = projectTypeIcon(projectType);
                return (
                  <div
                    key={item.projectId}
                    className="hc-card-hover p-4 flex flex-col justify-between gap-3"
                  >
                    <div className="flex items-start gap-3">
                      {item.iconUrl ? (
                        <img
                          src={item.iconUrl}
                          alt={item.title}
                          className="w-12 h-12 rounded-xl object-cover bg-hyper-bg border border-hyper-border shrink-0"
                        />
                      ) : (
                        <div className="w-12 h-12 rounded-xl bg-gradient-to-br from-emerald-500/20 to-cyan-500/20 border border-hyper-border flex items-center justify-center text-emerald-400 shrink-0">
                          <TypeIcon className="w-5 h-5" />
                        </div>
                      )}
                      <div className="min-w-0 flex-1">
                        <h3 className="text-sm font-bold text-slate-100 truncate">{item.title}</h3>
                        <div className="text-[11px] text-slate-400 flex items-center gap-2 mt-0.5">
                          <span className="truncate">by {item.author}</span>
                          <span>•</span>
                          <span className="inline-flex items-center gap-1 text-emerald-400 font-medium shrink-0">
                            <Download className="w-3 h-3" />
                            {formatDownloads(item.downloads)}
                          </span>
                        </div>
                      </div>
                    </div>

                    <p className="text-xs text-slate-400 line-clamp-2 leading-relaxed">
                      {item.description}
                    </p>

                    <div className="flex items-center justify-between gap-2 pt-2 border-t border-hyper-border/60">
                      <div className="flex items-center gap-1 flex-wrap min-w-0">
                        {item.categories.slice(0, 2).map((cat) => (
                          <span
                            key={cat}
                            className="text-[10px] px-1.5 py-0.5 rounded bg-hyper-bg text-slate-400 border border-hyper-border capitalize"
                          >
                            {cat}
                          </span>
                        ))}
                      </div>
                      <button
                        onClick={() => handleInstallItem(item)}
                        disabled={isInstalling || disablePackBtn}
                        className="hc-btn-primary py-1.5 px-3 text-xs shrink-0"
                      >
                        {isInstalling ? (
                          <>
                            <Loader2 className="w-3.5 h-3.5 animate-spin" />
                            Installing...
                          </>
                        ) : (
                          <>
                            <Download className="w-3.5 h-3.5" />
                            {projectType === "modpack"
                              ? t("discover.installPack")
                              : projectType === "mod"
                                ? t("discover.installMod")
                                : t("discover.installAsset")}
                          </>
                        )}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
