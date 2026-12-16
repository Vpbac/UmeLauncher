import { useEffect, useRef, useState } from "react";
import {
  X,
  Play,
  Square,
  FolderOpen,
  Trash2,
  Package,
  Sliders,
  Terminal,
  Search,
  Zap,
  Loader2,
  Save,
  Copy,
  Activity,
  Cpu,
  HardDrive,
  RefreshCw,
  ArrowRight,
  ShieldAlert,
  Download,
  Link2,
  Upload,
  CheckCircle2,
  Server,
} from "lucide-react";
import type {
  GcProfile,
  InstalledMod,
  Instance,
  LogEntry,
  ModpackUpdateCheckResult,
  ModUpdateInfo,
  ServerModCheckResult,
  SystemSpecs,
  UpdateInstanceRequest,
} from "../types/launcher";
import { api, type TelemetrySnapshot } from "../api/safeTauri";
import {
  extractErrorMessage,
  formatBytes,
  formatMb,
  formatPlayTime,
  getGcProfileMeta,
  getLoaderMeta,
} from "../utils/format";
import { useToast } from "./ToastProvider";
import { useI18n } from "../i18n";

interface InstanceDetailDrawerProps {
  instance: Instance | null;
  onClose: () => void;
  isRunning: boolean;
  runningPid?: number;
  onLaunch: (instance: Instance) => void;
  onStop: (instance: Instance) => void;
  onUpdated: (updated: Instance) => void;
  onDeleted: (instanceId: string) => void;
  logs: LogEntry[];
  telemetry: TelemetrySnapshot | null;
  onClearLogs: (instanceId: string) => void;
  systemSpecs: SystemSpecs | null;
}

type DrawerTab = "mods" | "settings" | "console";

const GC_PROFILES: GcProfile[] = ["g1LowLatency", "zgc", "aikar", "shenandoah", "custom"];

