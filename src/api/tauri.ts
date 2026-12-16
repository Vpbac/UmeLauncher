import { invoke } from "@tauri-apps/api/core";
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

// ============================================================================
// Accounts
// ============================================================================

export function listAccounts(): Promise<Account[]> {
  return invoke<Account[]>("list_accounts");
}

export function createOfflineAccount(username: string): Promise<Account> {
  return invoke<Account>("create_offline_account", { username });
}

export function deleteAccount(accountId: string): Promise<void> {
  return invoke<void>("delete_account", { accountId });
}

export function setActiveAccount(
  accountId: string | null
): Promise<LauncherSettings> {
  return invoke<LauncherSettings>("set_active_account", { accountId });
}

// ============================================================================
// Skins
// ============================================================================

export function resolvePlayerSkin(
  username: string,
  preferredSource?: string | null
): Promise<ResolvedSkin> {
  return invoke<ResolvedSkin>("resolve_player_skin", {
    username,
    preferredSource: preferredSource ?? null,
  });
}

export function setAccountSkin(
  accountId: string,
  skinPath: string | null,
  skinModel?: string | null,
  skinSource?: string | null,
  skinUsernameOverride?: string | null
): Promise<Account> {
  return invoke<Account>("set_account_skin", {
    accountId,
    skinPath,
    skinModel: skinModel ?? null,
    skinSource: skinSource ?? null,
    skinUsernameOverride: skinUsernameOverride ?? null,
  });
}

export function getLocalSkinDataUrl(skinPath: string): Promise<string | null> {
  return invoke<string | null>("get_local_skin_data_url", { skinPath });
}

export function setAccountCape(
  accountId: string,
  capePath: string | null
): Promise<Account> {
  return invoke<Account>("set_account_cape", { accountId, capePath });
}

export function getCapeDataUrl(capePath: string): Promise<string | null> {
  return invoke<string | null>("get_cape_data_url", { capePath });
}

// ============================================================================
// Microsoft Premium Login
// ============================================================================

export function startMicrosoftLogin(): Promise<MicrosoftDeviceCode> {
  return invoke<MicrosoftDeviceCode>("start_microsoft_login");
}

export function pollMicrosoftLogin(flowId: string): Promise<MicrosoftPollResult> {
  return invoke<MicrosoftPollResult>("poll_microsoft_login", { flowId });
}

// ============================================================================
// Background Image
// ============================================================================

export function saveBackgroundImage(sourcePath: string): Promise<string> {
  return invoke<string>("save_background_image", { sourcePath });
}

export function getBackgroundImageDataUrl(imagePath: string): Promise<string | null> {
  return invoke<string | null>("get_background_image_data_url", { imagePath });
}

// ============================================================================
// Instances & Settings
// ============================================================================

export function listInstances(): Promise<Instance[]> {
  return invoke<Instance[]>("list_instances");
}

export function createInstance(
  request: CreateInstanceRequest
): Promise<Instance> {
  return invoke<Instance>("create_instance", { request });
}

export function updateInstance(
  request: UpdateInstanceRequest
): Promise<Instance> {
  return invoke<Instance>("update_instance", { request });
}

export function deleteInstance(instanceId: string): Promise<void> {
  return invoke<void>("delete_instance", { instanceId });
}

export function getSettings(): Promise<LauncherSettings> {
  return invoke<LauncherSettings>("get_settings");
}

export function saveSettings(
  settings: LauncherSettings
): Promise<LauncherSettings> {
  return invoke<LauncherSettings>("save_settings", { settings });
}

export function openInstanceFolder(instanceId: string): Promise<void> {
  return invoke<void>("open_instance_folder", { instanceId });
}

// ============================================================================
// Minecraft Core & Launching
// ============================================================================

export function listMcVersions(
  includeSnapshots?: boolean
): Promise<McVersionInfo[]> {
  return invoke<McVersionInfo[]>("list_mc_versions", {
    includeSnapshots: includeSnapshots ?? false,
  });
}

export function listLoaderVersions(
  loader: ModLoader,
  mcVersion: string
): Promise<LoaderVersionInfo[]> {
  return invoke<LoaderVersionInfo[]>("list_loader_versions", {
    loader,
    mcVersion,
  });
}

