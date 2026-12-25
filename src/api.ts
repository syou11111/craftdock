import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppConfig,
  ArchivedInstance,
  BackupItem,
  BedrockAddonEntry,
  ClientPackResult,
  CloneInstanceRequest,
  CopyServerDataRequest,
  CrashReportSummary,
  CreateInstanceRequest,
  ImportModpackRequest,
  ImportModpackResult,
  InstanceConfig,
  LibraryModItem,
  LibraryOverview,
  LibraryTemplatesInfo,
  ModEntry,
  ModSearchHit,
  ModSide,
  ModVersionOption,
  ModpackPreview,
  PlayitStatus,
  RuntimeStats,
  ServerLogEvent,
  ServerProperties,
  ServerType,
  SetupProgressEvent,
  SystemMemoryInfo,
  UpdateInstanceConfigRequest,
  VersionItem,
} from "./types";

export const api = {
  getSystemMemory: () => invoke<SystemMemoryInfo>("get_system_memory"),
  getAppDataDir: () => invoke<string>("get_app_data_dir"),
  getAppConfig: () => invoke<AppConfig>("get_app_config"),
  saveAppConfig: (cfg: AppConfig) => invoke<void>("save_app_config", { cfg }),
  listInstances: () => invoke<InstanceConfig[]>("list_instances"),
  listMcVersions: (serverType: ServerType) =>
    invoke<VersionItem[]>("list_mc_versions", { serverType }),
  listLoaderVersions: (serverType: ServerType, mcVersion: string) =>
    invoke<string[]>("list_loader_versions", { serverType, mcVersion }),
  createInstance: (req: CreateInstanceRequest) =>
    invoke<InstanceConfig>("create_instance", { req }),
  deleteInstance: (id: string) => invoke<void>("delete_instance", { id }),
  cloneInstance: (req: CloneInstanceRequest) =>
    invoke<InstanceConfig>("clone_instance", { req }),
  updateInstanceConfig: (req: UpdateInstanceConfigRequest) =>
    invoke<InstanceConfig>("update_instance_config", { req }),
  copyServerData: (req: CopyServerDataRequest) =>
    invoke<string[]>("copy_server_data", { req }),

  getServerProperties: (id: string) =>
    invoke<ServerProperties>("get_server_properties", { id }),
  saveServerProperties: (id: string, props: ServerProperties) =>
    invoke<void>("save_server_properties", { id, props }),

  startServer: (id: string) => invoke<void>("start_server", { id }),
  stopServer: () => invoke<void>("stop_server"),
  restartServer: (id: string) => invoke<void>("restart_server", { id }),
  forceKillServer: () => invoke<void>("force_kill_server"),
  sendServerCommand: (command: string) =>
    invoke<void>("send_server_command", { command }),
  getRuntimeStats: () => invoke<RuntimeStats>("get_runtime_stats"),
  getServerLogs: (id: string) =>
    invoke<ServerLogEvent[]>("get_server_logs", { id }),

  listBackups: (id: string) => invoke<BackupItem[]>("list_backups", { id }),
  createBackup: (id: string) => invoke<BackupItem>("create_backup", { id }),
  restoreBackup: (id: string, filename: string) =>
    invoke<void>("restore_backup", { id, filename }),
  deleteBackup: (id: string, filename: string) =>
    invoke<void>("delete_backup", { id, filename }),

  installGeyserAndFloodgate: (id: string) =>
    invoke<ModEntry[]>("install_geyser_and_floodgate", { id }),
  pickBedrockAddonFiles: () =>
    invoke<string[]>("pick_bedrock_addon_files"),
  listBedrockAddons: (id: string) =>
    invoke<BedrockAddonEntry[]>("list_bedrock_addons", { id }),
  installBedrockAddons: (id: string, filePaths: string[]) =>
    invoke<BedrockAddonEntry[]>("install_bedrock_addons", { id, filePaths }),
  toggleBedrockAddon: (
    id: string,
    packType: string,
    uuid: string,
    enabled: boolean
  ) =>
    invoke<BedrockAddonEntry[]>("toggle_bedrock_addon", {
      id,
      packType,
      uuid,
      enabled,
    }),
  removeBedrockAddon: (id: string, packType: string, uuid: string) =>
    invoke<BedrockAddonEntry[]>("remove_bedrock_addon", {
      id,
      packType,
      uuid,
    }),
  listMods: (id: string) => invoke<ModEntry[]>("list_mods", { id }),
  searchMods: (id: string, query: string) =>
    invoke<ModSearchHit[]>("search_mods", { id, query }),
  installModrinthMod: (id: string, projectId: string) =>
    invoke<ModEntry[]>("install_modrinth_mod", { id, projectId }),
  listModrinthVersions: (id: string, projectId: string) =>
    invoke<ModVersionOption[]>("list_modrinth_versions", { id, projectId }),
  installModrinthModVersion: (
    id: string,
    projectId: string,
    versionId: string
  ) =>
    invoke<ModEntry[]>("install_modrinth_mod_version", {
      id,
      projectId,
      versionId,
    }),
  addLocalMod: (
    id: string,
    filename: string,
    dataBase64: string,
    serverSide: ModSide,
    clientSide: ModSide
  ) =>
    invoke<ModEntry[]>("add_local_mod", {
      id,
      filename,
      dataBase64,
      serverSide,
      clientSide,
    }),
  toggleMod: (id: string, modId: string, enabled: boolean) =>
    invoke<ModEntry[]>("toggle_mod", { id, modId, enabled }),
  updateModSides: (
    id: string,
    modId: string,
    serverSide: ModSide,
    clientSide: ModSide
  ) =>
    invoke<ModEntry[]>("update_mod_sides", {
      id,
      modId,
      serverSide,
      clientSide,
    }),
  removeMod: (id: string, modId: string) =>
    invoke<ModEntry[]>("remove_mod", { id, modId }),
  exportClientModPack: (id: string) =>
    invoke<ClientPackResult>("export_client_mod_pack", { id }),
  copyModsFromInstance: (
    targetId: string,
    sourceId: string,
    modIds: string[]
  ) =>
    invoke<ModEntry[]>("copy_mods_from_instance", {
      targetId,
      sourceId,
      modIds,
    }),

  searchCurseforgeMods: (id: string, query: string) =>
    invoke<ModSearchHit[]>("search_curseforge_mods", { id, query }),
  installCurseforgeMod: (id: string, modId: string) =>
    invoke<ModEntry[]>("install_curseforge_mod", { id, modId }),
  listCurseforgeVersions: (id: string, modId: string) =>
    invoke<ModVersionOption[]>("list_curseforge_versions", { id, modId }),
  installCurseforgeModVersion: (id: string, modId: string, fileId: number) =>
    invoke<ModEntry[]>("install_curseforge_mod_version", {
      id,
      modId,
      fileId,
    }),

  pickModpackFile: () => invoke<string | null>("pick_modpack_file"),
  inspectModpack: (filePath: string) =>
    invoke<ModpackPreview>("inspect_modpack", { filePath }),
  importModpack: (req: ImportModpackRequest) =>
    invoke<ImportModpackResult>("import_modpack", { req }),

  archiveInstance: (id: string) =>
    invoke<ArchivedInstance>("archive_instance", { id }),
  listArchivedInstances: () =>
    invoke<ArchivedInstance[]>("list_archived_instances"),
  restoreArchivedInstance: (id: string) =>
    invoke<InstanceConfig>("restore_archived_instance", { id }),
  deleteArchivedInstance: (id: string) =>
    invoke<void>("delete_archived_instance", { id }),

  testDiscordWebhook: (url: string) =>
    invoke<void>("test_discord_webhook", { url }),

  getPlayitStatus: () => invoke<PlayitStatus>("get_playit_status"),
  installPlayit: () => invoke<void>("install_playit"),
  startPlayit: () => invoke<PlayitStatus>("start_playit"),
  stopPlayit: () => invoke<PlayitStatus>("stop_playit"),

  getLibraryOverview: () => invoke<LibraryOverview>("get_library_overview"),
  addLocalModToLibrary: (
    filename: string,
    dataBase64: string,
    serverSide: ModSide,
    clientSide: ModSide,
    mcVersion: string | null,
    serverType: ServerType | null
  ) =>
    invoke<LibraryModItem[]>("add_local_mod_to_library", {
      filename,
      dataBase64,
      serverSide,
      clientSide,
      mcVersion,
      serverType,
    }),
  deleteLibraryMod: (modId: string) =>
    invoke<LibraryModItem[]>("delete_library_mod", { modId }),
  applyLibraryModsToInstance: (id: string, modIds: string[]) =>
    invoke<ModEntry[]>("apply_library_mods_to_instance", { id, modIds }),
  deleteLibraryServerItem: (kind: string, key: string) =>
    invoke<LibraryOverview>("delete_library_server_item", { kind, key }),
  saveTemplatesFromInstance: (
    id: string,
    saveOps: boolean,
    saveWhitelist: boolean
  ) =>
    invoke<string[]>("save_templates_from_instance", {
      id,
      saveOps,
      saveWhitelist,
    }),
  applyTemplatesToInstance: (
    id: string,
    applyOps: boolean,
    applyWhitelist: boolean
  ) =>
    invoke<string[]>("apply_templates_to_instance", {
      id,
      applyOps,
      applyWhitelist,
    }),
  deleteLibraryTemplate: (kind: string) =>
    invoke<LibraryTemplatesInfo>("delete_library_template", { kind }),

  openInstanceFolder: (id: string) =>
    invoke<void>("open_instance_folder", { id }),
  confirmAppExit: (stopFirst: boolean, force = false) =>
    invoke<void>("confirm_app_exit", { stopFirst, force }),
};

export function onSetupProgress(
  handler: (payload: SetupProgressEvent) => void
): Promise<UnlistenFn> {
  return listen<SetupProgressEvent>("setup-progress", (e) =>
    handler(e.payload)
  );
}

export function onServerLog(
  handler: (payload: ServerLogEvent) => void
): Promise<UnlistenFn> {
  return listen<ServerLogEvent>("server-log", (e) => handler(e.payload));
}

export function onServerStats(
  handler: (payload: RuntimeStats) => void
): Promise<UnlistenFn> {
  return listen<RuntimeStats>("server-stats", (e) => handler(e.payload));
}

export function onServerCrash(
  handler: (payload: CrashReportSummary) => void
): Promise<UnlistenFn> {
  return listen<CrashReportSummary>("server-crash", (e) => handler(e.payload));
}

export function onAppCloseRequested(handler: () => void): Promise<UnlistenFn> {
  return listen("app-close-requested", () => handler());
}

export function onPlayitStatus(
  handler: (payload: PlayitStatus) => void
): Promise<UnlistenFn> {
  return listen<PlayitStatus>("playit-status", (e) => handler(e.payload));
}
