import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { Loader2, Gauge, FileArchive } from "lucide-react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type {
  Account,
  CreateInstanceRequest,
  GcProfile,
  Instance,
  LauncherSettings,
  LogEntry,
  ModpackImportResult,
  SystemSpecs,
} from "./types/launcher";
import {
  api,
  isTauriRuntime,
  parseTelemetryLine,
  type ImportProgressEvent,
  type LiveImportState,
  type TelemetrySnapshot,
} from "./api/safeTauri";
import { extractErrorMessage, formatBytes } from "./utils/format";
import { ToastProvider, useToast } from "./components/ToastProvider";
import { Sidebar, type NavTab } from "./components/Sidebar";
import { CreateInstanceModal } from "./components/CreateInstanceModal";
import { InstanceDetailDrawer } from "./components/InstanceDetailDrawer";
import { InstancesPage } from "./pages/InstancesPage";
import { DiscoverPage } from "./pages/DiscoverPage";
import { OptimizerPage } from "./pages/OptimizerPage";
import { AccountsPage } from "./pages/AccountsPage";
import { SkinsPage } from "./pages/SkinsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { setLanguage, useI18n } from "./i18n";

interface GameLogPayload {
  instanceId?: string;
  instance_id?: string;
  entry?: LogEntry;
  timestamp?: string;
  level?: string;
  message?: string;
}

interface GameTelemetryPayload extends Partial<TelemetrySnapshot> {
  instanceId?: string;
  instance_id?: string;
  telemetry?: Partial<TelemetrySnapshot>;
}

interface GameExitPayload {
  instanceId?: string;
  instance_id?: string;
  exitCode?: number | null;
  success?: boolean;
  reason?: string | null;
}

interface LaunchWarningPayload {
  instanceId?: string;
  instance_id?: string;
  message?: string;
}

interface BackgroundPreviewState {
  imagePath: string | null;
  brightness: number;
  blur: number;
  uiOpacity: number;
}