export function launchInstance(
  instanceId: string,
  accountId?: string | null
): Promise<LaunchResult> {
  return invoke<LaunchResult>("launch_instance", {
    instanceId,
    accountId: accountId ?? null,
  });
}

export function stopInstance(instanceId: string): Promise<void> {
  return invoke<void>("stop_instance", { instanceId });
}

export function getInstanceLogs(instanceId: string): Promise<LogEntry[]> {
  return invoke<LogEntry[]>("get_instance_logs", { instanceId });
}

// ============================================================================
// Optimizer & Java Runtime
// ============================================================================

export function getSystemSpecs(): Promise<SystemSpecs> {
  return invoke<SystemSpecs>("get_system_specs");
}

export function detectJavaInstallations(): Promise<JavaInstallation[]> {
  return invoke<JavaInstallation[]>("detect_java_installations");
}

export function installAdoptiumJava(
  majorVersion: number
): Promise<JavaInstallation> {
  return invoke<JavaInstallation>("install_adoptium_java", { majorVersion });
}

export function generateJvmFlags(
  request: JvmFlagsRequest
): Promise<JvmFlagsResponse> {
  return invoke<JvmFlagsResponse>("generate_jvm_flags", { request });
}

export function getRecommendedFpsMods(
  loader: ModLoader,
  mcVersion: string
): Promise<RecommendedFpsMod[]> {
  return invoke<RecommendedFpsMod[]>("get_recommended_fps_mods", {
    loader,
    mcVersion,
  });
}

export function optimizeSystemPrelaunch(
  pid?: number | null
): Promise<PrelaunchOptimizationResult> {
  return invoke<PrelaunchOptimizationResult>("optimize_system_prelaunch", {
    pid: pid ?? null,
  });
}

// ============================================================================
// Modpacks & Modrinth
// ============================================================================

export function importModpackFile(
  filePath: string,
  instanceName?: string | null
): Promise<ModpackImportResult> {
  return invoke<ModpackImportResult>("import_modpack_file", {
    filePath,
    instanceName: instanceName ?? null,
  });
}

export function searchModrinth(params: {
  query: string;
  projectType?: string | null;
  mcVersion?: string | null;
  loader?: ModLoader | null;
  limit?: number | null;
  offset?: number | null;
}): Promise<ModrinthSearchResponse> {
  return invoke<ModrinthSearchResponse>("search_modrinth", {
    query: params.query,
    projectType: params.projectType ?? null,
    mcVersion: params.mcVersion ?? null,
    loader: params.loader ?? null,
    limit: params.limit ?? null,
    offset: params.offset ?? null,
  });
}

export function getModrinthVersions(
  projectId: string,
  mcVersion?: string | null,
  loader?: ModLoader | null
): Promise<ModrinthVersion[]> {
  return invoke<ModrinthVersion[]>("get_modrinth_versions", {
    projectId,
    mcVersion: mcVersion ?? null,
    loader: loader ?? null,
  });
}

export function installModrinthModpack(
  projectId: string,
  versionId?: string | null,
  instanceName?: string | null
): Promise<ModpackImportResult> {
  return invoke<ModpackImportResult>("install_modrinth_modpack", {
    projectId,
    versionId: versionId ?? null,
    instanceName: instanceName ?? null,
  });
}

export function installModrinthMod(
  instanceId: string,
  projectId: string,
  versionId?: string | null
): Promise<InstalledMod> {
  return invoke<InstalledMod>("install_modrinth_mod", {
    instanceId,
    projectId,
    versionId: versionId ?? null,
  });
}

export function installModrinthAsset(
  instanceId: string,
  projectId: string,
  versionId: string | null,
  assetType: AssetType,
  world?: string | null
): Promise<InstalledMod> {
  return invoke<InstalledMod>("install_modrinth_asset", {
    instanceId,
    projectId,
    versionId: versionId ?? null,
    assetType,
    world: world ?? null,
  });
}

export function installCurseForgeAsset(
  instanceId: string,
  projectId: number,
  fileId: number | null,
  assetType: AssetType,
  world?: string | null
): Promise<InstalledMod> {
  return invoke<InstalledMod>("install_curseforge_asset", {
    instanceId,
    projectId,
    fileId: fileId ?? null,
    assetType,
    world: world ?? null,
  });
}

