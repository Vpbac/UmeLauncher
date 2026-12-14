import { useState } from "react";
import {
  Play,
  Square,
  Plus,
  Search,
  LayoutGrid,
  List,
  Clock,
  Sliders,
  Upload,
  Zap,
  Boxes,
  FolderOpen,
  Sparkles,
} from "lucide-react";
import type { Account, Instance } from "../types/launcher";
import {
  formatMb,
  formatPlayTime,
  getGcProfileMeta,
  getLoaderMeta,
} from "../utils/format";

interface InstancesPageProps {
  instances: Instance[];
  runningMap: Record<string, { pid: number; startedAt: string }>;
  activeAccount: Account | null;
  onOpenCreate: () => void;
  onGoImport: () => void;
  onSelectInstance: (instance: Instance) => void;
  onLaunch: (instance: Instance) => void;
  onStop: (instance: Instance) => void;
  onOpenFolder: (instanceId: string) => void;
}

export function InstancesPage({
  instances,
  runningMap,
  activeAccount,
  onOpenCreate,
  onGoImport,
  onSelectInstance,
  onLaunch,
  onStop,
  onOpenFolder,
}: InstancesPageProps) {
  const [search, setSearch] = useState("");
  const [viewMode, setViewMode] = useState<"grid" | "list">("grid");

  const filtered = instances.filter((inst) => {
    if (!search.trim()) return true;
    const q = search.toLowerCase();
    return (
      inst.name.toLowerCase().includes(q) ||
      inst.mcVersion.toLowerCase().includes(q) ||
      inst.loader.toLowerCase().includes(q)
    );
  });

  const runningCount = Object.keys(runningMap).length;

  return (
    <div className="h-full flex flex-col overflow-hidden">
      {/* Header */}
      <header className="px-7 pt-6 pb-4 border-b border-hyper-border/70 flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight text-slate-100 flex items-center gap-2.5">
            Instances
            <span className="text-xs font-semibold px-2 py-0.5 rounded-full bg-hyper-panel border border-hyper-border text-slate-300">
              {instances.length}
            </span>
          </h1>
          <p className="text-xs text-slate-400 mt-1">
            Launch &amp; manage Minecraft profiles — Offline mode ready as{" "}
            <span className="text-emerald-400 font-semibold">
              {activeAccount?.username ?? "No account selected"}
            </span>
            {runningCount > 0 && (
              <span className="ml-2 text-cyan-400 font-semibold">
                • {runningCount} running
              </span>
            )}
          </p>
        </div>

        <div className="flex items-center gap-2.5">
          <button onClick={onGoImport} className="hc-btn-secondary">
            <Upload className="w-4 h-4 text-cyan-400" />
            Import Modpack
          </button>
          <button onClick={onOpenCreate} className="hc-btn-primary">
            <Plus className="w-4 h-4" />
            New Instance
          </button>
        </div>
      </header>

      {/* Toolbar */}
      <div className="px-7 py-3.5 flex items-center justify-between gap-3">
        <div className="relative max-w-sm flex-1">
          <Search className="w-4 h-4 text-slate-500 absolute left-3 top-2.5" />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search instances by name, version, loader..."
            className="hc-input pl-9"
          />
        </div>

        <div className="flex items-center gap-1 p-1 rounded-lg bg-hyper-surface border border-hyper-border">
          <button
            onClick={() => setViewMode("grid")}
            className={`p-1.5 rounded-md transition-colors ${
              viewMode === "grid"
                ? "bg-hyper-panel text-emerald-400"
                : "text-slate-400 hover:text-slate-200"
            }`}
            title="Grid view"
          >
            <LayoutGrid className="w-4 h-4" />
          </button>
          <button
            onClick={() => setViewMode("list")}
            className={`p-1.5 rounded-md transition-colors ${
              viewMode === "list"
                ? "bg-hyper-panel text-emerald-400"
                : "text-slate-400 hover:text-slate-200"
            }`}
            title="List view"
          >
            <List className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Content */}
      <div className="flex-1 overflow-y-auto px-7 pb-8">
        {filtered.length === 0 ? (
          <div className="mt-8 hc-card p-12 text-center max-w-xl mx-auto">
            <div className="w-14 h-14 rounded-2xl bg-hyper-accent/15 border border-hyper-accent/30 flex items-center justify-center mx-auto mb-4 text-emerald-400">
              <Boxes className="w-7 h-7" />
            </div>
            <h2 className="text-lg font-bold text-slate-100">
              {instances.length === 0 ? "No Instances Yet" : "No Matching Instances"}
            </h2>
            <p className="text-sm text-slate-400 mt-1.5 max-w-md mx-auto">
              Create a fresh Fabric/Forge/NeoForge/Vanilla profile or import any Modrinth,
              CurseForge, or SKlauncher modpack in one click.
            </p>
            <div className="mt-6 flex items-center justify-center gap-3">
              <button onClick={onOpenCreate} className="hc-btn-primary">
                <Plus className="w-4 h-4" />
                Create Instance
              </button>
              <button onClick={onGoImport} className="hc-btn-secondary">
                <Upload className="w-4 h-4 text-cyan-400" />
                Import Modpack
              </button>
            </div>
          </div>
        ) : viewMode === "grid" ? (
          <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
            {filtered.map((inst) => {
              const running = runningMap[inst.id];
              const loaderMeta = getLoaderMeta(inst.loader);
              const gcMeta = getGcProfileMeta(inst.gcProfile);

              return (
                <div
                  key={inst.id}
                  className={`hc-card-hover p-5 flex flex-col justify-between gap-4 relative overflow-hidden ${
                    running ? "border-emerald-500/50 shadow-glow" : ""
                  }`}
                >
                  {/* Top Info */}
                  <div>
                    <div className="flex items-start justify-between gap-3">
                      <div
                        onClick={() => onSelectInstance(inst)}
                        className="cursor-pointer min-w-0 flex-1"
                      >
                        <div className="flex items-center gap-2">
                          <h3 className="text-base font-bold text-slate-100 truncate hover:text-emerald-300 transition-colors">
                            {inst.name}
                          </h3>
                          {running && (
                            <span className="w-2 h-2 rounded-full bg-emerald-400 animate-ping shrink-0" />
                          )}
                        </div>
                        <div className="flex items-center gap-1.5 flex-wrap mt-2">
                          <span className="hc-badge bg-hyper-bg border border-hyper-border text-slate-200 font-mono">
                            {inst.mcVersion}
                          </span>
                          <span className={`hc-badge ${loaderMeta.badgeClass}`}>
                            {loaderMeta.label}
                          </span>
                          <span className={`hc-badge ${gcMeta.badgeClass}`}>
                            <Zap className="w-2.5 h-2.5" />
                            {gcMeta.shortLabel}
                          </span>
                        </div>
                      </div>

                      <button
                        onClick={() => onSelectInstance(inst)}
                        className="p-2 rounded-lg bg-hyper-surface border border-hyper-border text-slate-400 hover:text-slate-100 hover:border-slate-600 transition-colors shrink-0"
                        title="Manage Mods, Settings & Console"
                      >
                        <Sliders className="w-4 h-4" />
                      </button>
                    </div>

                    {/* Metadata Row */}
                    <div className="mt-4 pt-3 border-t border-hyper-border/60 flex items-center justify-between text-xs text-slate-400">
                      <span className="inline-flex items-center gap-1.5">
                        <Clock className="w-3.5 h-3.5 text-slate-500" />
                        {formatPlayTime(inst.playTimeSeconds)}
                      </span>
                      <span className="font-mono text-[11px] text-slate-400">
                        {formatMb(inst.maxMemoryMb ?? 4096)}
                      </span>
                      {inst.useHypercraftAgent && (
                        <span
                          className="inline-flex items-center gap-1 text-[11px] text-cyan-400"
                          title="UmeLauncher Java Agent Enabled"
                        >
                          <Sparkles className="w-3 h-3" />
                          Agent
                        </span>
                      )}
                    </div>
                  </div>

                  {/* Action Footer */}
                  <div className="flex items-center gap-2">
                    {running ? (
                      <button
                        onClick={() => onStop(inst)}
                        className="hc-btn-danger flex-1 py-2.5"
                      >
                        <Square className="w-4 h-4 fill-current" />
                        STOP (PID {running.pid})
                      </button>
                    ) : (
                      <button
                        onClick={() => onLaunch(inst)}
                        className="hc-btn-primary flex-1 py-2.5"
                      >
                        <Play className="w-4 h-4 fill-current" />
                        PLAY
                      </button>
                    )}
                    <button
                      onClick={() => onOpenFolder(inst.id)}
                      className="hc-btn-secondary px-3 py-2.5"
                      title="Open Game Folder"
                    >
                      <FolderOpen className="w-4 h-4" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        ) : (
          <div className="space-y-2.5">
            {filtered.map((inst) => {
              const running = runningMap[inst.id];
              const loaderMeta = getLoaderMeta(inst.loader);
              const gcMeta = getGcProfileMeta(inst.gcProfile);

              return (
                <div
                  key={inst.id}
                  className={`hc-card-hover px-4 py-3.5 flex items-center justify-between gap-4 ${
                    running ? "border-emerald-500/50" : ""
                  }`}
                >
                  <div
                    onClick={() => onSelectInstance(inst)}
                    className="flex items-center gap-4 min-w-0 flex-1 cursor-pointer"
                  >
                    <div className="w-10 h-10 rounded-xl bg-hyper-bg border border-hyper-border flex items-center justify-center text-emerald-400 font-bold text-xs shrink-0">
                      {inst.mcVersion.slice(0, 4)}
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span className="font-bold text-sm text-slate-100 truncate">
                          {inst.name}
                        </span>
                        <span className="hc-badge bg-hyper-bg border border-hyper-border text-slate-200 font-mono">
                          {inst.mcVersion}
                        </span>
                        <span className={`hc-badge ${loaderMeta.badgeClass}`}>
                          {loaderMeta.label}
                        </span>
                        <span className={`hc-badge ${gcMeta.badgeClass}`}>
                          {gcMeta.shortLabel}
                        </span>
                      </div>
                      <div className="text-xs text-slate-400 mt-0.5 flex items-center gap-3">
                        <span>Playtime: {formatPlayTime(inst.playTimeSeconds)}</span>
                        <span>•</span>
                        <span>RAM: {formatMb(inst.maxMemoryMb ?? 4096)}</span>
                        {inst.modpackSource && (
                          <>
                            <span>•</span>
                            <span className="text-cyan-400">{inst.modpackSource}</span>
                          </>
                        )}
                      </div>
                    </div>
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    <button
                      onClick={() => onSelectInstance(inst)}
                      className="hc-btn-secondary py-2 px-3 text-xs"
                    >
                      <Sliders className="w-3.5 h-3.5" />
                      Manage
                    </button>
                    {running ? (
                      <button
                        onClick={() => onStop(inst)}
                        className="hc-btn-danger py-2 px-4 text-xs"
                      >
                        <Square className="w-3.5 h-3.5 fill-current" />
                        STOP
                      </button>
                    ) : (
                      <button
                        onClick={() => onLaunch(inst)}
                        className="hc-btn-primary py-2 px-5 text-xs"
                      >
                        <Play className="w-3.5 h-3.5 fill-current" />
                        PLAY
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