function LauncherShell() {
  const { notify } = useToast();
  const { t } = useI18n();

  const [activeTab, setActiveTab] = useState<NavTab>("instances");
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [settings, setSettings] = useState<LauncherSettings | null>(null);
  const [systemSpecs, setSystemSpecs] = useState<SystemSpecs | null>(null);

  const [createOpen, setCreateOpen] = useState(false);
  const [selectedInstanceId, setSelectedInstanceId] = useState<string | null>(null);
  const [skinAccountId, setSkinAccountId] = useState<string | null>(null);

  const [runningMap, setRunningMap] = useState<
    Record<string, { pid: number; startedAt: string }>
  >({});
  const [logsMap, setLogsMap] = useState<Record<string, LogEntry[]>>({});
  const [telemetryMap, setTelemetryMap] = useState<Record<string, TelemetrySnapshot>>({});
  const [skinCache, setSkinCache] = useState<Record<string, string | null>>({});
  const [backgroundDataUrl, setBackgroundDataUrl] = useState<string | null>(null);
  const [backgroundPreview, setBackgroundPreview] =
    useState<BackgroundPreviewState | null>(null);
  const [dragActive, setDragActive] = useState(false);

  // Non-blocking background modpack import state
  const [importState, setImportState] = useState<LiveImportState | null>(null);
  const [lastImportResult, setLastImportResult] = useState<ModpackImportResult | null>(null);
  const importSpeedRef = useRef<{ lastBytes: number; lastTs: number; emaSpeed: number }>({
    lastBytes: 0,
    lastTs: 0,
    emaSpeed: 0,
  });

  // Initial bootstrap load
  const refreshAll = useCallback(async () => {
    try {
      const [accs, insts, cfg, specs] = await Promise.all([
        api.listAccounts(),
        api.listInstances(),
        api.getSettings(),
        api.getSystemSpecs().catch(() => null),
      ]);
      setAccounts(accs);
      setInstances(insts);
      setSettings(cfg);
      if (specs) setSystemSpecs(specs);
    } catch (err) {
      notify("Failed to load launcher data", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  }, [notify]);

  useEffect(() => {
    refreshAll();
  }, [refreshAll]);

  // Apply the saved interface language as soon as settings are available.
  useEffect(() => {
    setLanguage(settings?.language);
  }, [settings?.language]);

  // While the Settings page is open, its unsaved background draft is previewed live.
  const effectiveBackgroundPath = backgroundPreview
    ? backgroundPreview.imagePath
    : settings?.backgroundImagePath ?? null;

  // Load the persisted (or previewed) custom background as a data URL
  // (works without asset protocol config).
  useEffect(() => {
    let cancelled = false;
    if (!effectiveBackgroundPath) {
      setBackgroundDataUrl(null);
      return;
    }
    api
      .getBackgroundImageDataUrl(effectiveBackgroundPath)
      .then((url) => {
        if (!cancelled) setBackgroundDataUrl(url);
      })
      .catch(() => {
        if (!cancelled) setBackgroundDataUrl(null);
      });
    return () => {
      cancelled = true;
    };
  }, [effectiveBackgroundPath]);

  // Subscribe to Tauri live events: game-log, game-telemetry, game-exit, import-progress
  useEffect(() => {
    const unlisteners: Array<() => void> = [];
    let disposed = false;

    const setup = async () => {
      // Batch rapid game-log bursts (e.g. 400-mod Forge boot) every 150ms to eliminate
      // React re-render storms and keep launcher CPU near 0% while Minecraft starts.
      const pendingLogs = new Map<string, LogEntry[]>();
      let logFlushTimer: number | null = null;
      const flushPendingLogs = () => {
        logFlushTimer = null;
        if (pendingLogs.size === 0) return;
        const batch = Array.from(pendingLogs.entries());
        pendingLogs.clear();
        setLogsMap((prev) => {
          const next = { ...prev };
          for (const [id, entries] of batch) {
            const existing = next[id] ?? [];
            const combined = existing.concat(entries);
            next[id] = combined.length > 600 ? combined.slice(-500) : combined;
          }
          return next;
        });
      };

      const uLog = await api.listenEvent<GameLogPayload>("game-log", (payload) => {
        const instId = payload.instanceId ?? payload.instance_id;
        if (!instId) return;
        const entry: LogEntry = payload.entry ?? {
          timestamp: payload.timestamp ?? new Date().toISOString(),
          level: payload.level ?? "INFO",
          message: payload.message ?? "",
        };

        const parsedTelemetry = parseTelemetryLine(entry.message);
        if (parsedTelemetry) {
          setTelemetryMap((prev) => ({ ...prev, [instId]: parsedTelemetry }));
        }

        const queue = pendingLogs.get(instId);
        if (queue) {
          queue.push(entry);
        } else {
          pendingLogs.set(instId, [entry]);
        }
        if (logFlushTimer === null) {
          logFlushTimer = window.setTimeout(flushPendingLogs, 150);
        }
      });

      const uTel = await api.listenEvent<GameTelemetryPayload>("game-telemetry", (payload) => {
        const instId = payload.instanceId ?? payload.instance_id;
        if (!instId) return;
        const src = payload.telemetry ?? payload;
        if (typeof src.heapUsedMb === "number" && typeof src.heapMaxMb === "number") {
          setTelemetryMap((prev) => ({
            ...prev,
            [instId]: {
              timestampMs: src.timestampMs ?? Date.now(),
              uptimeMs: src.uptimeMs ?? 0,
              heapUsedMb: src.heapUsedMb!,
              heapCommittedMb: src.heapCommittedMb ?? src.heapUsedMb!,
              heapMaxMb: src.heapMaxMb!,
              heapOccupancyPct:
                src.heapOccupancyPct ??
                (src.heapMaxMb! > 0 ? (src.heapUsedMb! / src.heapMaxMb!) * 100 : 0),
              nonHeapMb: src.nonHeapMb ?? 0,
              gcCount: src.gcCount ?? 0,
              gcTimeMs: src.gcTimeMs ?? 0,
              liveThreads: src.liveThreads ?? 0,
              daemonThreads: src.daemonThreads ?? 0,
              processCpuPct: src.processCpuPct ?? 0,
              systemCpuPct: src.systemCpuPct ?? 0,
              softGcTriggered: Boolean(src.softGcTriggered),
              softGcCount: src.softGcCount ?? 0,
            },
          }));
        }
      });

      const uExit = await api.listenEvent<GameExitPayload | string>("game-exit", (payload) => {
        const instId =
          typeof payload === "string" ? payload : payload.instanceId ?? payload.instance_id;
        if (!instId) return;
        setRunningMap((prev) => {
          const copy = { ...prev };
          delete copy[instId];
          return copy;
        });

        const exitCode = typeof payload === "string" ? 0 : payload.exitCode ?? null;
        const success =
          typeof payload === "string"
            ? true
            : payload.success !== undefined
              ? payload.success
              : exitCode === null || exitCode === 0;
        const reason = typeof payload === "string" ? null : payload.reason ?? null;

        if (!success || (exitCode !== null && exitCode !== 0)) {
          notify(`Minecraft exited with code ${exitCode ?? "unknown"}`, {
            description:
              reason || "Open the instance Live Console tab to inspect the crash logs.",
            variant: "error",
            durationMs: 8000,
          });
        } else {
          notify("Minecraft session ended", { variant: "info" });
        }
      });

      const uImport = await api.listenEvent<ImportProgressEvent>("import-progress", (payload) => {
        const now = Date.now();
        const bytes = payload.bytesDownloaded ?? 0;
        const ref = importSpeedRef.current;

        let speedBytesPerSec = ref.emaSpeed;
        if (ref.lastTs > 0 && bytes >= ref.lastBytes) {
          const dtSec = (now - ref.lastTs) / 1000;
          if (dtSec >= 0.15) {
            const instant = (bytes - ref.lastBytes) / dtSec;
            speedBytesPerSec =
              ref.emaSpeed > 0 ? ref.emaSpeed * 0.65 + instant * 0.35 : instant;
            ref.lastBytes = bytes;
            ref.lastTs = now;
            ref.emaSpeed = speedBytesPerSec;
          }
        } else {
          ref.lastBytes = bytes;
          ref.lastTs = now;
        }

        setImportState((prev) => {
          const startedAtMs = prev?.startedAtMs ?? now;
          const elapsedSec = Math.max(0.25, (now - startedAtMs) / 1000);
          const effectiveSpeed =
            speedBytesPerSec > 0 ? speedBytesPerSec : bytes > 0 ? bytes / elapsedSec : 0;

          return {
            active: payload.stage !== "done",
            label: prev?.label ?? "Importing Modpack",
            stage: payload.stage,
            current: payload.current ?? 0,
            total: payload.total ?? 0,
            message: payload.message ?? "",
            bytesDownloaded: bytes,
            speedBytesPerSec: effectiveSpeed,
            startedAtMs,
          };
        });
      });

      const uWarn = await api.listenEvent<LaunchWarningPayload>("launch-warning", (payload) => {
        const msg = payload.message?.trim();
        if (!msg) return;
        notify("Launch Memory / System Warning", {
          description: msg,
          variant: "warning",
          durationMs: 7000,
        });
      });

      if (disposed) {
        if (logFlushTimer !== null) window.clearTimeout(logFlushTimer);
        uLog();
        uTel();
        uExit();
        uImport();
        uWarn();
      } else {
        unlisteners.push(
          () => {
            if (logFlushTimer !== null) {
              window.clearTimeout(logFlushTimer);
              logFlushTimer = null;
            }
          },
          uLog,
          uTel,
          uExit,
          uImport,
          uWarn
        );
      }
    };

    setup();
    return () => {
      disposed = true;
      unlisteners.forEach((fn) => fn());
    };
  }, [notify]);

  const activeAccount = useMemo(() => {
    if (accounts.length === 0) return null;
    if (settings?.activeAccountId) {
      return accounts.find((a) => a.id === settings.activeAccountId) ?? accounts[0];
    }
    return accounts[0];
  }, [accounts, settings]);

  // Load local PNG skin for active account so Sidebar pill shows live avatar (no network calls)
  useEffect(() => {
    if (!activeAccount) return;
    if (!activeAccount.skinPath) {
      if (skinCache[activeAccount.id] !== null && skinCache[activeAccount.id] !== undefined) {
        setSkinCache((prev) => ({ ...prev, [activeAccount.id]: null }));
      }
      return;
    }
    if (skinCache[activeAccount.id] !== undefined) return;
    let cancelled = false;
    api
      .getLocalSkinDataUrl(activeAccount.skinPath)
      .then((dataUrl) => {
        if (!cancelled) {
          setSkinCache((prev) => ({ ...prev, [activeAccount.id]: dataUrl }));
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [activeAccount?.id, activeAccount?.skinPath]);

  const selectedInstance = useMemo(
    () => instances.find((i) => i.id === selectedInstanceId) ?? null,
    [instances, selectedInstanceId]
  );

  // Modpack import handlers (non-blocking at shell level so user can switch tabs freely)
  const beginImportState = (label: string) => {
    const now = Date.now();
    importSpeedRef.current = { lastBytes: 0, lastTs: now, emaSpeed: 0 };
    setLastImportResult(null);
    setImportState({
      active: true,
      label,
      stage: "resolving",
      current: 0,
      total: 0,
      message: "Inspecting archive & resolving mod metadata...",
      bytesDownloaded: 0,
      speedBytesPerSec: 0,
      startedAtMs: now,
    });
  };

  const handleStartLocalImport = async (filePath: string, customName?: string | null) => {
    const fileLabel = customName || filePath.split(/[\\/]/).pop() || "Modpack Archive";
    beginImportState(fileLabel);
    try {
      const res = await api.importModpackFile(filePath, customName ?? null);
      setLastImportResult(res);
      setInstances((prev) => [res.instance, ...prev]);
      notify(`Imported "${res.instance.name}"`, {
        description: `${res.modsInstalled} mods installed • ${res.overridesCopied} overrides copied`,
        variant: "success",
      });
    } catch (err) {
      notify("Modpack import failed", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setImportState(null);
    }
  };

  // Keep a stable reference so the native drag/drop listener always calls the latest handler.
  const dropImportRef = useRef(handleStartLocalImport);
  dropImportRef.current = handleStartLocalImport;

  // Tauri v2 native file drop: dropping a .mrpack/.zip instantly starts the import.
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;

    const isModpackPath = (path: string) => /\.(mrpack|zip)$/i.test(path.trim());

    getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "enter") {
          if (payload.paths.some(isModpackPath)) setDragActive(true);
          return;
        }
        if (payload.type === "leave") {
          setDragActive(false);
          return;
        }
        if (payload.type === "drop") {
          setDragActive(false);
          const file = payload.paths.find(isModpackPath);
          if (file) {
            void dropImportRef.current(file);
          } else if (payload.paths.length > 0) {
            notify(t("toast.dropModpack"), { variant: "warning" });
          }
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [notify, t]);

  const handleStartModrinthModpackInstall = async (projectId: string, title: string) => {
    beginImportState(title);
    try {
      const res = await api.installModrinthModpack(projectId, null, title);
      setLastImportResult(res);
      setInstances((prev) => [res.instance, ...prev]);
      notify(`Installed modpack "${res.instance.name}"`, {
        description: `${res.modsInstalled} mods ready to play!`,
        variant: "success",
      });
    } catch (err) {
      notify(`Failed to install ${title}`, {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setImportState(null);
    }
  };

  const handleStartCurseForgeModpackInstall = async (projectId: number, title: string) => {
    beginImportState(title);
    try {
      const res = await api.installCurseForgeModpack(projectId, null, title);
      setLastImportResult(res);
      setInstances((prev) => [res.instance, ...prev]);
      notify(`Installed CurseForge modpack "${res.instance.name}"`, {
        description: `${res.modsInstalled} mods installed • ${res.overridesCopied} overrides copied`,
        variant: "success",
      });
    } catch (err) {
      notify(`Failed to install ${title}`, {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setImportState(null);
    }
  };

  // Handlers
  const handleSwitchAccount = async (accountId: string) => {
    try {
      const updatedSettings = await api.setActiveAccount(accountId);
      setSettings(updatedSettings);
      const acc = accounts.find((a) => a.id === accountId);
      if (acc) {
        notify(`Switched to ${acc.username}`, { variant: "success" });
      }
    } catch (err) {
      notify("Failed to switch account", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const handleCreateAccount = async (username: string) => {
    const created = await api.createOfflineAccount(username);
    setAccounts((prev) => [...prev, created]);
    const updatedSettings = await api.setActiveAccount(created.id);
    setSettings(updatedSettings);
    notify(`Created offline profile "${created.username}"`, {
      description: `UUID: ${created.uuid}`,
      variant: "success",
    });
  };

  const handleMicrosoftAccountLinked = useCallback(async (account: Account) => {
    setAccounts((prev) =>
      prev.some((a) => a.id === account.id)
        ? prev.map((a) => (a.id === account.id ? account : a))
        : [...prev, account]
    );
    try {
      const updatedSettings = await api.setActiveAccount(account.id);
      setSettings(updatedSettings);
    } catch {
      setSettings((prev) => (prev ? { ...prev, activeAccountId: account.id } : prev));
    }
  }, []);

  const handleDeleteAccount = async (accountId: string) => {
    try {
      await api.deleteAccount(accountId);
      setAccounts((prev) => prev.filter((a) => a.id !== accountId));
      const updatedCfg = await api.getSettings();
      setSettings(updatedCfg);
      notify("Offline profile deleted", { variant: "info" });
    } catch (err) {
      notify("Failed to delete account", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const handleCreateInstance = async (req: CreateInstanceRequest) => {
    const created = await api.createInstance(req);
    setInstances((prev) => [created, ...prev]);
    notify(`Created instance "${created.name}"`, {
      description: `MC ${created.mcVersion} • ${created.loader}`,
      variant: "success",
    });
  };

  const handleLaunch = async (inst: Instance) => {
    if (!activeAccount) {
      notify("Create an offline account first", {
        description: "Add an offline username in the Accounts tab or bottom-left switcher.",
        variant: "warning",
      });
      setActiveTab("accounts");
      return;
    }

    notify(`Launching ${inst.name}...`, {
      description: `Preparing MC ${inst.mcVersion} as ${activeAccount.username}`,
      variant: "info",
    });

    try {
      const res = await api.launchInstance(inst.id, activeAccount.id);
      setRunningMap((prev) => ({
        ...prev,
        [inst.id]: { pid: res.pid, startedAt: res.startedAt },
      }));
      setLogsMap((prev) => ({
        ...prev,
        [inst.id]: [
          ...(prev[inst.id] ?? []),
          {
            timestamp: res.startedAt,
            level: "INFO",
            message: `[UmeLauncher] Launched PID ${res.pid}: ${res.commandPreview}`,
          },
        ],
      }));
      notify(`${inst.name} is running!`, {
        description: `PID ${res.pid} • Live telemetry streaming in Instance Console`,
        variant: "success",
      });
    } catch (err) {
      notify(`Failed to launch ${inst.name}`, {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const handleStop = async (inst: Instance) => {
    try {
      await api.stopInstance(inst.id);
      setRunningMap((prev) => {
        const copy = { ...prev };
        delete copy[inst.id];
        return copy;
      });
      notify(`Stopped ${inst.name}`, { variant: "info" });
    } catch (err) {
      notify(`Failed to stop ${inst.name}`, {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const handleSaveSettings = async (next: LauncherSettings) => {
    const saved = await api.saveSettings(next);
    setSettings(saved);
    notify("Launcher settings saved", { variant: "success" });
  };

  const handleApplyRecommended = async (ramMb: number, gcProfile: GcProfile) => {
    if (!settings) return;
    const next: LauncherSettings = {
      ...settings,
      defaultMaxMemoryMb: ramMb,
      defaultMinMemoryMb: Math.min(settings.defaultMinMemoryMb, ramMb),
      defaultGcProfile: gcProfile,
      enableHypercraftAgent: true,
      enableHighPriority: true,
      enableGamemodeTweaks: true,
    };
    await handleSaveSettings(next);
  };

  const handleOpenInstanceDrawer = async (inst: Instance) => {
    setSelectedInstanceId(inst.id);
    try {
      const existingLogs = await api.getInstanceLogs(inst.id);
      if (existingLogs.length > 0) {
        setLogsMap((prev) => ({
          ...prev,
          [inst.id]: existingLogs,
        }));
      }
    } catch {
      // Ignore if no logs yet
    }
  };

  const floatingPct =
    importState && importState.total > 0
      ? Math.min(100, Math.max(0, Math.round((importState.current / importState.total) * 100)))
      : null;

  // Three independent background controls, previewed live from the Settings page.
  const uiSurfaceAlpha =
    Math.min(100, Math.max(10, backgroundPreview?.uiOpacity ?? settings?.backgroundOpacity ?? 70)) /
    100;
  const backgroundBrightness =
    Math.min(
      100,
      Math.max(0, backgroundPreview?.brightness ?? settings?.backgroundBrightness ?? 100)
    ) / 100;
  // 0..100 blurs up to 40px; the layer is slightly scaled so blurred edges never show.
  const backgroundBlur =
    Math.min(100, Math.max(0, backgroundPreview?.blur ?? settings?.backgroundBlur ?? 0)) * 0.4;
  const backgroundBlurScale = 1 + backgroundBlur / 500;

  return (
    <div
      className={`relative isolate flex h-screen w-screen bg-hyper-bg text-slate-100 overflow-hidden ${
        backgroundDataUrl ? "" : "hc-bg-mesh"
      }`}
      style={
        backgroundDataUrl
          ? ({ "--ui-alpha": uiSurfaceAlpha } as CSSProperties)
          : undefined
      }
    >
      {backgroundDataUrl && (
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 -z-10 bg-cover bg-center bg-no-repeat"
          style={{
            backgroundImage: `url("${backgroundDataUrl}")`,
            filter: `blur(${backgroundBlur}px) brightness(${backgroundBrightness})`,
            transform: `scale(${backgroundBlurScale})`,
          }}
        />
      )}
      {dragActive && (
        <div className="pointer-events-none fixed inset-3 z-50 rounded-2xl border-2 border-dashed border-emerald-400/80 bg-emerald-500/10 backdrop-blur-[2px] flex flex-col items-center justify-center gap-3">
          <FileArchive className="w-14 h-14 text-emerald-300" />
          <div className="text-lg font-bold text-emerald-100">{t("toast.dropModpack")}</div>
          <div className="text-xs text-emerald-200/80">.mrpack / .zip</div>
        </div>
      )}
      <Sidebar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        accounts={accounts}
        activeAccount={activeAccount}
        skinCache={skinCache}
        onSwitchAccount={handleSwitchAccount}
        onQuickCreateAccount={handleCreateAccount}
        systemSpecs={systemSpecs}
        runningCount={Object.keys(runningMap).length}
        instanceCount={instances.length}
      />

      <main className="flex-1 min-w-0 h-full overflow-hidden relative">
        {activeTab === "instances" && (
          <InstancesPage
            instances={instances}
            runningMap={runningMap}
            activeAccount={activeAccount}
            onOpenCreate={() => setCreateOpen(true)}
            onGoImport={() => setActiveTab("discover")}
            onSelectInstance={handleOpenInstanceDrawer}
            onLaunch={handleLaunch}
            onStop={handleStop}
            onOpenFolder={(id) => api.openInstanceFolder(id)}
          />
        )}

        {activeTab === "discover" && (
          <DiscoverPage
            instances={instances}
            settings={settings}
            importState={importState}
            lastImportResult={lastImportResult}
            onStartLocalImport={handleStartLocalImport}
            onStartModrinthModpackInstall={handleStartModrinthModpackInstall}
            onStartCurseForgeModpackInstall={handleStartCurseForgeModpackInstall}
            onOpenSettings={() => setActiveTab("settings")}
            onOpenInstance={(inst) => {
              setActiveTab("instances");
              handleOpenInstanceDrawer(inst);
            }}
          />
        )}

        {activeTab === "optimizer" && (
          <OptimizerPage
            systemSpecs={systemSpecs}
            settings={settings}
            instances={instances}
            onApplyRecommended={handleApplyRecommended}
          />
        )}

        {activeTab === "accounts" && (
          <AccountsPage
            accounts={accounts}
            activeAccountId={activeAccount?.id ?? null}
            skinCache={skinCache}
            onCreateAccount={handleCreateAccount}
            onSwitchAccount={handleSwitchAccount}
            onDeleteAccount={handleDeleteAccount}
            onCustomizeSkin={(accId) => {
              setSkinAccountId(accId);
              setActiveTab("skins");
            }}
            onMicrosoftAccountLinked={handleMicrosoftAccountLinked}
          />
        )}

        {activeTab === "skins" && (
          <SkinsPage
            accounts={accounts}
            selectedAccountId={skinAccountId ?? activeAccount?.id ?? null}
            onSelectAccount={(accId) => setSkinAccountId(accId)}
            skinCache={skinCache}
            onSkinLoaded={(accountId, dataUrl) =>
              setSkinCache((prev) => ({ ...prev, [accountId]: dataUrl }))
            }
            onAccountUpdated={(updated) =>
              setAccounts((prev) => prev.map((a) => (a.id === updated.id ? updated : a)))
            }
            settings={settings}
            onSaveSettings={handleSaveSettings}
            onGoAccounts={() => setActiveTab("accounts")}
          />
        )}

        {activeTab === "settings" && (
          <SettingsPage
            settings={settings}
            systemSpecs={systemSpecs}
            onSaveSettings={handleSaveSettings}
            onPreviewBackground={setBackgroundPreview}
          />
        )}

        {/* Compact Non-Blocking Floating Pill when importing while browsing other tabs */}
        {importState && importState.active && activeTab !== "discover" && (
          <button
            onClick={() => setActiveTab("discover")}
            className="fixed bottom-4 left-[256px] z-30 w-80 p-3 rounded-xl bg-hyper-panel/95 border border-cyan-500/40 shadow-2xl backdrop-blur-md text-left hover:border-emerald-400/60 transition-all"
            title="Click to view import details"
          >
            <div className="flex items-center justify-between gap-2 text-xs mb-1.5">
              <span className="inline-flex items-center gap-1.5 font-semibold text-slate-100 truncate">
                <Loader2 className="w-3.5 h-3.5 animate-spin text-cyan-400 shrink-0" />
                {importState.label}
              </span>
              <span className="font-mono text-[11px] text-emerald-300 shrink-0">
                {floatingPct !== null ? `${floatingPct}%` : importState.stage}
              </span>
            </div>
            <div className="h-1.5 w-full rounded-full bg-hyper-bg overflow-hidden">
              <div
                className="h-full rounded-full bg-gradient-to-r from-emerald-500 to-cyan-400 transition-all duration-200"
                style={{ width: `${floatingPct ?? 35}%` }}
              />
            </div>
            <div className="mt-1.5 flex items-center justify-between text-[10px] font-mono text-slate-400">
              <span className="truncate max-w-[170px]">{importState.message}</span>
              <span className="inline-flex items-center gap-1 text-cyan-300 shrink-0">
                {importState.bytesDownloaded > 0 && formatBytes(importState.bytesDownloaded)}
                {importState.speedBytesPerSec > 0 && (
                  <>
                    <Gauge className="w-2.5 h-2.5 ml-1" />
                    {(importState.speedBytesPerSec / (1024 * 1024)).toFixed(1)} MB/s
                  </>
                )}
              </span>
            </div>
          </button>
        )}
      </main>

      <CreateInstanceModal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        onCreated={handleCreateInstance}
        settings={settings}
        systemSpecs={systemSpecs}
      />

      <InstanceDetailDrawer
        instance={selectedInstance}
        onClose={() => setSelectedInstanceId(null)}
        isRunning={selectedInstance ? Boolean(runningMap[selectedInstance.id]) : false}
        runningPid={selectedInstance ? runningMap[selectedInstance.id]?.pid : undefined}
        onLaunch={handleLaunch}
        onStop={handleStop}
        onUpdated={(updated) =>
          setInstances((prev) => prev.map((i) => (i.id === updated.id ? updated : i)))
        }
        onDeleted={(id) => setInstances((prev) => prev.filter((i) => i.id !== id))}
        logs={selectedInstance ? (logsMap[selectedInstance.id] ?? []) : []}
        telemetry={selectedInstance ? (telemetryMap[selectedInstance.id] ?? null) : null}
        onClearLogs={(id) => setLogsMap((prev) => ({ ...prev, [id]: [] }))}
        systemSpecs={systemSpecs}
      />
    </div>
  );
}

export function App() {
  return (
    <ToastProvider>
      <LauncherShell />
    </ToastProvider>
  );
}

export default App;
