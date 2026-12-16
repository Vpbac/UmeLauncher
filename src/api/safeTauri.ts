import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { open as openShell } from "@tauri-apps/plugin-shell";
import * as tauriApi from "./tauri";
import type {
  Account,
  AssetType,
  CreateInstanceRequest,
  InstalledMod,
  Instance,
  JavaInstallation,
  JvmFlagsRequest,
  JvmFlagsResponse,
  LauncherSettings,
  LaunchResult,
  LoaderVersionInfo,
  LogEntry,
  McVersionInfo,
  MicrosoftDeviceCode,
  MicrosoftPollResult,
  ModLoader,
  ModpackImportResult,
  ModpackUpdateApplyResult,
  ModpackUpdateCheckResult,
  ModrinthSearchResponse,
  ModrinthVersion,
  ModUpdateCheckResult,
  PrelaunchOptimizationResult,
  RecommendedFpsMod,
  ResolvedSkin,
  ServerModCheckResult,
  SystemSpecs,
  UpdateInstanceRequest,
} from "../types/launcher";

export interface TelemetrySnapshot {
  timestampMs: number;
  uptimeMs: number;
  heapUsedMb: number;
  heapCommittedMb: number;
  heapMaxMb: number;
  heapOccupancyPct: number;
  nonHeapMb: number;
  gcCount: number;
  gcTimeMs: number;
  liveThreads: number;
  daemonThreads: number;
  processCpuPct: number;
  systemCpuPct: number;
  softGcTriggered: boolean;
  softGcCount: number;
}

export type ImportProgressStage =
  | "resolving"
  | "downloading"
  | "extracting"
  | "finalizing"
  | "done";

export interface ImportProgressEvent {
  stage: ImportProgressStage;
  current: number;
  total: number;
  message: string;
  bytesDownloaded: number;
}

export interface LiveImportState {
  active: boolean;
  label: string;
  stage: ImportProgressStage;
  current: number;
  total: number;
  message: string;
  bytesDownloaded: number;
  speedBytesPerSec: number;
  startedAtMs: number;
}

export function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
  );
}

// ============================================================================
// Browser Preview Fallback State (only used when opened outside Tauri)
// ============================================================================

let mockAccounts: Account[] = [
  {
    id: "acc-preview-1",
    username: "HyperPlayer",
    uuid: "8a9e31c2-4f6a-3b91-9e12-4c7d82a10f44",
    accountType: "offline",
    skinUrl: null,
    createdAt: new Date().toISOString(),
    lastUsedAt: new Date().toISOString(),
  },
];

let mockSettings: LauncherSettings = {
  instancesDir: "C:\\Users\\Player\\AppData\\Roaming\\HyperCraft\\instances",
  javaPath: null,
  defaultMinMemoryMb: 1024,
  defaultMaxMemoryMb: 4096,
  defaultGcProfile: "g1LowLatency",
  enableHypercraftAgent: true,
  enableHighPriority: true,
  enableGamemodeTweaks: true,
  closeLauncherOnLaunch: false,
  concurrentDownloads: 8,
  activeAccountId: "acc-preview-1",
  enableMultiPlatformSkins: true,
  skinProviders: ["mojang", "elyby", "littleskin", "tlauncher"],
  language: "vi",
  backgroundImagePath: null,
  backgroundOpacity: 70,
  backgroundBrightness: 100,
  backgroundBlur: 0,
};

let mockInstances: Instance[] = [
  {
    id: "inst-preview-1",
    name: "HyperCraft FPS 1.21.4",
    mcVersion: "1.21.4",
    loader: "fabric",
    loaderVersion: "0.16.10",
    iconPath: null,
    gameDir: "C:\\Users\\Player\\AppData\\Roaming\\HyperCraft\\instances\\hypercraft-fps",
    javaPath: null,
    minMemoryMb: 1024,
    maxMemoryMb: 4096,
    jvmArgs: [],
    gcProfile: "zgc",
    useHypercraftAgent: true,
    resolutionWidth: 1920,
    resolutionHeight: 1080,
    fullscreen: false,
    modpackSource: "Modrinth",
    modpackVersion: "1.0.0",
    playTimeSeconds: 7860,
    createdAt: new Date().toISOString(),
    lastPlayedAt: new Date().toISOString(),
  },
];