export function InstanceDetailDrawer({
  instance,
  onClose,
  isRunning,
  runningPid,
  onLaunch,
  onStop,
  onUpdated,
  onDeleted,
  logs,
  telemetry,
  onClearLogs,
  systemSpecs,
}: InstanceDetailDrawerProps) {
  const { notify } = useToast();
  const { t } = useI18n();
  const [activeTab, setActiveTab] = useState<DrawerTab>("mods");

  // Mods state
  const [mods, setMods] = useState<InstalledMod[]>([]);
  const [loadingMods, setLoadingMods] = useState(false);
  const [modSearch, setModSearch] = useState("");
  const [installingFps, setInstallingFps] = useState(false);

  // Mod update-check state
  const [updates, setUpdates] = useState<ModUpdateInfo[]>([]);
  const [updateWarnings, setUpdateWarnings] = useState<string[]>([]);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [applyingUpdate, setApplyingUpdate] = useState<string | null>(null);
  const [updatingAll, setUpdatingAll] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<{
    done: number;
    total: number;
  } | null>(null);
  const [updatesChecked, setUpdatesChecked] = useState(false);

  // Modpack-level update state
  const [packCheck, setPackCheck] = useState<ModpackUpdateCheckResult | null>(null);
  const [checkingPack, setCheckingPack] = useState(false);
  const [packLinkInput, setPackLinkInput] = useState("");
  const [linkingPack, setLinkingPack] = useState(false);
  const [selectedPackVersionId, setSelectedPackVersionId] = useState<string>("");
  const [updatingPack, setUpdatingPack] = useState(false);
  const [packProgressMsg, setPackProgressMsg] = useState<string>("");

  // Server Mod Compatibility Check state
  const [serverIpInput, setServerIpInput] = useState("");
  const [checkingServer, setCheckingServer] = useState(false);
  const [serverCheck, setServerCheck] = useState<ServerModCheckResult | null>(null);
  const [installingMissingId, setInstallingMissingId] = useState<string | null>(null);

  // Settings form state
  const [editName, setEditName] = useState("");
  const [minMem, setMinMem] = useState(512);
  const [maxMem, setMaxMem] = useState(4096);
  const [autoMemory, setAutoMemory] = useState(true);
  const [gcProfile, setGcProfile] = useState<GcProfile>("g1LowLatency");
  const [javaPath, setJavaPath] = useState("");
  const [useAgent, setUseAgent] = useState(true);
  const [customResolution, setCustomResolution] = useState(false);
  const [resWidth, setResWidth] = useState(1280);
  const [resHeight, setResHeight] = useState(720);
  const [fullscreen, setFullscreen] = useState(false);
  const [jvmArgsText, setJvmArgsText] = useState("");
  const [savingSettings, setSavingSettings] = useState(false);

  // Console state
  const [logFilter, setLogFilter] = useState<"ALL" | "WARN" | "ERROR">("ALL");
  const logEndRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!instance) return;
    setEditName(instance.name);
    setAutoMemory(instance.maxMemoryMb === null);
    setMinMem(instance.minMemoryMb ?? 512);
    setMaxMem(instance.maxMemoryMb ?? systemSpecs?.recommendedMcMemoryMb ?? 4096);
    setGcProfile(instance.gcProfile);
    setJavaPath(instance.javaPath ?? "");
    setUseAgent(instance.useHypercraftAgent);
    const hasCustomRes =
      instance.resolutionWidth !== null || instance.resolutionHeight !== null;
    setCustomResolution(hasCustomRes);
    setResWidth(instance.resolutionWidth ?? 1280);
    setResHeight(instance.resolutionHeight ?? 720);
    setFullscreen(instance.fullscreen);
    setJvmArgsText(instance.jvmArgs.join(" "));
  }, [instance]);

  const loadMods = async (id: string) => {
    setLoadingMods(true);
    try {
      const list = await api.listInstanceMods(id);
      setMods(list);
    } catch (err) {
      notify("Failed to list mods", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setLoadingMods(false);
    }
  };

  useEffect(() => {
    if (!instance) return;
    setUpdates([]);
    setUpdateWarnings([]);
    setUpdatesChecked(false);
    setApplyingUpdate(null);
    setUpdatingAll(false);
    setUpdateProgress(null);
    setPackCheck(null);
    setPackLinkInput("");
    setSelectedPackVersionId("");
    setPackProgressMsg("");
    setServerCheck(null);
    setInstallingMissingId(null);
  }, [instance?.id]);

  useEffect(() => {
    if (instance && activeTab === "mods") {
      loadMods(instance.id);
    }
  }, [instance?.id, activeTab]);

  useEffect(() => {
    if (activeTab === "console") {
      logEndRef.current?.scrollIntoView({ behavior: "smooth" });
    }
  }, [logs.length, activeTab]);

  if (!instance) return null;

  const loaderMeta = getLoaderMeta(instance.loader);
  const maxSystemRam = Math.max(1024, Math.min(32768, systemSpecs?.totalMemoryMb ?? 16384));
  const safeLimit = Math.max(1024, systemSpecs?.maxSafeMemoryMb ?? maxSystemRam);
  const recommendedMem = Math.min(
    systemSpecs?.recommendedMcMemoryMb ?? 4096,
    maxSystemRam
  );
  const effectiveMaxMem = autoMemory ? recommendedMem : Math.min(maxMem, maxSystemRam);

  const handleToggleMod = async (mod: InstalledMod) => {
    try {
      const updated = await api.toggleInstanceMod(instance.id, mod.filename, !mod.enabled);
      setMods((prev) => prev.map((m) => (m.filename === mod.filename ? updated : m)));
    } catch (err) {
      notify("Failed to toggle mod", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const handleDeleteMod = async (mod: InstalledMod) => {
    try {
      await api.removeInstanceMod(instance.id, mod.filename);
      setMods((prev) => prev.filter((m) => m.filename !== mod.filename));
      notify(`Removed ${mod.name}`, { variant: "info" });
    } catch (err) {
      notify("Failed to remove mod", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const handleCheckUpdates = async () => {
    setCheckingUpdates(true);
    try {
      const res = await api.checkModUpdates(instance.id);
      setUpdates(res.updates);
      setUpdateWarnings(res.warnings);
      setUpdatesChecked(true);
      if (res.updates.length === 0) {
        notify(t("discover.noUpdates"), {
          description: `${res.checked} mod(s) checked.`,
          variant: "success",
        });
      } else {
        notify(`${res.updates.length} update(s) available`, {
          description: t("drawer.updateWarning"),
          variant: "info",
        });
      }
    } catch (err) {
      notify("Update check failed", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setCheckingUpdates(false);
    }
  };

  const applyUpdate = async (update: ModUpdateInfo) => {
    const installed = await api.applyModUpdate({
      instanceId: instance.id,
      currentFilename: update.filename,
      newFilename: update.newFilename,
      downloadUrls: update.downloadUrls,
      sha1: update.sha1,
    });
    setMods((prev) => prev.map((m) => (m.filename === update.filename ? installed : m)));
    setUpdates((prev) => prev.filter((u) => u.filename !== update.filename));
  };

  const handleApplyUpdate = async (update: ModUpdateInfo) => {
    const confirmed = window.confirm(
      `Update ${update.name}?\n\n` +
        `${update.filename} (v${update.currentVersion})\n→ ${update.newFilename} (v${update.latestVersion})\n\n` +
        `${t("drawer.updateWarning")}`
    );
    if (!confirmed) return;

    setApplyingUpdate(update.filename);
    try {
      await applyUpdate(update);
      notify(`Updated ${update.name}`, {
        description: `${update.currentVersion} → ${update.latestVersion}`,
        variant: "success",
      });
    } catch (err) {
      notify(`Failed to update ${update.name}`, {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setApplyingUpdate(null);
    }
  };

  const handleApplyAllUpdates = async () => {
    const pending = [...updates];
    if (pending.length === 0 || updatingAll) return;

    const confirmed = window.confirm(
      `${t("drawer.updateAllConfirm", { count: pending.length })}\n\n` +
        pending
          .map((u) => `• ${u.name}: v${u.currentVersion} → v${u.latestVersion}`)
          .join("\n") +
        `\n\n${t("drawer.updateWarning")}`
    );
    if (!confirmed) return;

    setUpdatingAll(true);
    let succeeded = 0;
    const failures: string[] = [];
    for (let i = 0; i < pending.length; i++) {
      const update = pending[i];
      setUpdateProgress({ done: i + 1, total: pending.length });
      setApplyingUpdate(update.filename);
      try {
        await applyUpdate(update);
        succeeded += 1;
      } catch (err) {
        failures.push(`${update.name}: ${extractErrorMessage(err)}`);
      }
    }
    setApplyingUpdate(null);
    setUpdatingAll(false);
    setUpdateProgress(null);

    if (failures.length === 0) {
      notify(t("drawer.updateAllDone", { count: succeeded }), {
        variant: "success",
      });
    } else {
      notify(t("drawer.updateAllPartial", { ok: succeeded, failed: failures.length }), {
        description: failures.join(" • "),
        variant: "warning",
      });
    }
  };

  const handleCheckModpackUpdate = async () => {
    setCheckingPack(true);
    try {
      const res = await api.checkModpackUpdate(instance.id);
      setPackCheck(res);
      if (res.availableVersions.length > 0) {
        setSelectedPackVersionId(res.availableVersions[0].versionId);
      }
      if (!res.linked) {
        notify("Chưa liên kết nguồn Modpack", {
          description: res.warning ?? undefined,
          variant: "warning",
        });
      } else if (res.hasUpdate && res.latestVersion) {
        notify(t("drawer.modpackNewAvailable", { version: res.latestVersion }), {
          variant: "info",
        });
      } else {
        notify(t("drawer.modpackUpToDate"), { variant: "success" });
      }
    } catch (err) {
      notify("Kiểm tra bản Modpack thất bại", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setCheckingPack(false);
    }
  };

  const handleLinkModpack = async () => {
    if (!packLinkInput.trim()) return;
    setLinkingPack(true);
    try {
      const updated = await api.linkInstanceModpack(instance.id, packLinkInput.trim());
      onUpdated(updated);
      setPackLinkInput("");
      notify("Đã liên kết nguồn Modpack", {
        description: updated.modpackSource ?? undefined,
        variant: "success",
      });
      // Automatically fetch available versions right after linking
      const res = await api.checkModpackUpdate(updated.id);
      setPackCheck(res);
      if (res.availableVersions.length > 0) {
        setSelectedPackVersionId(res.availableVersions[0].versionId);
      }
    } catch (err) {
      notify("Không liên kết được Modpack", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setLinkingPack(false);
    }
  };

  const handleUpdateModpackOnline = async () => {
    if (updatingPack) return;
    const chosen = packCheck?.availableVersions.find(
      (v) => v.versionId === selectedPackVersionId
    );
    const verLabel = chosen?.versionName ?? packCheck?.latestVersion ?? "latest";
    const confirmed = window.confirm(
      `Cập nhật Modpack "${instance.name}" sang phiên bản ${verLabel}?\n\n` +
        `• Bộ mod & config sẽ được đồng bộ đúng theo bản modpack mới.\n` +
        `• Worlds (saves), options.txt, servers.dat, minimap được giữ nguyên.\n` +
        `• Thư mục mods cũ được tự sao lưu vào .ume-modpack-backup.`
    );
    if (!confirmed) return;

    setUpdatingPack(true);
    setPackProgressMsg("Đang tải bản Modpack mới...");
    const unlisten = await api.listenEvent<{ message?: string; current?: number; total?: number }>(
      "import-progress",
      (ev) => {
        if (ev?.message) {
          const suffix =
            typeof ev.total === "number" && ev.total > 0
              ? ` (${ev.current ?? 0}/${ev.total})`
              : "";
          setPackProgressMsg(`${ev.message}${suffix}`);
        }
      }
    );
    try {
      const res = await api.updateInstanceModpackOnline(
        instance.id,
        selectedPackVersionId || null
      );
      onUpdated(res.instance);
      await loadMods(res.instance.id);
      setUpdates([]);
      setUpdatesChecked(false);
      notify("Cập nhật Modpack thành công", {
        description: `Đã cài ${res.modsInstalled} mod (${res.overridesApplied} file config/override). Worlds & cấu hình được giữ nguyên.`,
        variant: "success",
      });
      // Refresh version check state
      const refreshed = await api.checkModpackUpdate(res.instance.id).catch(() => null);
      if (refreshed) setPackCheck(refreshed);
    } catch (err) {
      notify("Cập nhật Modpack thất bại", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      unlisten();
      setUpdatingPack(false);
      setPackProgressMsg("");
    }
  };

  const handleUpdateModpackFromFile = async () => {
    if (updatingPack) return;
    const filePath = await api.pickModpackFile();
    if (!filePath) return;

    const confirmed = window.confirm(
      `Cập nhật Modpack "${instance.name}" từ file:\n${filePath}\n\n` +
        `• Bộ mod & config sẽ được đồng bộ đúng theo file modpack mới.\n` +
        `• Worlds (saves), options.txt, servers.dat, minimap được giữ nguyên.\n` +
        `• Thư mục mods cũ được tự sao lưu vào .ume-modpack-backup.`
    );
    if (!confirmed) return;

    setUpdatingPack(true);
    setPackProgressMsg("Đang đọc và cập nhật từ file Modpack...");
    const unlisten = await api.listenEvent<{ message?: string; current?: number; total?: number }>(
      "import-progress",
      (ev) => {
        if (ev?.message) {
          const suffix =
            typeof ev.total === "number" && ev.total > 0
              ? ` (${ev.current ?? 0}/${ev.total})`
              : "";
          setPackProgressMsg(`${ev.message}${suffix}`);
        }
      }
    );
    try {
      const res = await api.updateInstanceModpackFromFile(instance.id, filePath);
      onUpdated(res.instance);
      await loadMods(res.instance.id);
      setUpdates([]);
      setUpdatesChecked(false);
      notify("Cập nhật Modpack từ file thành công", {
        description: `Đã cài ${res.modsInstalled} mod (${res.overridesApplied} file config/override).`,
        variant: "success",
      });
    } catch (err) {
      notify("Cập nhật Modpack từ file thất bại", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      unlisten();
      setUpdatingPack(false);
      setPackProgressMsg("");
    }
  };

  const handleCheckServerMods = async () => {
    if (!serverIpInput.trim() || checkingServer) return;
    setCheckingServer(true);
    try {
      const res = await api.checkServerMods(instance.id, serverIpInput.trim());
      setServerCheck(res);
      if (res.readyToJoin) {
        notify("Đủ mod để vào server!", {
          description: `${res.serverAddress} (${res.serverModCount} mod)`,
          variant: "success",
        });
      } else if (res.serverExposesMods) {
        notify("Phát hiện mod thiếu / lệch phiên bản", {
          description: `Thiếu ${res.missingMods.length} mod, lệch bản ${res.versionMismatches.length} mod.`,
          variant: "warning",
        });
      }
    } catch (err) {
      notify("Không kiểm tra được server", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setCheckingServer(false);
    }
  };

  const handleQuickInstallMissingMod = async (modId: string) => {
    setInstallingMissingId(modId);
    try {
      const search = await api.searchModrinth({
        query: modId,
        projectType: "mod",
        mcVersion: instance.mcVersion,
        loader: instance.loader,
        limit: 5,
      });
      const exact =
        search.hits.find(
          (h) =>
            h.slug.toLowerCase() === modId.toLowerCase() ||
            h.slug.toLowerCase().replace(/[-_]/g, "") === modId.toLowerCase().replace(/[-_]/g, "")
        ) ?? search.hits[0];
      if (!exact) {
        notify(`Không tìm thấy '${modId}' trên Modrinth`, {
          description: "Mod này có thể chỉ có trên CurseForge — hãy tải thủ công ở mục Discover.",
          variant: "warning",
        });
        return;
      }
      await api.installModrinthMod(instance.id, exact.projectId, null);
      await loadMods(instance.id);
      notify(`Đã cài ${exact.title}`, { variant: "success" });
      if (serverIpInput.trim()) {
        const refreshed = await api.checkServerMods(instance.id, serverIpInput.trim()).catch(() => null);
        if (refreshed) setServerCheck(refreshed);
      }
    } catch (err) {
      notify(`Không cài được ${modId}`, {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setInstallingMissingId(null);
    }
  };

  const handleInstallFpsPack = async () => {
    setInstallingFps(true);
    try {
      const installed = await api.installFpsModPack(instance.id);
      notify("FPS Boost Pack Installed!", {
        description: `Installed ${installed.length} optimization mods for ${instance.mcVersion} (${loaderMeta.label}).`,
        variant: "success",
      });
      await loadMods(instance.id);
    } catch (err) {
      notify("FPS Pack installation failed", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setInstallingFps(false);
    }
  };

  const handleSaveSettings = async (e: React.FormEvent) => {
    e.preventDefault();
    setSavingSettings(true);
    try {
      const req: UpdateInstanceRequest = {
        id: instance.id,
        name: editName.trim() || instance.name,
        minMemoryMb: autoMemory ? null : Math.min(minMem, effectiveMaxMem),
        maxMemoryMb: autoMemory ? null : effectiveMaxMem,
        gcProfile,
        javaPath: javaPath.trim() ? javaPath.trim() : null,
        useHypercraftAgent: useAgent,
        resolutionWidth: customResolution ? (resWidth > 0 ? resWidth : 1280) : null,
        resolutionHeight: customResolution ? (resHeight > 0 ? resHeight : 720) : null,
        fullscreen,
        jvmArgs: jvmArgsText
          .split(/\s+/)
          .map((s) => s.trim())
          .filter(Boolean),
      };
      const updated = await api.updateInstance(req);
      onUpdated(updated);
      notify("Instance settings saved", { variant: "success" });
    } catch (err) {
      notify("Failed to save settings", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setSavingSettings(false);
    }
  };

  const handleDeleteInstance = async () => {
    if (!window.confirm(`Delete instance "${instance.name}"? This cannot be undone.`)) return;
    try {
      await api.deleteInstance(instance.id);
      onDeleted(instance.id);
      onClose();
      notify(`Deleted "${instance.name}"`, { variant: "info" });
    } catch (err) {
      notify("Failed to delete instance", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const filteredMods = mods.filter((m) => {
    if (!modSearch.trim()) return true;
    const q = modSearch.toLowerCase();
    return (
      m.name.toLowerCase().includes(q) ||
      m.filename.toLowerCase().includes(q) ||
      (m.modId?.toLowerCase().includes(q) ?? false)
    );
  });

  const filteredLogs = logs.filter((entry) => {
    if (logFilter === "ALL") return true;
    const lvl = entry.level.toUpperCase();
    if (logFilter === "ERROR") return lvl.includes("ERR") || lvl.includes("FATAL");
    return lvl.includes("WARN") || lvl.includes("ERR") || lvl.includes("FATAL");
  });

  return (
    <div className="fixed inset-0 z-40 bg-black/60 backdrop-blur-sm flex justify-end">
      <div className="w-full max-w-3xl h-full bg-hyper-surface border-l border-hyper-border shadow-2xl flex flex-col">
        {/* Drawer Header */}
        <div className="px-6 py-4 border-b border-hyper-border bg-hyper-panel/70 flex items-center justify-between gap-4">
          <div className="min-w-0">
            <div className="flex items-center gap-2 flex-wrap">
              <h2 className="text-lg font-bold text-slate-100 truncate">{instance.name}</h2>
              <span className="hc-badge bg-hyper-bg border border-hyper-border text-slate-200 font-mono">
                MC {instance.mcVersion}
              </span>
              <span className={`hc-badge ${loaderMeta.badgeClass}`}>
                {loaderMeta.label}
                {instance.loaderVersion ? ` ${instance.loaderVersion}` : ""}
              </span>
              {isRunning && (
                <span className="hc-badge bg-emerald-500/20 text-emerald-300 border border-emerald-500/40 animate-pulse">
                  RUNNING {runningPid ? `• PID ${runningPid}` : ""}
                </span>
              )}
            </div>
            <div className="text-xs text-slate-400 mt-1 flex items-center gap-3">
              <span>Playtime: {formatPlayTime(instance.playTimeSeconds)}</span>
              <span>•</span>
              <span>GC: {getGcProfileMeta(instance.gcProfile).label}</span>
              <span>•</span>
              <span>RAM: {formatMb(instance.maxMemoryMb ?? 4096)}</span>
            </div>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            {isRunning ? (
              <button onClick={() => onStop(instance)} className="hc-btn-danger py-2 px-3.5">
                <Square className="w-3.5 h-3.5 fill-current" />
                Stop
              </button>
            ) : (
              <button onClick={() => onLaunch(instance)} className="hc-btn-primary py-2 px-4">
                <Play className="w-3.5 h-3.5 fill-current" />
                Play
              </button>
            )}
            <button
              onClick={() => api.openInstanceFolder(instance.id)}
              className="hc-btn-secondary p-2"
              title="Open Instance Folder"
            >
              <FolderOpen className="w-4 h-4" />
            </button>
            <button
              onClick={handleDeleteInstance}
              className="hc-btn-secondary p-2 hover:text-red-400 hover:border-red-500/40"
              title="Delete Instance"
            >
              <Trash2 className="w-4 h-4" />
            </button>
            <button
              onClick={onClose}
              className="p-2 rounded-lg text-slate-400 hover:text-slate-100 hover:bg-hyper-border/50"
            >
              <X className="w-5 h-5" />
            </button>
          </div>
        </div>

        {/* Tabs */}
        <div className="px-6 pt-3 border-b border-hyper-border flex items-center gap-1 bg-hyper-surface">
          {[
            { id: "mods" as const, label: "Mods", icon: Package, badge: mods.length },
            { id: "settings" as const, label: "Settings", icon: Sliders },
            {
              id: "console" as const,
              label: "Live Console & Telemetry",
              icon: Terminal,
              badge: isRunning ? "LIVE" : undefined,
            },
          ].map((tab) => {
            const Icon = tab.icon;
            const active = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                onClick={() => setActiveTab(tab.id)}
                className={`inline-flex items-center gap-2 px-4 py-2.5 text-xs font-semibold border-b-2 transition-colors ${
                  active
                    ? "border-hyper-accent text-emerald-300"
                    : "border-transparent text-slate-400 hover:text-slate-200"
                }`}
              >
                <Icon className="w-3.5 h-3.5" />
                {tab.label}
                {tab.badge !== undefined && (
                  <span
                    className={`px-1.5 py-0.5 rounded text-[10px] font-bold ${
                      tab.badge === "LIVE"
                        ? "bg-emerald-500/20 text-emerald-300"
                        : "bg-hyper-panel text-slate-300"
                    }`}
                  >
                    {tab.badge}
                  </span>
                )}
              </button>
            );
          })}
        </div>

        {/* Tab Body */}
        <div className="flex-1 overflow-y-auto p-6">
          {/* MODS TAB */}
          {activeTab === "mods" && (
            <div className="space-y-4">
              {/* Modpack-Level Version Update Card */}
              <div className="p-4 rounded-xl bg-gradient-to-r from-indigo-500/12 via-cyan-500/8 to-hyper-panel border border-indigo-500/30 space-y-3">
                <div className="flex flex-col sm:flex-row sm:items-start justify-between gap-3">
                  <div className="flex items-start gap-3 min-w-0">
                    <div className="w-9 h-9 rounded-lg bg-indigo-500/20 border border-indigo-500/30 flex items-center justify-center text-indigo-300 shrink-0">
                      <Package className="w-5 h-5" />
                    </div>
                    <div className="min-w-0">
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="text-sm font-bold text-slate-100">
                          {t("drawer.modpackUpdateTitle")}
                        </span>
                        {instance.modpackPlatform && (
                          <span className="text-[10px] font-bold uppercase px-1.5 py-0.5 rounded bg-indigo-500/20 text-indigo-300 border border-indigo-500/30">
                            {instance.modpackPlatform}
                          </span>
                        )}
                        {instance.modpackVersion && (
                          <span className="text-[11px] font-mono text-cyan-300">
                            v{instance.modpackVersion}
                          </span>
                        )}
                      </div>
                      <p className="text-xs text-slate-400 mt-0.5 leading-relaxed">
                        {t("drawer.modpackUpdateDesc")}
                      </p>
                    </div>
                  </div>
                  <div className="flex items-center gap-2 shrink-0 flex-wrap">
                    <button
                      type="button"
                      onClick={handleCheckModpackUpdate}
                      disabled={checkingPack || updatingPack}
                      className="hc-btn-secondary text-xs"
                    >
                      {checkingPack ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <RefreshCw className="w-3.5 h-3.5" />
                      )}
                      {t("drawer.modpackCheckBtn")}
                    </button>
                    <button
                      type="button"
                      onClick={handleUpdateModpackFromFile}
                      disabled={updatingPack}
                      className="hc-btn-secondary text-xs"
                    >
                      <Upload className="w-3.5 h-3.5" />
                      {t("drawer.modpackFromFileBtn")}
                    </button>
                  </div>
                </div>

                {/* Inline Link Input if instance is not yet linked to a CurseForge/Modrinth Project ID */}
                {(!instance.modpackProjectId || (packCheck && !packCheck.linked)) && (
                  <div className="flex items-center gap-2 pt-1">
                    <div className="relative flex-1">
                      <Link2 className="w-3.5 h-3.5 text-slate-500 absolute left-3 top-2.5" />
                      <input
                        type="text"
                        value={packLinkInput}
                        onChange={(e) => setPackLinkInput(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") handleLinkModpack();
                        }}
                        placeholder={t("drawer.modpackLinkPlaceholder")}
                        className="hc-input pl-8 text-xs"
                      />
                    </div>
                    <button
                      type="button"
                      onClick={handleLinkModpack}
                      disabled={linkingPack || !packLinkInput.trim()}
                      className="hc-btn-primary text-xs shrink-0"
                    >
                      {linkingPack ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Link2 className="w-3.5 h-3.5" />
                      )}
                      {t("drawer.modpackLinkBtn")}
                    </button>
                  </div>
                )}

                {/* Available Modpack Versions Selector */}
                {packCheck?.linked && packCheck.availableVersions.length > 0 && (
                  <div className="flex flex-col sm:flex-row sm:items-center gap-2 pt-1 border-t border-white/5">
                    <div className="flex items-center gap-2 text-xs shrink-0">
                      {packCheck.hasUpdate ? (
                        <span className="text-emerald-300 font-semibold">
                          {t("drawer.modpackNewAvailable", {
                            version: packCheck.latestVersion ?? "",
                          })}
                        </span>
                      ) : (
                        <span className="text-slate-300 inline-flex items-center gap-1">
                          <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400" />
                          {t("drawer.modpackUpToDate")}
                        </span>
                      )}
                    </div>
                    <select
                      value={selectedPackVersionId}
                      onChange={(e) => setSelectedPackVersionId(e.target.value)}
                      disabled={updatingPack}
                      className="hc-input text-xs flex-1 py-1.5"
                    >
                      {packCheck.availableVersions.map((ver) => (
                        <option key={ver.versionId} value={ver.versionId}>
                          {ver.versionName}
                          {ver.mcVersions.length > 0 ? ` (MC ${ver.mcVersions.slice(0, 2).join(", ")})` : ""}
                          {ver.releaseType !== "release" ? ` [${ver.releaseType}]` : ""}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      onClick={handleUpdateModpackOnline}
                      disabled={updatingPack || !selectedPackVersionId}
                      className="hc-btn-primary text-xs shrink-0"
                    >
                      {updatingPack ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Download className="w-3.5 h-3.5" />
                      )}
                      {updatingPack ? t("drawer.modpackUpdating") : t("drawer.modpackApplyBtn")}
                    </button>
                  </div>
                )}

                {updatingPack && packProgressMsg && (
                  <div className="text-xs text-cyan-300 flex items-center gap-2 pt-1">
                    <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
                    <span className="truncate">{packProgressMsg}</span>
                  </div>
                )}
              </div>

              {/* Server Mod Compatibility Checker */}
              <div className="p-4 rounded-xl bg-gradient-to-r from-cyan-500/10 via-sky-500/8 to-hyper-panel border border-cyan-500/30 space-y-3">
                <div className="flex items-start gap-3">
                  <div className="w-9 h-9 rounded-lg bg-cyan-500/20 border border-cyan-500/30 flex items-center justify-center text-cyan-300 shrink-0">
                    <Server className="w-5 h-5" />
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="text-sm font-bold text-slate-100">
                      Kiểm tra Mod còn thiếu để vào Server
                    </div>
                    <p className="text-xs text-slate-400 mt-0.5">
                      Nhập IP:Port của server Forge/NeoForge để đối chiếu trực tiếp danh sách mod thiếu hoặc lệch phiên bản.
                    </p>
                  </div>
                </div>

                <div className="flex items-center gap-2">
                  <input
                    type="text"
                    value={serverIpInput}
                    onChange={(e) => setServerIpInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") handleCheckServerMods();
                    }}
                    placeholder="Nhập IP server (vd: play.myserver.vn:25565)..."
                    className="hc-input text-xs flex-1"
                  />
                  <button
                    type="button"
                    onClick={handleCheckServerMods}
                    disabled={checkingServer || !serverIpInput.trim()}
                    className="hc-btn-primary text-xs shrink-0"
                  >
                    {checkingServer ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Server className="w-3.5 h-3.5" />
                    )}
                    {checkingServer ? "Đang ping..." : "Kiểm tra Server"}
                  </button>
                </div>

                {serverCheck && (
                  <div className="pt-2 border-t border-white/5 space-y-2.5">
                    <div className="flex items-center justify-between flex-wrap gap-2 text-xs">
                      <span className="text-slate-200 font-semibold">
                        {serverCheck.serverAddress}
                        {serverCheck.serverVersion ? ` • ${serverCheck.serverVersion}` : ""}
                        {serverCheck.playersOnline !== null && serverCheck.playersMax !== null
                          ? ` • ${serverCheck.playersOnline}/${serverCheck.playersMax} người chơi`
                          : ""}
                      </span>
                      {serverCheck.readyToJoin ? (
                        <span className="hc-badge bg-emerald-500/20 text-emerald-300 border border-emerald-500/40">
                          <CheckCircle2 className="w-3 h-3" />
                          Sẵn sàng vào server
                        </span>
                      ) : serverCheck.serverExposesMods ? (
                        <span className="hc-badge bg-amber-500/20 text-amber-300 border border-amber-500/40">
                          Thiếu {serverCheck.missingMods.length} • Lệch bản {serverCheck.versionMismatches.length}
                        </span>
                      ) : null}
                    </div>

                    {serverCheck.note && (
                      <p className="text-xs text-slate-300">{serverCheck.note}</p>
                    )}

                    {serverCheck.missingMods.length > 0 && (
                      <div className="space-y-1.5 max-h-48 overflow-y-auto pr-1">
                        <div className="text-[11px] font-bold text-rose-300 uppercase">
                          Mod bắt buộc thiếu để vào Server ({serverCheck.missingMods.length})
                        </div>
                        {serverCheck.missingMods.map((m) => (
                          <div
                            key={m.modId}
                            className="flex items-center justify-between gap-2 px-3 py-2 rounded-lg bg-rose-500/10 border border-rose-500/25 text-xs"
                          >
                            <div className="min-w-0">
                              <span className="font-mono font-semibold text-slate-100">{m.modId}</span>
                              <span className="text-slate-400 ml-2">server: {m.serverVersion}</span>
                              {m.disabledFilename && (
                                <span className="text-amber-300 ml-2">(đang bị tắt)</span>
                              )}
                            </div>
                            {m.disabledFilename ? (
                              <button
                                type="button"
                                onClick={async () => {
                                  await api.toggleInstanceMod(instance.id, m.disabledFilename!, true);
                                  await loadMods(instance.id);
                                  handleCheckServerMods();
                                }}
                                className="hc-btn-primary py-1 px-2.5 text-[11px] shrink-0"
                              >
                                Bật lại ngay
                              </button>
                            ) : (
                              <button
                                type="button"
                                disabled={installingMissingId === m.modId}
                                onClick={() => handleQuickInstallMissingMod(m.modId)}
                                className="hc-btn-secondary py-1 px-2.5 text-[11px] shrink-0"
                              >
                                {installingMissingId === m.modId ? (
                                  <Loader2 className="w-3 h-3 animate-spin" />
                                ) : (
                                  <Download className="w-3 h-3" />
                                )}
                                Tìm &amp; cài
                              </button>
                            )}
                          </div>
                        ))}
                      </div>
                    )}

                    {serverCheck.versionMismatches.length > 0 && (
                      <div className="space-y-1.5 max-h-40 overflow-y-auto pr-1">
                        <div className="text-[11px] font-bold text-amber-300 uppercase">
                          Lệch phiên bản bắt buộc ({serverCheck.versionMismatches.length})
                        </div>
                        {serverCheck.versionMismatches.map((m) => (
                          <div
                            key={m.modId}
                            className="flex items-center justify-between gap-2 px-3 py-1.5 rounded-lg bg-amber-500/10 border border-amber-500/25 text-xs"
                          >
                            <span className="font-mono font-semibold text-slate-100">{m.modId}</span>
                            <span className="font-mono text-[11px] text-amber-200">
                              Client: {m.clientVersion ?? "?"} → Server: {m.serverVersion}
                            </span>
                          </div>
                        ))}
                      </div>
                    )}

                    {((serverCheck.serverOnlyMods?.length ?? 0) > 0 ||
                      (serverCheck.clientOnlyMods?.length ?? 0) > 0) && (
                      <details className="rounded-lg bg-hyper-bg/50 border border-hyper-border px-3 py-2 text-xs">
                        <summary className="cursor-pointer select-none text-slate-300 font-medium">
                          Mod không bắt buộc đã lọc (
                          {serverCheck.serverOnlyMods?.length ?? 0} Server-Only •{" "}
                          {serverCheck.clientOnlyMods?.length ?? 0} Client-Only)
                        </summary>
                        <div className="mt-2.5 space-y-2.5 pt-2 border-t border-white/5">
                          {(serverCheck.serverOnlyMods?.length ?? 0) > 0 && (
                            <div className="space-y-1.5">
                              <div className="text-[11px] font-semibold text-sky-300">
                                Mod chỉ chạy trên Server — đã tự lọc, không cần cài (
                                {serverCheck.serverOnlyMods.length})
                              </div>
                              <div className="flex flex-wrap gap-1.5 max-h-32 overflow-y-auto">
                                {serverCheck.serverOnlyMods.map((m) => (
                                  <span
                                    key={m.modId}
                                    className="px-2 py-0.5 rounded bg-sky-500/10 border border-sky-500/25 font-mono text-[11px] text-sky-200"
                                    title={`Server: ${m.serverVersion}`}
                                  >
                                    {m.modId}
                                  </span>
                                ))}
                              </div>
                            </div>
                          )}

                          {(serverCheck.clientOnlyMods?.length ?? 0) > 0 && (
                            <div className="space-y-1.5">
                              <div className="text-[11px] font-semibold text-slate-300">
                                Mod chỉ chạy trên Client của bạn ({serverCheck.clientOnlyMods.length})
                              </div>
                              <div className="flex flex-wrap gap-1.5 max-h-32 overflow-y-auto">
                                {serverCheck.clientOnlyMods.map((modId) => (
                                  <span
                                    key={modId}
                                    className="px-2 py-0.5 rounded bg-slate-500/15 border border-slate-500/25 font-mono text-[11px] text-slate-300"
                                  >
                                    {modId}
                                  </span>
                                ))}
                              </div>
                            </div>
                          )}
                        </div>
                      </details>
                    )}
                  </div>
                )}
              </div>

              {/* Prominent 1-Click FPS Boost Pack Banner */}
              <div className="p-4 rounded-xl bg-gradient-to-r from-emerald-500/15 via-cyan-500/10 to-hyper-panel border border-emerald-500/30 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                <div className="flex items-start gap-3">
                  <div className="w-9 h-9 rounded-lg bg-emerald-500/20 border border-emerald-500/30 flex items-center justify-center text-emerald-400 shrink-0">
                    <Zap className="w-5 h-5" />
                  </div>
                  <div>
                    <div className="text-sm font-bold text-slate-100">
                      1-Click Install FPS Boost Pack
                    </div>
                    <div className="text-xs text-slate-400 mt-0.5">
                      Auto-downloads Sodium / Embeddium, Lithium, FerriteCore, ImmediatelyFast &amp;
                      EntityCulling for {loaderMeta.label} {instance.mcVersion}.
                    </div>
                  </div>
                </div>
                <button
                  onClick={handleInstallFpsPack}
                  disabled={installingFps || instance.loader === "vanilla"}
                  className="hc-btn-primary shrink-0"
                  title={
                    instance.loader === "vanilla"
                      ? "Switch to Fabric, Forge, NeoForge, or Quilt to install mods"
                      : "Install FPS Boost Pack"
                  }
                >
                  {installingFps ? (
                    <>
                      <Loader2 className="w-4 h-4 animate-spin" />
                      Installing...
                    </>
                  ) : (
                    <>
                      <Zap className="w-4 h-4" />
                      Install FPS Pack
                    </>
                  )}
                </button>
              </div>

              {/* Search & Controls */}
              <div className="flex items-center gap-2">
                <div className="relative flex-1">
                  <Search className="w-4 h-4 text-slate-500 absolute left-3 top-2.5" />
                  <input
                    type="text"
                    value={modSearch}
                    onChange={(e) => setModSearch(e.target.value)}
                    placeholder="Filter installed mods..."
                    className="hc-input pl-9"
                  />
                </div>
                <button
                  onClick={() => loadMods(instance.id)}
                  className="hc-btn-secondary px-3"
                  title="Refresh Mods"
                >
                  <RefreshCw className={`w-4 h-4 ${loadingMods ? "animate-spin" : ""}`} />
                </button>
                <button
                  onClick={handleCheckUpdates}
                  disabled={checkingUpdates}
                  className="hc-btn-secondary text-xs"
                  title={t("drawer.checkUpdates")}
                >
                  {checkingUpdates ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <RefreshCw className="w-3.5 h-3.5" />
                  )}
                  {checkingUpdates ? t("discover.checking") : t("drawer.checkUpdates")}
                </button>
                <button
                  onClick={() => api.openInstanceFolder(instance.id)}
                  className="hc-btn-secondary"
                >
                  <FolderOpen className="w-4 h-4" />
                  {t("drawer.folder")}
                </button>
              </div>

              {/* Mod update results (check-then-confirm, never silent) */}
              {(updates.length > 0 || updateWarnings.length > 0 || updatesChecked) && (
                <div className="rounded-xl border border-amber-500/30 bg-amber-500/5 p-3.5 space-y-2.5">
                  <div className="flex items-start justify-between gap-3">
                    <div className="flex items-start gap-2 min-w-0">
                      <ShieldAlert className="w-4 h-4 text-amber-300 shrink-0 mt-0.5" />
                      <div className="text-[11px] text-amber-200/85 leading-relaxed">
                        <strong className="text-amber-300">{t("discover.updatesHelp")}</strong>{" "}
                        {t("drawer.updateWarning")}
                      </div>
                    </div>
                    {updates.length > 0 && (
                      <button
                        type="button"
                        onClick={handleApplyAllUpdates}
                        disabled={updatingAll || applyingUpdate !== null || checkingUpdates}
                        className="hc-btn-primary text-xs shrink-0 whitespace-nowrap"
                        title={t("drawer.updateAll")}
                      >
                        {updatingAll ? (
                          <Loader2 className="w-3.5 h-3.5 animate-spin" />
                        ) : (
                          <Download className="w-3.5 h-3.5" />
                        )}
                        {updatingAll && updateProgress
                          ? t("drawer.updatingAllProgress", {
                              done: updateProgress.done,
                              total: updateProgress.total,
                            })
                          : t("drawer.updateAllCount", { count: updates.length })}
                      </button>
                    )}
                  </div>

                  {updateWarnings.map((warning) => (
                    <div key={warning} className="text-[11px] text-slate-400">
                      • {warning}
                    </div>
                  ))}

                  {updates.length === 0 && updatesChecked && updateWarnings.length === 0 && (
                    <div className="text-xs text-emerald-300">{t("discover.noUpdates")}</div>
                  )}

                  {updates.map((update) => {
                    const busy = applyingUpdate === update.filename;
                    return (
                      <div
                        key={update.filename}
                        className="flex flex-col sm:flex-row sm:items-center justify-between gap-2 p-2.5 rounded-lg bg-hyper-bg/70 border border-hyper-border"
                      >
                        <div className="min-w-0">
                          <div className="text-xs font-semibold text-slate-100 truncate">
                            {update.name}
                          </div>
                          <div className="flex items-center gap-1.5 text-[11px] font-mono text-slate-400 mt-0.5 flex-wrap">
                            <span className="text-slate-400">v{update.currentVersion}</span>
                            <ArrowRight className="w-3 h-3 text-emerald-400" />
                            <span className="text-emerald-300">v{update.latestVersion}</span>
                            <span className="text-slate-600">•</span>
                            <span className="truncate max-w-[220px]">{update.newFilename}</span>
                            <span
                              className={`px-1.5 py-0.5 rounded text-[10px] uppercase font-semibold ${
                                update.source === "modrinth"
                                  ? "bg-emerald-500/15 text-emerald-300"
                                  : "bg-orange-500/15 text-orange-300"
                              }`}
                            >
                              {update.source}
                            </span>
                          </div>
                        </div>
                        <button
                          onClick={() => handleApplyUpdate(update)}
                          disabled={busy || updatingAll}
                          className="hc-btn-secondary text-xs shrink-0 hover:border-emerald-500/40"
                        >
                          {busy ? (
                            <Loader2 className="w-3.5 h-3.5 animate-spin" />
                          ) : (
                            <ArrowRight className="w-3.5 h-3.5" />
                          )}
                          {t("drawer.applyUpdate")}
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}

              {/* Mods List */}
              {loadingMods ? (
                <div className="py-12 flex items-center justify-center text-slate-400 gap-2 text-sm">
                  <Loader2 className="w-4 h-4 animate-spin text-emerald-400" />
                  Scanning mods folder...
                </div>
              ) : filteredMods.length === 0 ? (
                <div className="py-12 text-center border border-dashed border-hyper-border rounded-xl">
                  <Package className="w-8 h-8 text-slate-600 mx-auto mb-2" />
                  <div className="text-sm font-medium text-slate-300">
                    {mods.length === 0 ? "No mods installed yet" : "No mods match your filter"}
                  </div>
                  <p className="text-xs text-slate-500 mt-1">
                    Use the 1-Click FPS Boost Pack above or browse Modrinth in Discover.
                  </p>
                </div>
              ) : (
                <div className="space-y-2">
                  {filteredMods.map((mod) => (
                    <div
                      key={mod.filename}
                      className={`p-3 rounded-xl border flex items-center justify-between gap-3 transition-colors ${
                        mod.enabled
                          ? "bg-hyper-panel/70 border-hyper-border"
                          : "bg-hyper-bg/60 border-hyper-border/50 opacity-65"
                      }`}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className="text-sm font-semibold text-slate-100 truncate">
                            {mod.name}
                          </span>
                          {mod.version && (
                            <span className="text-[11px] font-mono px-1.5 py-0.5 rounded bg-hyper-bg text-cyan-300 border border-hyper-border">
                              v{mod.version}
                            </span>
                          )}
                          {!mod.enabled && (
                            <span className="text-[10px] font-semibold uppercase px-1.5 py-0.5 rounded bg-slate-700/60 text-slate-300">
                              Disabled
                            </span>
                          )}
                        </div>
                        <div className="text-[11px] text-slate-500 font-mono truncate mt-0.5">
                          {mod.filename} • {formatBytes(mod.sizeBytes)}
                        </div>
                      </div>

                      <div className="flex items-center gap-2 shrink-0">
                        <button
                          onClick={() => handleToggleMod(mod)}
                          className={`relative w-10 h-5 rounded-full transition-colors ${
                            mod.enabled ? "bg-emerald-500" : "bg-slate-700"
                          }`}
                          title={mod.enabled ? "Disable mod" : "Enable mod"}
                        >
                          <span
                            className={`absolute top-0.5 left-0.5 w-4 h-4 rounded-full bg-white transition-transform ${
                              mod.enabled ? "translate-x-5" : "translate-x-0"
                            }`}
                          />
                        </button>
                        <button
                          onClick={() => handleDeleteMod(mod)}
                          className="p-1.5 rounded-lg text-slate-400 hover:text-red-400 hover:bg-red-500/10 transition-colors"
                          title="Delete mod"
                        >
                          <Trash2 className="w-4 h-4" />
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {/* SETTINGS TAB */}
          {activeTab === "settings" && (
            <form onSubmit={handleSaveSettings} className="space-y-5">
              <div>
                <label className="block text-xs font-semibold text-slate-300 mb-1.5">
                  Instance Name
                </label>
                <input
                  type="text"
                  value={editName}
                  onChange={(e) => setEditName(e.target.value)}
                  className="hc-input"
                />
              </div>

              {/* RAM Sliders */}
              <div className="p-4 rounded-xl bg-hyper-panel/60 border border-hyper-border space-y-4">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="text-xs font-semibold text-slate-100">RAM Allocation</div>
                    <div className="text-[11px] text-slate-400 mt-0.5">
                      Auto sizes -Xmx from installed mods and live free/commit RAM. Mức an toàn
                      hiện tại (chỉ cảnh báo): {formatMb(safeLimit)} / {formatMb(maxSystemRam)}.
                    </div>
                  </div>
                  <label className="inline-flex items-center gap-2 text-[11px] font-semibold text-emerald-300 cursor-pointer shrink-0">
                    <input
                      type="checkbox"
                      checked={autoMemory}
                      onChange={(e) => {
                        const enabled = e.target.checked;
                        setAutoMemory(enabled);
                        if (enabled) return;
                        const nextMax = Math.min(
                          Math.max(effectiveMaxMem, 1024),
                          maxSystemRam
                        );
                        setMaxMem(nextMax);
                        if (minMem > nextMax) setMinMem(nextMax);
                      }}
                      className="w-4 h-4 rounded border-hyper-border bg-hyper-bg text-emerald-500"
                    />
                    Auto (recommended)
                  </label>
                </div>
                <div className={autoMemory ? "space-y-4 opacity-60" : "space-y-4"}>
                  <div className="space-y-2">
                    <div className="flex justify-between text-xs">
                      <span className="font-semibold text-slate-200">Minimum RAM (-Xms)</span>
                      <span className="font-mono text-cyan-300 font-bold">
                        {autoMemory ? "512 MB (lazy)" : formatMb(Math.min(minMem, effectiveMaxMem))}
                      </span>
                    </div>
                    <input
                      type="range"
                      min={512}
                      max={effectiveMaxMem}
                      step={256}
                      disabled={autoMemory}
                      value={Math.min(minMem, effectiveMaxMem)}
                      onChange={(e) => setMinMem(Number(e.target.value))}
                      className="w-full hc-slider disabled:cursor-not-allowed"
                    />
                  </div>
                  <div className="space-y-2">
                    <div className="flex justify-between text-xs">
                      <span className="font-semibold text-slate-200">Maximum RAM (-Xmx)</span>
                      <span className="font-mono text-emerald-400 font-bold">
                        {formatMb(effectiveMaxMem)}
                        {autoMemory ? " (auto)" : ""}
                      </span>
                    </div>
                    <input
                      type="range"
                      min={1024}
                      max={maxSystemRam}
                      step={512}
                      disabled={autoMemory}
                      value={effectiveMaxMem}
                      onChange={(e) => {
                        const val = Number(e.target.value);
                        setMaxMem(val);
                        if (minMem > val) setMinMem(val);
                      }}
                      className="w-full hc-slider disabled:cursor-not-allowed"
                    />
                  </div>
                </div>
                {!autoMemory && effectiveMaxMem > safeLimit && (
                  <p className="text-[11px] text-amber-400 leading-snug">
                    -Xmx đang cao hơn mức an toàn hiện tại ({formatMb(safeLimit)}). Vẫn cho phép,
                    nhưng nên đóng bớt ứng dụng nền để tránh crash.
                  </p>
                )}
              </div>

              {/* GC Profile */}
              <div>
                <label className="block text-xs font-semibold text-slate-300 mb-1.5">
                  JVM GC Profile
                </label>
                <select
                  value={gcProfile}
                  onChange={(e) => setGcProfile(e.target.value as GcProfile)}
                  className="hc-select"
                >
                  {GC_PROFILES.map((p) => (
                    <option key={p} value={p}>
                      {getGcProfileMeta(p).label} — {getGcProfileMeta(p).tagline}
                    </option>
                  ))}
                </select>
              </div>

              {/* Java Path Override */}
              <div>
                <label className="block text-xs font-semibold text-slate-300 mb-1.5">
                  Java Executable Override (optional)
                </label>
                <div className="flex gap-2">
                  <input
                    type="text"
                    value={javaPath}
                    onChange={(e) => setJavaPath(e.target.value)}
                    placeholder="Auto-detect best Java for this MC version"
                    className="hc-input font-mono text-xs"
                  />
                  <button
                    type="button"
                    onClick={async () => {
                      const picked = await api.pickJavaExecutable();
                      if (picked) setJavaPath(picked);
                    }}
                    className="hc-btn-secondary shrink-0"
                  >
                    Browse
                  </button>
                </div>
              </div>

              {/* Resolution & Fullscreen */}
              <div className="p-4 rounded-xl bg-hyper-panel/60 border border-hyper-border space-y-3">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="text-xs font-semibold text-slate-100">
                      Custom Window Resolution
                    </div>
                    <div className="text-[11px] text-slate-400">
                      {customResolution
                        ? "Overrides Minecraft window size via --width / --height."
                        : "Off (Recommended) — lets Minecraft options.txt & modpack GUI scale control window size."}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => setCustomResolution((v) => !v)}
                    className={`relative w-10 h-5 rounded-full transition-colors shrink-0 ${
                      customResolution ? "bg-emerald-500" : "bg-slate-700"
                    }`}
                    aria-label="Toggle custom window resolution"
                  >
                    <span
                      className={`absolute top-0.5 left-0.5 w-4 h-4 rounded-full bg-white transition-transform ${
                        customResolution ? "translate-x-5" : "translate-x-0"
                      }`}
                    />
                  </button>
                </div>

                <div className="grid grid-cols-3 gap-3 items-end">
                  <div>
                    <label className="block text-xs font-semibold text-slate-300 mb-1.5">
                      Width
                    </label>
                    <input
                      type="number"
                      value={resWidth}
                      onChange={(e) => setResWidth(Number(e.target.value))}
                      disabled={!customResolution}
                      className="hc-input font-mono disabled:opacity-45"
                    />
                  </div>
                  <div>
                    <label className="block text-xs font-semibold text-slate-300 mb-1.5">
                      Height
                    </label>
                    <input
                      type="number"
                      value={resHeight}
                      onChange={(e) => setResHeight(Number(e.target.value))}
                      disabled={!customResolution}
                      className="hc-input font-mono disabled:opacity-45"
                    />
                  </div>
                  <label className="flex items-center gap-2 px-3 py-2 rounded-lg bg-hyper-bg border border-hyper-border cursor-pointer h-[38px]">
                    <input
                      type="checkbox"
                      checked={fullscreen}
                      onChange={(e) => setFullscreen(e.target.checked)}
                      className="rounded border-hyper-border bg-hyper-panel text-emerald-500"
                    />
                    <span className="text-xs font-medium text-slate-200">Fullscreen</span>
                  </label>
                </div>
              </div>

              {/* Agent toggle */}
              <label className="flex items-center justify-between p-3.5 rounded-xl bg-hyper-panel/60 border border-hyper-border cursor-pointer">
                <div>
                  <div className="text-xs font-semibold text-slate-100">
                    UmeLauncher Performance &amp; Telemetry Agent
                  </div>
                  <div className="text-[11px] text-slate-400">
                    Attaches umelauncher-agent.jar for real-time Heap/GC/CPU stats
                  </div>
                </div>
                <input
                  type="checkbox"
                  checked={useAgent}
                  onChange={(e) => setUseAgent(e.target.checked)}
                  className="w-4 h-4 rounded border-hyper-border bg-hyper-bg text-emerald-500"
                />
              </label>

              {/* Custom JVM Args */}
              <div>
                <label className="block text-xs font-semibold text-slate-300 mb-1.5">
                  Extra Custom JVM Arguments (space-separated)
                </label>
                <textarea
                  rows={3}
                  value={jvmArgsText}
                  onChange={(e) => setJvmArgsText(e.target.value)}
                  placeholder="-Djava.net.preferIPv4Stack=true -Dfml.ignoreInvalidMinecraftCertificates=true"
                  className="hc-input font-mono text-xs"
                />
              </div>

              <div className="flex justify-end pt-2">
                <button type="submit" disabled={savingSettings} className="hc-btn-primary">
                  {savingSettings ? (
                    <Loader2 className="w-4 h-4 animate-spin" />
                  ) : (
                    <Save className="w-4 h-4" />
                  )}
                  Save Instance Settings
                </button>
              </div>
            </form>
          )}

          {/* LIVE CONSOLE & TELEMETRY TAB */}
          {activeTab === "console" && (
            <div className="space-y-4">
              {/* Real-time Telemetry Dashboard */}
              <div className="p-4 rounded-xl bg-hyper-panel/80 border border-hyper-border space-y-3">
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2 text-xs font-bold text-emerald-300">
                    <Activity className="w-4 h-4" />
                    UmeLauncher Java Agent Telemetry
                  </div>
                  <span className="text-[11px] text-slate-400 font-mono">
                    {telemetry
                      ? `Uptime ${Math.floor(telemetry.uptimeMs / 1000)}s • Soft-GC: ${telemetry.softGcCount}`
                      : isRunning
                        ? "Waiting for agent heartbeat..."
                        : "Launch instance to stream live JVM metrics"}
                  </span>
                </div>

                {/* Heap Bar */}
                <div>
                  <div className="flex justify-between text-xs mb-1">
                    <span className="text-slate-400 flex items-center gap-1.5">
                      <HardDrive className="w-3.5 h-3.5 text-emerald-400" />
                      JVM Heap Usage
                    </span>
                    <span className="font-mono text-slate-100">
                      {telemetry
                        ? `${telemetry.heapUsedMb.toFixed(0)} MB / ${telemetry.heapMaxMb.toFixed(0)} MB (${telemetry.heapOccupancyPct.toFixed(1)}%)`
                        : `0 MB / ${instance.maxMemoryMb ?? 4096} MB`}
                    </span>
                  </div>
                  <div className="h-2.5 w-full rounded-full bg-hyper-bg overflow-hidden border border-hyper-border">
                    <div
                      className={`h-full rounded-full transition-all duration-300 ${
                        (telemetry?.heapOccupancyPct ?? 0) > 85
                          ? "bg-gradient-to-r from-amber-500 to-red-500"
                          : "bg-gradient-to-r from-emerald-500 to-cyan-400"
                      }`}
                      style={{
                        width: `${Math.min(100, Math.max(0, telemetry?.heapOccupancyPct ?? 0))}%`,
                      }}
                    />
                  </div>
                </div>

                {/* Metric Pills */}
                <div className="grid grid-cols-4 gap-2.5">
                  <div className="p-2.5 rounded-lg bg-hyper-bg border border-hyper-border">
                    <div className="text-[10px] uppercase tracking-wider text-slate-500">
                      GC Count
                    </div>
                    <div className="text-sm font-mono font-bold text-slate-100 mt-0.5">
                      {telemetry ? telemetry.gcCount : "—"}
                    </div>
                  </div>
                  <div className="p-2.5 rounded-lg bg-hyper-bg border border-hyper-border">
                    <div className="text-[10px] uppercase tracking-wider text-slate-500">
                      GC Pause
                    </div>
                    <div className="text-sm font-mono font-bold text-cyan-300 mt-0.5">
                      {telemetry ? `${telemetry.gcTimeMs} ms` : "—"}
                    </div>
                  </div>
                  <div className="p-2.5 rounded-lg bg-hyper-bg border border-hyper-border">
                    <div className="text-[10px] uppercase tracking-wider text-slate-500">
                      Live Threads
                    </div>
                    <div className="text-sm font-mono font-bold text-purple-300 mt-0.5">
                      {telemetry ? telemetry.liveThreads : "—"}
                    </div>
                  </div>
                  <div className="p-2.5 rounded-lg bg-hyper-bg border border-hyper-border">
                    <div className="text-[10px] uppercase tracking-wider text-slate-500 flex items-center gap-1">
                      <Cpu className="w-3 h-3" />
                      CPU %
                    </div>
                    <div className="text-sm font-mono font-bold text-emerald-300 mt-0.5">
                      {telemetry ? `${telemetry.processCpuPct.toFixed(1)}%` : "—"}
                    </div>
                  </div>
                </div>
              </div>

              {/* Console Toolbar */}
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1">
                  {(["ALL", "WARN", "ERROR"] as const).map((lvl) => (
                    <button
                      key={lvl}
                      onClick={() => setLogFilter(lvl)}
                      className={`px-2.5 py-1 rounded-lg text-xs font-semibold transition-colors ${
                        logFilter === lvl
                          ? "bg-hyper-accent/20 text-emerald-300 border border-hyper-accent/40"
                          : "bg-hyper-panel text-slate-400 border border-hyper-border hover:text-slate-200"
                      }`}
                    >
                      {lvl}
                    </button>
                  ))}
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    onClick={() => {
                      const text = filteredLogs
                        .map((l) => `[${l.timestamp}] [${l.level}] ${l.message}`)
                        .join("\n");
                      navigator.clipboard.writeText(text);
                      notify("Copied console logs", { variant: "info" });
                    }}
                    className="hc-btn-secondary py-1 px-2.5 text-xs"
                  >
                    <Copy className="w-3.5 h-3.5" />
                    Copy
                  </button>
                  <button
                    onClick={() => onClearLogs(instance.id)}
                    className="hc-btn-secondary py-1 px-2.5 text-xs"
                  >
                    Clear
                  </button>
                </div>
              </div>

              {/* Log Stream */}
              <div className="h-[360px] rounded-xl bg-[#06080d] border border-hyper-border p-3 overflow-y-auto font-mono text-[11px] leading-relaxed select-text">
                {filteredLogs.length === 0 ? (
                  <div className="h-full flex items-center justify-center text-slate-600">
                    No console output yet. Click Play to launch Minecraft.
                  </div>
                ) : (
                  filteredLogs.map((entry, idx) => {
                    const lvl = entry.level.toUpperCase();
                    const color = lvl.includes("ERR") || lvl.includes("FATAL")
                      ? "text-red-400"
                      : lvl.includes("WARN")
                        ? "text-amber-300"
                        : "text-slate-300";
                    return (
                      <div key={idx} className={`whitespace-pre-wrap break-all ${color}`}>
                        <span className="text-slate-600 mr-2">
                          {entry.timestamp.slice(11, 19) || entry.timestamp}
                        </span>
                        <span className="text-slate-500 mr-2">[{entry.level}]</span>
                        <span>{entry.message}</span>
                      </div>
                    );
                  })
                )}
                <div ref={logEndRef} />
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
