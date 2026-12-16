export type ModLoader = "vanilla" | "fabric" | "forge" | "neoforge" | "quilt";

export type AccountType = "offline" | "microsoft" | "custom";

export type GcProfile =
  | "aikar"
  | "zgc"
  | "shenandoah"
  | "g1LowLatency"
  | "custom";

export type ModpackFormat =
  | "modrinth"
  | "curseforge"
  | "sklauncher"
  | "multimc"
  | "unknown";

export interface Account {
  id: string;
  username: string;
  uuid: string;
  accountType: AccountType;
  skinUrl: string | null;
  skinPath?: string | null;
  skinModel?: string | null;
  skinSource?: string | null;
  skinUsernameOverride?: string | null;
  capePath?: string | null;
  capeSource?: string | null;
  authServerUrl?: string | null;
  createdAt: string;
  lastUsedAt: string | null;
}

export interface MicrosoftDeviceCode {
  flowId: string;
  userCode: string;
  verificationUri: string;
  expiresIn: number;
  interval: number;
  message: string;
}

export interface MicrosoftPollResult {
  status: "pending" | "success" | "error";
  account: Account | null;
  message: string | null;
  interval: number | null;
}

export interface ResolvedSkin {
  username: string;
  found: boolean;
  source: string | null;
  model: string;
  skinDataUrl: string | null;
  savedPath: string | null;
}

export interface Instance {
  id: string;
  name: string;
  mcVersion: string;
  loader: ModLoader;
  loaderVersion: string | null;
  iconPath: string | null;
  gameDir: string;
  javaPath: string | null;
  minMemoryMb: number | null;
  maxMemoryMb: number | null;
  jvmArgs: string[];
  gcProfile: GcProfile;
  useHypercraftAgent: boolean;
  resolutionWidth: number | null;
  resolutionHeight: number | null;
  fullscreen: boolean;
  modpackSource: string | null;
  modpackVersion: string | null;
  modpackPlatform?: string | null;
  modpackProjectId?: string | null;
  modpackFileId?: string | null;
  playTimeSeconds: number;
  createdAt: string;
  lastPlayedAt: string | null;
}

export interface CreateInstanceRequest {
  name: string;
  mcVersion: string;
  loader: ModLoader;
  loaderVersion?: string | null;
  maxMemoryMb?: number | null;
  gcProfile?: GcProfile | null;
  useHypercraftAgent?: boolean | null;
}

export interface UpdateInstanceRequest {
  id: string;
  name?: string | null;
  mcVersion?: string | null;
  loader?: ModLoader | null;
  loaderVersion?: string | null;
  iconPath?: string | null;
  javaPath?: string | null;
  minMemoryMb?: number | null;
  maxMemoryMb?: number | null;
  jvmArgs?: string[] | null;
  gcProfile?: GcProfile | null;
  useHypercraftAgent?: boolean | null;
  resolutionWidth?: number | null;
  resolutionHeight?: number | null;
  fullscreen?: boolean | null;
}

export interface LauncherSettings {
  instancesDir: string;
  javaPath: string | null;
  defaultMinMemoryMb: number;
  defaultMaxMemoryMb: number;
  defaultGcProfile: GcProfile;
  enableHypercraftAgent: boolean;
  enableHighPriority: boolean;
  enableGamemodeTweaks: boolean;
  closeLauncherOnLaunch: boolean;
  concurrentDownloads: number;
  activeAccountId: string | null;
  enableMultiPlatformSkins?: boolean;
  skinProviders?: string[];
  enableDiscordRpc?: boolean;
  discordClientId?: string | null;
  curseforgeApiKey?: string | null;
  language?: "vi" | "en";
  backgroundImagePath?: string | null;
  backgroundOpacity?: number;
  backgroundBrightness?: number;
  backgroundBlur?: number;
}

export interface McVersionInfo {
  id: string;
  versionType: string;
  releaseTime: string;
  url: string;
}

export interface LoaderVersionInfo {
  version: string;
  stable: boolean;
  mcVersion: string | null;
}

export interface LaunchResult {
  instanceId: string;
  pid: number;
  commandPreview: string;
  startedAt: string;
}

export interface LogEntry {
  timestamp: string;
  level: string;
  message: string;
}