let mockMods: Record<string, InstalledMod[]> = {
  "inst-preview-1": [
    {
      filename: "sodium-fabric-0.6.5+mc1.21.4.jar",
      name: "Sodium",
      enabled: true,
      sizeBytes: 1_240_000,
      path: "mods/sodium-fabric-0.6.5+mc1.21.4.jar",
      modId: "sodium",
      version: "0.6.5",
    },
    {
      filename: "lithium-fabric-0.14.7+mc1.21.4.jar",
      name: "Lithium",
      enabled: true,
      sizeBytes: 640_000,
      path: "mods/lithium-fabric-0.14.7+mc1.21.4.jar",
      modId: "lithium",
      version: "0.14.7",
    },
    {
      filename: "ferritecore-7.1.1-fabric.jar",
      name: "FerriteCore",
      enabled: true,
      sizeBytes: 185_000,
      path: "mods/ferritecore-7.1.1-fabric.jar",
      modId: "ferritecore",
      version: "7.1.1",
    },
  ],
};

// ============================================================================
// Safe API Facade
// ============================================================================

export const api = {
  async listAccounts(): Promise<Account[]> {
    if (isTauriRuntime()) return tauriApi.listAccounts();
    return [...mockAccounts];
  },

  async createOfflineAccount(username: string): Promise<Account> {
    if (isTauriRuntime()) return tauriApi.createOfflineAccount(username);
    const created: Account = {
      id: `acc-${Date.now()}`,
      username,
      uuid: `00000000-0000-3000-8000-${Math.random().toString(16).slice(2, 14).padEnd(12, "0")}`,
      accountType: "offline",
      skinUrl: null,
      createdAt: new Date().toISOString(),
      lastUsedAt: null,
    };
    mockAccounts = [...mockAccounts, created];
    return created;
  },

  async deleteAccount(accountId: string): Promise<void> {
    if (isTauriRuntime()) return tauriApi.deleteAccount(accountId);
    mockAccounts = mockAccounts.filter((a) => a.id !== accountId);
    if (mockSettings.activeAccountId === accountId) {
      mockSettings = { ...mockSettings, activeAccountId: mockAccounts[0]?.id ?? null };
    }
  },

  async setActiveAccount(accountId: string | null): Promise<LauncherSettings> {
    if (isTauriRuntime()) return tauriApi.setActiveAccount(accountId);
    mockSettings = { ...mockSettings, activeAccountId: accountId };
    return { ...mockSettings };
  },

  async resolvePlayerSkin(
    username: string,
    preferredSource?: string | null
  ): Promise<ResolvedSkin> {
    if (isTauriRuntime()) {
      return tauriApi.resolvePlayerSkin(username, preferredSource);
    }
    return {
      username,
      found: false,
      source: preferredSource ?? null,
      model: "classic",
      skinDataUrl: null,
      savedPath: null,
    };
  },

  async setAccountSkin(
    accountId: string,
    skinPath: string | null,
    skinModel?: string | null,
    skinSource?: string | null,
    skinUsernameOverride?: string | null
  ): Promise<Account> {
    if (isTauriRuntime()) {
      return tauriApi.setAccountSkin(
        accountId,
        skinPath,
        skinModel,
        skinSource,
        skinUsernameOverride
      );
    }
    let updated: Account | null = null;
    mockAccounts = mockAccounts.map((acc) => {
      if (acc.id !== accountId) return acc;
      updated = {
        ...acc,
        skinPath: skinPath ?? null,
        skinModel: skinModel ?? "classic",
        skinSource: skinSource ?? null,
        skinUsernameOverride: skinUsernameOverride ?? null,
      };
      return updated;
    });
    if (!updated) throw new Error("Account not found");
    return updated;
  },

  async getLocalSkinDataUrl(skinPath: string): Promise<string | null> {
    if (isTauriRuntime()) return tauriApi.getLocalSkinDataUrl(skinPath);
    return null;
  },

  async setAccountCape(accountId: string, capePath: string | null): Promise<Account> {
    if (isTauriRuntime()) return tauriApi.setAccountCape(accountId, capePath);
    let updated: Account | null = null;
    mockAccounts = mockAccounts.map((acc) => {
      if (acc.id !== accountId) return acc;
      updated = { ...acc, capePath, capeSource: capePath ? "local" : null };
      return updated;
    });
    if (!updated) throw new Error("Account not found");
    return updated;
  },

  async getCapeDataUrl(capePath: string): Promise<string | null> {
    if (isTauriRuntime()) return tauriApi.getCapeDataUrl(capePath);
    return null;
  },

  async startMicrosoftLogin(): Promise<MicrosoftDeviceCode> {
    if (isTauriRuntime()) return tauriApi.startMicrosoftLogin();
    return {
      flowId: "preview-flow",
      userCode: "PREVIEW1",
      verificationUri: "https://www.microsoft.com/link",
      expiresIn: 900,
      interval: 5,
      message: "Preview mode: confirm the code on Microsoft to finish login.",
    };
  },

  async pollMicrosoftLogin(flowId: string): Promise<MicrosoftPollResult> {
    if (isTauriRuntime()) return tauriApi.pollMicrosoftLogin(flowId);
    const account: Account = {
      id: `acc-ms-${Date.now()}`,
      username: "PremiumPlayer",
      uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5",
      accountType: "microsoft",
      skinUrl: null,
      createdAt: new Date().toISOString(),
      lastUsedAt: new Date().toISOString(),
    };
    mockAccounts = [...mockAccounts, account];
    mockSettings = { ...mockSettings, activeAccountId: account.id };
    return { status: "success", account, message: "Preview login success", interval: null };
  },

  async saveBackgroundImage(sourcePath: string): Promise<string> {
    if (isTauriRuntime()) return tauriApi.saveBackgroundImage(sourcePath);
    return sourcePath;
  },

  async getBackgroundImageDataUrl(imagePath: string): Promise<string | null> {
    if (isTauriRuntime()) return tauriApi.getBackgroundImageDataUrl(imagePath);
    return null;
  },

  async pickSkinPngFile(): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const selected = await openDialog({
      multiple: false,
      title: "Select Minecraft Skin (.png, 64x64 or 64x32)",
      filters: [
        {
          name: "PNG Skin Image",
          extensions: ["png"],
        },
      ],
    });
    if (typeof selected === "string") return selected;
    return null;
  },

  async pickCapePngFile(): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const selected = await openDialog({
      multiple: false,
      title: "Select Cape Texture (.png, 64x32)",
      filters: [
        {
          name: "PNG Cape Texture",
          extensions: ["png"],
        },
      ],
    });
    if (typeof selected === "string") return selected;
    return null;
  },

  async pickBackgroundImageFile(): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const selected = await openDialog({
      multiple: false,
      title: "Select Launcher Background Image",
      filters: [
        {
          name: "Images",
          extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp"],
        },
      ],
    });
    if (typeof selected === "string") return selected;
    return null;
  },

  async listInstances(): Promise<Instance[]> {
    if (isTauriRuntime()) return tauriApi.listInstances();
    return [...mockInstances];
  },

  async createInstance(request: CreateInstanceRequest): Promise<Instance> {
    if (isTauriRuntime()) return tauriApi.createInstance(request);
    const inst: Instance = {
      id: `inst-${Date.now()}`,
      name: request.name,
      mcVersion: request.mcVersion,
      loader: request.loader,
      loaderVersion: request.loaderVersion ?? null,
      iconPath: null,
      gameDir: `${mockSettings.instancesDir}\\${request.name.toLowerCase().replace(/\s+/g, "-")}`,
      javaPath: null,
      minMemoryMb: 1024,
      maxMemoryMb: request.maxMemoryMb ?? mockSettings.defaultMaxMemoryMb,
      jvmArgs: [],
      gcProfile: request.gcProfile ?? mockSettings.defaultGcProfile,
      useHypercraftAgent: request.useHypercraftAgent ?? true,
      resolutionWidth: null,
      resolutionHeight: null,
      fullscreen: false,
      modpackSource: null,
      modpackVersion: null,
      playTimeSeconds: 0,
      createdAt: new Date().toISOString(),
      lastPlayedAt: null,
    };
    mockInstances = [inst, ...mockInstances];
    mockMods[inst.id] = [];
    return inst;
  },

  async updateInstance(request: UpdateInstanceRequest): Promise<Instance> {
    if (isTauriRuntime()) return tauriApi.updateInstance(request);
    let updated: Instance | null = null;
    mockInstances = mockInstances.map((i) => {
      if (i.id !== request.id) return i;
      updated = {
        ...i,
        name: request.name ?? i.name,
        mcVersion: request.mcVersion ?? i.mcVersion,
        loader: request.loader ?? i.loader,
        loaderVersion: request.loaderVersion !== undefined ? request.loaderVersion : i.loaderVersion,
        javaPath: request.javaPath !== undefined ? request.javaPath : i.javaPath,
        minMemoryMb: request.minMemoryMb !== undefined ? request.minMemoryMb : i.minMemoryMb,
        maxMemoryMb: request.maxMemoryMb !== undefined ? request.maxMemoryMb : i.maxMemoryMb,
        jvmArgs: request.jvmArgs ?? i.jvmArgs,
        gcProfile: request.gcProfile ?? i.gcProfile,
        useHypercraftAgent: request.useHypercraftAgent ?? i.useHypercraftAgent,
        resolutionWidth: request.resolutionWidth !== undefined ? request.resolutionWidth : i.resolutionWidth,
        resolutionHeight: request.resolutionHeight !== undefined ? request.resolutionHeight : i.resolutionHeight,
        fullscreen: request.fullscreen ?? i.fullscreen,
      };
      return updated;
    });
    if (!updated) throw new Error("Instance not found");
    return updated;
  },

  async deleteInstance(instanceId: string): Promise<void> {
    if (isTauriRuntime()) return tauriApi.deleteInstance(instanceId);
    mockInstances = mockInstances.filter((i) => i.id !== instanceId);
  },

  async getSettings(): Promise<LauncherSettings> {
    if (isTauriRuntime()) return tauriApi.getSettings();
    return { ...mockSettings };
  },

  async saveSettings(settings: LauncherSettings): Promise<LauncherSettings> {
    if (isTauriRuntime()) return tauriApi.saveSettings(settings);
    mockSettings = { ...settings };
    return { ...mockSettings };
  },

  async openInstanceFolder(instanceId: string): Promise<void> {
    if (isTauriRuntime()) return tauriApi.openInstanceFolder(instanceId);
  },

  async listMcVersions(includeSnapshots = false): Promise<McVersionInfo[]> {
    if (isTauriRuntime()) return tauriApi.listMcVersions(includeSnapshots);
    const base: McVersionInfo[] = [
      { id: "1.21.4", versionType: "release", releaseTime: "2024-12-03", url: "" },
      { id: "1.21.1", versionType: "release", releaseTime: "2024-08-08", url: "" },
      { id: "1.20.4", versionType: "release", releaseTime: "2023-12-07", url: "" },
      { id: "1.20.1", versionType: "release", releaseTime: "2023-06-12", url: "" },
      { id: "1.19.4", versionType: "release", releaseTime: "2023-03-14", url: "" },
      { id: "1.18.2", versionType: "release", releaseTime: "2022-02-28", url: "" },
      { id: "1.16.5", versionType: "release", releaseTime: "2021-01-15", url: "" },
      { id: "1.12.2", versionType: "release", releaseTime: "2017-09-18", url: "" },
      { id: "1.8.9", versionType: "release", releaseTime: "2015-12-09", url: "" },
    ];
    if (includeSnapshots) {
      base.unshift({ id: "25w05a", versionType: "snapshot", releaseTime: "2025-01-29", url: "" });
    }
    return base;
  },

  async listLoaderVersions(loader: ModLoader, mcVersion: string): Promise<LoaderVersionInfo[]> {
    if (isTauriRuntime()) return tauriApi.listLoaderVersions(loader, mcVersion);
    if (loader === "vanilla") return [];
    return [
      { version: "0.16.10", stable: true, mcVersion },
      { version: "0.16.9", stable: true, mcVersion },
      { version: "0.16.5", stable: false, mcVersion },
    ];
  },

  async launchInstance(instanceId: string, accountId?: string | null): Promise<LaunchResult> {
    if (isTauriRuntime()) return tauriApi.launchInstance(instanceId, accountId);
    return {
      instanceId,
      pid: 42069,
      commandPreview: "java -Xms1024M -Xmx4096M -XX:+UseZGC -javaagent:hypercraft-agent.jar ...",
      startedAt: new Date().toISOString(),
    };
  },

  async stopInstance(instanceId: string): Promise<void> {
    if (isTauriRuntime()) return tauriApi.stopInstance(instanceId);
  },

  async getInstanceLogs(instanceId: string): Promise<LogEntry[]> {
    if (isTauriRuntime()) return tauriApi.getInstanceLogs(instanceId);
    return [
      {
        timestamp: new Date().toISOString(),
        level: "INFO",
        message: "[HyperCraft] Preview mode: launch inside Tauri desktop app for live JVM logs.",
      },
    ];
  },

  async getSystemSpecs(): Promise<SystemSpecs> {
    if (isTauriRuntime()) return tauriApi.getSystemSpecs();
    return {
      osName: "Windows 11",
      osVersion: "10.0.22631",
      cpuBrand: "AMD Ryzen 7 7800X3D 8-Core Processor",
      cpuCores: 8,
      cpuThreads: 16,
      totalMemoryMb: 32768,
      availableMemoryMb: 21504,
      recommendedMcMemoryMb: 8192,
      recommendedGcProfile: "zgc",
      maxSafeMemoryMb: 10240,
    };
  },

  async detectJavaInstallations(): Promise<JavaInstallation[]> {
    if (isTauriRuntime()) return tauriApi.detectJavaInstallations();
    return [
      {
        path: "C:\\Program Files\\Eclipse Adoptium\\jdk-21.0.5\\bin\\java.exe",
        version: "21.0.5",
        majorVersion: 21,
        vendor: "Eclipse Adoptium",
        arch: "x86_64",
        is64bit: true,
      },
    ];
  },

  async installAdoptiumJava(majorVersion: number): Promise<JavaInstallation> {
    if (isTauriRuntime()) return tauriApi.installAdoptiumJava(majorVersion);
    return {
      path: `C:\\Users\\Player\\AppData\\Roaming\\HyperCraft\\runtimes\\temurin-${majorVersion}\\bin\\java.exe`,
      version: `${majorVersion}.0.5`,
      majorVersion,
      vendor: "Eclipse Adoptium",
      arch: "x86_64",
      is64bit: true,
    };
  },

  async generateJvmFlags(request: JvmFlagsRequest): Promise<JvmFlagsResponse> {
    if (isTauriRuntime()) return tauriApi.generateJvmFlags(request);
    const flags = [
      `-Xms${request.minMemoryMb}M`,
      `-Xmx${request.maxMemoryMb}M`,
      "-XX:+UnlockExperimentalVMOptions",
      "-XX:+AlwaysPreTouch",
    ];
    if (request.gcProfile === "zgc") {
      flags.push("-XX:+UseZGC", "-XX:+ZGenerational");
    } else if (request.gcProfile === "shenandoah") {
      flags.push("-XX:+UseShenandoahGC");
    } else if (request.gcProfile === "aikar") {
      flags.push("-XX:+UseG1GC", "-XX:MaxGCPauseMillis=200", "-XX:G1NewSizePercent=30");
    } else if (request.gcProfile === "g1LowLatency") {
      flags.push("-XX:+UseG1GC", "-XX:MaxGCPauseMillis=50", "-XX:+ParallelRefProcEnabled");
    }
    if (request.useHypercraftAgent) {
      flags.push("-javaagent:hypercraft-agent.jar=intervalMs=2000,softGcThreshold=88,enableSoftGc=true");
    }
    flags.push(...request.extraArgs);
    return {
      flags,
      gcProfile: request.gcProfile,
      explanation: `Optimized ${request.gcProfile} profile configured for ${request.maxMemoryMb} MB heap.`,
    };
  },

  async getRecommendedFpsMods(loader: ModLoader, mcVersion: string): Promise<RecommendedFpsMod[]> {
    if (isTauriRuntime()) return tauriApi.getRecommendedFpsMods(loader, mcVersion);
    return [
      {
        slug: "sodium",
        name: "Sodium",
        description: "Modern rendering engine replacement that massively boosts FPS and eliminates micro-stutter.",
        category: "Rendering",
        loaders: ["fabric", "quilt", "neoforge"],
        required: true,
        fpsImpact: "+150–300% FPS",
      },
      {
        slug: "lithium",
        name: "Lithium",
        description: "General-purpose optimization for game physics, mob AI, and chunk ticking.",
        category: "Logic & Tick",
        loaders: ["fabric", "quilt", "neoforge"],
        required: true,
        fpsImpact: "+30–50% Tick Speed",
      },
      {
        slug: "ferrite-core",
        name: "FerriteCore",
        description: "Reduces Minecraft memory usage by up to 45% to prevent GC lag spikes.",
        category: "Memory",
        loaders: ["fabric", "forge", "neoforge", "quilt"],
        required: true,
        fpsImpact: "-45% RAM Usage",
      },
      {
        slug: "immediatelyfast",
        name: "ImmediatelyFast",
        description: "Speeds up immediate-mode rendering for entities, block entities, HUD, and particles.",
        category: "Rendering",
        loaders: ["fabric", "forge", "neoforge", "quilt"],
        required: false,
        fpsImpact: "+25–60% FPS",
      },
      {
        slug: "entityculling",
        name: "EntityCulling",
        description: "Async path-tracing skips rendering entities and block entities hidden behind walls.",
        category: "Culling",
        loaders: ["fabric", "forge", "neoforge", "quilt"],
        required: false,
        fpsImpact: "+20–40% FPS",
      },
    ];
  },

  async optimizeSystemPrelaunch(pid?: number | null): Promise<PrelaunchOptimizationResult> {
    if (isTauriRuntime()) return tauriApi.optimizeSystemPrelaunch(pid);
    return {
      appliedTweaks: [
        "Verified available RAM headroom (> 8 GB free)",
        "Cleared stale launcher temporary cache",
        "Prepared HIGH_PRIORITY_CLASS elevation for Minecraft JVM",
      ],
      freedMemoryMb: 128,
      prioritySet: true,
      warnings: [],
    };
  },

  async importModpackFile(filePath: string, instanceName?: string | null): Promise<ModpackImportResult> {
    if (isTauriRuntime()) return tauriApi.importModpackFile(filePath, instanceName);
    const inst = await api.createInstance({
      name: instanceName || "Imported Modpack",
      mcVersion: "1.21.1",
      loader: "fabric",
      loaderVersion: "0.16.10",
    });
    return {
      instance: inst,
      format: filePath.endsWith(".mrpack") ? "modrinth" : "curseforge",
      modsInstalled: 42,
      overridesCopied: 18,
      warnings: [],
    };
  },

  async searchModrinth(params: {
    query: string;
    projectType?: string | null;
    mcVersion?: string | null;
    loader?: ModLoader | null;
    limit?: number | null;
    offset?: number | null;
  }): Promise<ModrinthSearchResponse> {
    if (isTauriRuntime()) return tauriApi.searchModrinth(params);
    return {
      hits: [
        {
          projectId: "fabulously-optimized",
          slug: "fabulously-optimized",
          title: "Fabulously Optimized",
          description: "A simple Minecraft modpack focusing on performance and graphics enhancements.",
          author: "robotkoer",
          iconUrl: null,
          downloads: 4_850_000,
          follows: 32_000,
          categories: ["optimization", "lightweight"],
          versions: ["1.21.4", "1.21.1", "1.20.4"],
          projectType: params.projectType || "modpack",
          dateModified: new Date().toISOString(),
        },
        {
          projectId: "sodium",
          slug: "sodium",
          title: "Sodium",
          description: "The fastest and most compatible rendering optimization mod for Minecraft.",
          author: "jellysquid3",
          iconUrl: null,
          downloads: 52_000_000,
          follows: 120_000,
          categories: ["optimization"],
          versions: ["1.21.4", "1.21.1", "1.20.1"],
          projectType: params.projectType || "mod",
          dateModified: new Date().toISOString(),
        },
      ],
      offset: params.offset ?? 0,
      limit: params.limit ?? 20,
      totalHits: 2,
    };
  },

  async getModrinthVersions(
    projectId: string,
    mcVersion?: string | null,
    loader?: ModLoader | null
  ): Promise<ModrinthVersion[]> {
    if (isTauriRuntime()) return tauriApi.getModrinthVersions(projectId, mcVersion, loader);
    return [];
  },

  async installModrinthModpack(
    projectId: string,
    versionId?: string | null,
    instanceName?: string | null
  ): Promise<ModpackImportResult> {
    if (isTauriRuntime()) {
      return tauriApi.installModrinthModpack(projectId, versionId, instanceName);
    }
    const inst = await api.createInstance({
      name: instanceName || projectId,
      mcVersion: "1.21.4",
      loader: "fabric",
    });
    return {
      instance: inst,
      format: "modrinth",
      modsInstalled: 28,
      overridesCopied: 12,
      warnings: [],
    };
  },

  async installModrinthMod(
    instanceId: string,
    projectId: string,
    versionId?: string | null
  ): Promise<InstalledMod> {
    if (isTauriRuntime()) return tauriApi.installModrinthMod(instanceId, projectId, versionId);
    const mod: InstalledMod = {
      filename: `${projectId}.jar`,
      name: projectId,
      enabled: true,
      sizeBytes: 320_000,
      path: `mods/${projectId}.jar`,
      modId: projectId,
      version: "1.0.0",
    };
    mockMods[instanceId] = [...(mockMods[instanceId] ?? []), mod];
    return mod;
  },

  async installModrinthAsset(
    instanceId: string,
    projectId: string,
    versionId: string | null,
    assetType: AssetType,
    world?: string | null
  ): Promise<InstalledMod> {
    if (isTauriRuntime()) {
      return tauriApi.installModrinthAsset(instanceId, projectId, versionId, assetType, world);
    }
    const folder =
      assetType === "resourcepack"
        ? "resourcepacks"
        : assetType === "shader"
          ? "shaderpacks"
          : `saves/${world ?? "World"}/datapacks`;
    return {
      filename: `${projectId}.zip`,
      name: projectId,
      enabled: true,
      sizeBytes: 480_000,
      path: `${folder}/${projectId}.zip`,
      modId: null,
      version: "1.0.0",
    };
  },

  async installCurseForgeAsset(
    instanceId: string,
    projectId: number,
    fileId: number | null,
    assetType: AssetType,
    world?: string | null
  ): Promise<InstalledMod> {
    if (isTauriRuntime()) {
      return tauriApi.installCurseForgeAsset(instanceId, projectId, fileId, assetType, world);
    }
    const folder =
      assetType === "resourcepack"
        ? "resourcepacks"
        : assetType === "shader"
          ? "shaderpacks"
          : `saves/${world ?? "World"}/datapacks`;
    return {
      filename: `cf-${projectId}.zip`,
      name: `CurseForge #${projectId}`,
      enabled: true,
      sizeBytes: 480_000,
      path: `${folder}/cf-${projectId}.zip`,
      modId: null,
      version: null,
    };
  },

  async listInstanceWorlds(instanceId: string): Promise<string[]> {
    if (isTauriRuntime()) return tauriApi.listInstanceWorlds(instanceId);
    return ["World", "Test World"];
  },

  async checkModUpdates(instanceId: string): Promise<ModUpdateCheckResult> {
    if (isTauriRuntime()) return tauriApi.checkModUpdates(instanceId);
    return { updates: [], checked: (mockMods[instanceId] ?? []).length, warnings: [] };
  },

  async applyModUpdate(params: {
    instanceId: string;
    currentFilename: string;
    newFilename: string;
    downloadUrls: string[];
    sha1?: string | null;
  }): Promise<InstalledMod> {
    if (isTauriRuntime()) return tauriApi.applyModUpdate(params);
    const updated: InstalledMod = {
      filename: params.newFilename,
      name: params.newFilename.replace(/\.jar$/, ""),
      enabled: true,
      sizeBytes: 320_000,
      path: `mods/${params.newFilename}`,
      modId: null,
      version: "updated",
    };
    mockMods[params.instanceId] = (mockMods[params.instanceId] ?? []).map((m) =>
      m.filename === params.currentFilename ? updated : m
    );
    return updated;
  },

  async searchCurseForge(params: {
    query: string;
    projectType?: string | null;
    mcVersion?: string | null;
    loader?: ModLoader | null;
    limit?: number | null;
    offset?: number | null;
  }): Promise<ModrinthSearchResponse> {
    if (isTauriRuntime()) return tauriApi.searchCurseForge(params);
    return { hits: [], offset: 0, limit: 20, totalHits: 0 };
  },

  async installCurseForgeMod(
    instanceId: string,
    projectId: number,
    fileId?: number | null
  ): Promise<InstalledMod> {
    if (isTauriRuntime()) return tauriApi.installCurseForgeMod(instanceId, projectId, fileId);
    const mod: InstalledMod = {
      filename: `cf-${projectId}.jar`,
      name: `CF #${projectId}`,
      enabled: true,
      sizeBytes: 320_000,
      path: `mods/cf-${projectId}.jar`,
      modId: String(projectId),
      version: "1.0.0",
    };
    mockMods[instanceId] = [...(mockMods[instanceId] ?? []), mod];
    return mod;
  },

  async installCurseForgeModpack(
    projectId: number,
    fileId?: number | null,
    instanceName?: string | null
  ): Promise<ModpackImportResult> {
    if (isTauriRuntime()) {
      return tauriApi.installCurseForgeModpack(projectId, fileId, instanceName);
    }
    const inst = await api.createInstance({
      name: instanceName || `CurseForge #${projectId}`,
      mcVersion: "1.20.1",
      loader: "forge",
    });
    return {
      instance: inst,
      format: "curseforge",
      modsInstalled: 0,
      overridesCopied: 0,
      warnings: [],
    };
  },

  async installFpsModPack(instanceId: string): Promise<InstalledMod[]> {
    if (isTauriRuntime()) return tauriApi.installFpsModPack(instanceId);
    const added: InstalledMod[] = [
      {
        filename: "immediatelyfast-1.3.4.jar",
        name: "ImmediatelyFast",
        enabled: true,
        sizeBytes: 420_000,
        path: "mods/immediatelyfast-1.3.4.jar",
        modId: "immediatelyfast",
        version: "1.3.4",
      },
      {
        filename: "entityculling-1.7.2.jar",
        name: "EntityCulling",
        enabled: true,
        sizeBytes: 210_000,
        path: "mods/entityculling-1.7.2.jar",
        modId: "entityculling",
        version: "1.7.2",
      },
    ];
    mockMods[instanceId] = [...(mockMods[instanceId] ?? []), ...added];
    return added;
  },

  async listInstanceMods(instanceId: string): Promise<InstalledMod[]> {
    if (isTauriRuntime()) return tauriApi.listInstanceMods(instanceId);
    return [...(mockMods[instanceId] ?? [])];
  },

  async toggleInstanceMod(
    instanceId: string,
    filename: string,
    enabled: boolean
  ): Promise<InstalledMod> {
    if (isTauriRuntime()) return tauriApi.toggleInstanceMod(instanceId, filename, enabled);
    let result: InstalledMod | null = null;
    mockMods[instanceId] = (mockMods[instanceId] ?? []).map((m) => {
      if (m.filename !== filename) return m;
      const base = filename.replace(/\.disabled$/, "");
      result = {
        ...m,
        enabled,
        filename: enabled ? base : `${base}.disabled`,
      };
      return result;
    });
    if (!result) throw new Error("Mod not found");
    return result;
  },

  async removeInstanceMod(instanceId: string, filename: string): Promise<void> {
    if (isTauriRuntime()) return tauriApi.removeInstanceMod(instanceId, filename);
    mockMods[instanceId] = (mockMods[instanceId] ?? []).filter((m) => m.filename !== filename);
  },

  async pickModpackFile(): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const selected = await openDialog({
      multiple: false,
      title: "Select Modpack Archive (.mrpack, CurseForge .zip, SKlauncher/MultiMC .zip)",
      filters: [
        {
          name: "Modpack Archives",
          extensions: ["mrpack", "zip"],
        },
      ],
    });
    if (typeof selected === "string") return selected;
    return null;
  },

  async openExternal(url: string): Promise<void> {
    if (isTauriRuntime()) {
      await openShell(url).catch(() => {
        window.open(url, "_blank", "noopener,noreferrer");
      });
      return;
    }
    window.open(url, "_blank", "noopener,noreferrer");
  },

  async pickDirectory(title = "Select Folder"): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const selected = await openDialog({
      directory: true,
      multiple: false,
      title,
    });
    if (typeof selected === "string") return selected;
    return null;
  },

  async pickJavaExecutable(): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const selected = await openDialog({
      multiple: false,
      title: "Select Java Executable (java.exe / javaw.exe)",
      filters: [
        {
          name: "Java Executable",
          extensions: ["exe"],
        },
      ],
    });
    if (typeof selected === "string") return selected;
    return null;
  },

  async linkInstanceModpack(instanceId: string, input: string): Promise<Instance> {
    if (isTauriRuntime()) return tauriApi.linkInstanceModpack(instanceId, input);
    throw new Error("Tauri runtime required to link modpack.");
  },

  async checkModpackUpdate(instanceId: string): Promise<ModpackUpdateCheckResult> {
    if (isTauriRuntime()) return tauriApi.checkModpackUpdate(instanceId);
    return {
      linked: false,
      platform: null,
      projectId: null,
      modpackName: null,
      currentVersion: null,
      currentFileId: null,
      latestVersion: null,
      latestFileId: null,
      hasUpdate: false,
      availableVersions: [],
      warning: null,
    };
  },

  async updateInstanceModpackOnline(
    instanceId: string,
    versionId?: string | null
  ): Promise<ModpackUpdateApplyResult> {
    if (isTauriRuntime()) return tauriApi.updateInstanceModpackOnline(instanceId, versionId);
    throw new Error("Tauri runtime required to update modpack.");
  },

  async updateInstanceModpackFromFile(
    instanceId: string,
    filePath: string
  ): Promise<ModpackUpdateApplyResult> {
    if (isTauriRuntime()) return tauriApi.updateInstanceModpackFromFile(instanceId, filePath);
    throw new Error("Tauri runtime required to update modpack.");
  },

  async loginCustomAuthServer(
    serverUrl: string,
    username: string,
    password: string
  ): Promise<Account> {
    if (isTauriRuntime()) return tauriApi.loginCustomAuthServer(serverUrl, username, password);
    throw new Error("Tauri runtime required.");
  },

  async registerCustomAuthServer(
    serverUrl: string,
    username: string,
    password: string
  ): Promise<Account> {
    if (isTauriRuntime()) return tauriApi.registerCustomAuthServer(serverUrl, username, password);
    throw new Error("Tauri runtime required.");
  },

  async checkServerMods(
    instanceId: string,
    serverAddress: string
  ): Promise<ServerModCheckResult> {
    if (isTauriRuntime()) return tauriApi.checkServerMods(instanceId, serverAddress);
    throw new Error("Tauri runtime required.");
  },

  async listenEvent<T>(eventName: string, handler: (payload: T) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) {
      return () => {};
    }
    return listen<T>(eventName, (event) => handler(event.payload));
  },
};