export function listInstanceWorlds(instanceId: string): Promise<string[]> {
  return invoke<string[]>("list_instance_worlds", { instanceId });
}

export function checkModUpdates(instanceId: string): Promise<ModUpdateCheckResult> {
  return invoke<ModUpdateCheckResult>("check_mod_updates", { instanceId });
}

export function applyModUpdate(params: {
  instanceId: string;
  currentFilename: string;
  newFilename: string;
  downloadUrls: string[];
  sha1?: string | null;
}): Promise<InstalledMod> {
  return invoke<InstalledMod>("apply_mod_update", {
    instanceId: params.instanceId,
    currentFilename: params.currentFilename,
    newFilename: params.newFilename,
    downloadUrls: params.downloadUrls,
    sha1: params.sha1 ?? null,
  });
}

export function searchCurseForge(params: {
  query: string;
  projectType?: string | null;
  mcVersion?: string | null;
  loader?: ModLoader | null;
  limit?: number | null;
  offset?: number | null;
}): Promise<ModrinthSearchResponse> {
  return invoke<ModrinthSearchResponse>("search_curseforge", {
    query: params.query,
    projectType: params.projectType ?? null,
    mcVersion: params.mcVersion ?? null,
    loader: params.loader ?? null,
    limit: params.limit ?? null,
    offset: params.offset ?? null,
  });
}

export function installCurseForgeMod(
  instanceId: string,
  projectId: number,
  fileId?: number | null
): Promise<InstalledMod> {
  return invoke<InstalledMod>("install_curseforge_mod", {
    instanceId,
    projectId,
    fileId: fileId ?? null,
  });
}

export function installCurseForgeModpack(
  projectId: number,
  fileId?: number | null,
  instanceName?: string | null
): Promise<ModpackImportResult> {
  return invoke<ModpackImportResult>("install_curseforge_modpack", {
    projectId,
    fileId: fileId ?? null,
    instanceName: instanceName ?? null,
  });
}

export function installFpsModPack(instanceId: string): Promise<InstalledMod[]> {
  return invoke<InstalledMod[]>("install_fps_mod_pack", { instanceId });
}

export function listInstanceMods(instanceId: string): Promise<InstalledMod[]> {
  return invoke<InstalledMod[]>("list_instance_mods", { instanceId });
}

export function toggleInstanceMod(
  instanceId: string,
  filename: string,
  enabled: boolean
): Promise<InstalledMod> {
  return invoke<InstalledMod>("toggle_instance_mod", {
    instanceId,
    filename,
    enabled,
  });
}

export function removeInstanceMod(
  instanceId: string,
  filename: string
): Promise<void> {
  return invoke<void>("remove_instance_mod", { instanceId, filename });
}

export function linkInstanceModpack(
  instanceId: string,
  input: string
): Promise<Instance> {
  return invoke<Instance>("link_instance_modpack", { instanceId, input });
}

export function checkModpackUpdate(
  instanceId: string
): Promise<ModpackUpdateCheckResult> {
  return invoke<ModpackUpdateCheckResult>("check_modpack_update", { instanceId });
}

export function updateInstanceModpackOnline(
  instanceId: string,
  versionId?: string | null
): Promise<ModpackUpdateApplyResult> {
  return invoke<ModpackUpdateApplyResult>("update_instance_modpack_online", {
    instanceId,
    versionId: versionId ?? null,
  });
}

export function updateInstanceModpackFromFile(
  instanceId: string,
  filePath: string
): Promise<ModpackUpdateApplyResult> {
  return invoke<ModpackUpdateApplyResult>("update_instance_modpack_from_file", {
    instanceId,
    filePath,
  });
}

export function loginCustomAuthServer(
  serverUrl: string,
  username: string,
  password: string
): Promise<Account> {
  return invoke<Account>("login_custom_auth_server", {
    serverUrl,
    username,
    password,
  });
}

export function registerCustomAuthServer(
  serverUrl: string,
  username: string,
  password: string
): Promise<Account> {
  return invoke<Account>("register_custom_auth_server", {
    serverUrl,
    username,
    password,
  });
}

export function checkServerMods(
  instanceId: string,
  serverAddress: string
): Promise<ServerModCheckResult> {
  return invoke<ServerModCheckResult>("check_server_mods", {
    instanceId,
    serverAddress,
  });
}