export interface SystemSpecs {
  osName: string;
  osVersion: string;
  cpuBrand: string;
  cpuCores: number;
  cpuThreads: number;
  totalMemoryMb: number;
  availableMemoryMb: number;
  recommendedMcMemoryMb: number;
  recommendedGcProfile: GcProfile;
  maxSafeMemoryMb: number;
}

export interface JavaInstallation {
  path: string;
  version: string;
  majorVersion: number;
  vendor: string;
  arch: string;
  is64bit: boolean;
}

export interface JvmFlagsRequest {
  minMemoryMb: number;
  maxMemoryMb: number;
  gcProfile: GcProfile;
  cpuThreads?: number | null;
  useHypercraftAgent: boolean;
  agentJarPath?: string | null;
  extraArgs: string[];
}

export interface JvmFlagsResponse {
  flags: string[];
  gcProfile: GcProfile;
  explanation: string;
}

export interface RecommendedFpsMod {
  slug: string;
  name: string;
  description: string;
  category: string;
  loaders: ModLoader[];
  required: boolean;
  fpsImpact: string;
}

export interface PrelaunchOptimizationResult {
  appliedTweaks: string[];
  freedMemoryMb: number | null;
  prioritySet: boolean;
  warnings: string[];
}

export interface ModpackImportResult {
  instance: Instance;
  format: ModpackFormat;
  modsInstalled: number;
  overridesCopied: number;
  warnings: string[];
}

export interface ModrinthSearchResult {
  projectId: string;
  slug: string;
  title: string;
  description: string;
  author: string;
  iconUrl: string | null;
  downloads: number;
  follows: number;
  categories: string[];
  versions: string[];
  projectType: string;
  dateModified: string;
}

export interface ModrinthSearchResponse {
  hits: ModrinthSearchResult[];
  offset: number;
  limit: number;
  totalHits: number;
}

export interface ModrinthFile {
  url: string;
  filename: string;
  primary: boolean;
  size: number;
  sha1: string | null;
  sha512: string | null;
}

export interface ModrinthVersion {
  id: string;
  projectId: string;
  name: string;
  versionNumber: string;
  gameVersions: string[];
  loaders: string[];
  versionType: string;
  files: ModrinthFile[];
  datePublished: string;
}

export interface InstalledMod {
  filename: string;
  name: string;
  enabled: boolean;
  sizeBytes: number;
  path: string;
  modId: string | null;
  version: string | null;
}

export interface ModUpdateInfo {
  filename: string;
  name: string;
  projectId: string;
  currentVersion: string;
  latestVersion: string;
  newFilename: string;
  downloadUrls: string[];
  sha1: string | null;
  source: "modrinth" | "curseforge";
  versionType: string;
}

export interface ModUpdateCheckResult {
  updates: ModUpdateInfo[];
  checked: number;
  warnings: string[];
}

export interface ModpackVersionOption {
  versionId: string;
  versionName: string;
  fileName: string | null;
  mcVersions: string[];
  loaders: string[];
  publishedAt: string | null;
  releaseType: string;
}

export interface ModpackUpdateCheckResult {
  linked: boolean;
  platform: string | null;
  projectId: string | null;
  modpackName: string | null;
  currentVersion: string | null;
  currentFileId: string | null;
  latestVersion: string | null;
  latestFileId: string | null;
  hasUpdate: boolean;
  availableVersions: ModpackVersionOption[];
  warning: string | null;
}

export interface ModpackUpdateApplyResult {
  instance: Instance;
  modsInstalled: number;
  modsFailed: number;
  overridesApplied: number;
  backupPath: string | null;
  warnings: string[];
}

export interface ServerModDiff {
  modId: string;
  serverVersion: string;
  clientVersion: string | null;
  clientFilename: string | null;
  disabledFilename: string | null;
}

export interface ServerModCheckResult {
  serverAddress: string;
  serverVersion: string | null;
  motd: string | null;
  playersOnline: number | null;
  playersMax: number | null;
  serverModCount: number;
  clientModCount: number;
  serverExposesMods: boolean;
  readyToJoin: boolean;
  missingMods: ServerModDiff[];
  versionMismatches: ServerModDiff[];
  serverOnlyMods: ServerModDiff[];
  clientOnlyMods: string[];
  note: string | null;
}

export type AssetType = "resourcepack" | "shader" | "datapack";