export function parseTelemetryLine(message: string): TelemetrySnapshot | null {
  const marker = "[HYPERCRAFT_TELEMETRY]";
  const idx = message.indexOf(marker);
  if (idx === -1) return null;
  const raw = message.slice(idx + marker.length).trim();
  try {
    const parsed = JSON.parse(raw) as Partial<TelemetrySnapshot>;
    if (typeof parsed.heapUsedMb === "number" && typeof parsed.heapMaxMb === "number") {
      return {
        timestampMs: parsed.timestampMs ?? Date.now(),
        uptimeMs: parsed.uptimeMs ?? 0,
        heapUsedMb: parsed.heapUsedMb,
        heapCommittedMb: parsed.heapCommittedMb ?? parsed.heapUsedMb,
        heapMaxMb: parsed.heapMaxMb,
        heapOccupancyPct:
          parsed.heapOccupancyPct ??
          (parsed.heapMaxMb > 0 ? (parsed.heapUsedMb / parsed.heapMaxMb) * 100 : 0),
        nonHeapMb: parsed.nonHeapMb ?? 0,
        gcCount: parsed.gcCount ?? 0,
        gcTimeMs: parsed.gcTimeMs ?? 0,
        liveThreads: parsed.liveThreads ?? 0,
        daemonThreads: parsed.daemonThreads ?? 0,
        processCpuPct: parsed.processCpuPct ?? 0,
        systemCpuPct: parsed.systemCpuPct ?? 0,
        softGcTriggered: Boolean(parsed.softGcTriggered),
        softGcCount: parsed.softGcCount ?? 0,
      };
    }
  } catch {
    return null;
  }
  return null;
}
