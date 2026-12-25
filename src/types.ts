export type ServerType =
  | "vanilla"
  | "paper"
  | "fabric"
  | "forge"
  | "neoforge"
  | "bedrock";

export type ServerStatus = "stopped" | "starting" | "running" | "stopping";

export type ModSide = "required" | "optional" | "unsupported" | "unknown";

export const SERVER_TYPE_LABEL: Record<ServerType, string> = {
  vanilla: "Vanilla",
  paper: "Paper",
  fabric: "Fabric",
  forge: "Forge",
  neoforge: "NeoForge",
  bedrock: "Bedrock",
};

export interface InstanceConfig {
  id: string;
  name: string;
  serverType: ServerType;
  mcVersion: string;
  port: number;
  memoryMb: number;
  eulaAccepted: boolean;
  autoBackup: boolean;
  javaMajor: number;
  createdAt: string;
  lastStartedAt: string | null;
  loaderVersion: string | null;
  discordWebhookUrl: string | null;
  geyserEnabled: boolean;
}

export interface CreateInstanceRequest {
  name: string;
  serverType: ServerType;
  mcVersion: string;
  port?: number;
  memoryMb: number;
  autoBackup: boolean;
  eulaAccepted: boolean;
  difficulty: string;
  gamemode: string;
  maxPlayers: number;
  motd?: string;
  loaderVersion?: string | null;
}

export interface UpdateInstanceConfigRequest {
  id: string;
  name: string;
  port: number;
  memoryMb: number;
  autoBackup: boolean;
  discordWebhookUrl?: string | null;
}

export interface RuntimeStats {
  runningInstanceId: string | null;
  status: ServerStatus;
  uptimeSecs: number;
  cpuPercent: number;
  memoryMb: number;
  players: string[];
}

export interface ServerProperties {
  motd: string;
  difficulty: string;
  gamemode: string;
  maxPlayers: number;
  pvp: boolean;
  whiteList: boolean;
  onlineMode: boolean;
  viewDistance: number;
  serverPort: number;
  levelSeed: string;
}

export interface VersionItem {
  id: string;
  releaseType: string;
  requiredJava: number;
}

export interface BackupItem {
  filename: string;
  createdAt: string;
  sizeBytes: number;
}

export interface SystemMemoryInfo {
  totalMb: number;
  recommendedMb: number;
}

export interface SetupProgressEvent {
  stage: string;
  message: string;
  percent: number;
}

export interface ServerLogEvent {
  instanceId: string;
  line: string;
  level: string;
  timestamp: string;
}

export interface CrashReportSummary {
  instanceId: string;
  title: string;
  detail: string;
  offendingModFile: string | null;
  isClientOnlyError: boolean;
  crashFile: string | null;
}

export interface ModEntry {
  id: string;
  filename: string;
  title: string;
  versionNumber: string | null;
  projectId: string | null;
  serverSide: ModSide;
  clientSide: ModSide;
  enabled: boolean;
  source: string;
}

export interface AppConfig {
  curseforgeApiKey: string | null;
  defaultDiscordWebhookUrl: string | null;
  playitPublicAddress: string | null;
}

export interface ModSearchHit {
  projectId: string;
  title: string;
  description: string;
  downloads: number;
  iconUrl: string | null;
  serverSide: ModSide;
  clientSide: ModSide;
  websiteUrl?: string | null;
}

export interface ModVersionOption {
  versionId: string;
  versionNumber: string;
  filename: string;
  releaseType: string;
  datePublished: string | null;
}

export type ModpackFormat = "modrinth" | "curseforge";

export interface ModpackPreview {
  format: ModpackFormat;
  name: string;
  mcVersion: string;
  serverType: ServerType;
  loaderVersion: string | null;
  fileCount: number;
  requiresCurseforgeKey: boolean;
}

export interface ImportModpackRequest {
  filePath: string;
  name: string;
  port?: number;
  memoryMb: number;
  autoBackup: boolean;
  eulaAccepted: boolean;
}

export interface ManualDownloadMod {
  filename: string;
  modId: number | null;
  fileId: number | null;
  url: string | null;
}

export interface ImportModpackResult {
  instance: InstanceConfig;
  installedMods: number;
  modrinthFallbackMods: number;
  manualMods: ManualDownloadMod[];
  skippedAssets: string[];
}

export interface CloneInstanceRequest {
  sourceId: string;
  newName: string;
  port?: number;
  includeWorld: boolean;
  includeMods: boolean;
}

export interface CopyServerDataRequest {
  targetId: string;
  sourceId: string;
  copyOps: boolean;
  copyWhitelist: boolean;
  copyModConfigs: boolean;
}

export interface LibraryModItem {
  id: string;
  filename: string;
  title: string;
  versionNumber: string | null;
  projectId: string | null;
  serverSide: ModSide;
  clientSide: ModSide;
  source: string;
  mcVersion: string | null;
  serverType: ServerType | null;
  sizeBytes: number;
  storageName: string | null;
}

export interface LibraryServerItem {
  key: string;
  kind: string;
  label: string;
  sizeBytes: number;
}

export interface LibraryTemplatesInfo {
  hasOps: boolean;
  opsCount: number;
  hasWhitelist: boolean;
  whitelistCount: number;
}

export interface LibraryOverview {
  mods: LibraryModItem[];
  servers: LibraryServerItem[];
  templates: LibraryTemplatesInfo;
  totalSizeBytes: number;
}

export interface PlayitStatus {
  installed: boolean;
  running: boolean;
  claimUrl: string | null;
  tunnels: string[];
  logs: string[];
}

export interface BedrockAddonEntry {
  uuid: string;
  name: string;
  packType: "behavior" | "resource" | string;
  folderName: string;
  version: number[];
  enabled: boolean;
}

export interface ClientPackResult {
  zipPath: string;
  modCount: number;
}

export interface ArchivedInstance {
  id: string;
  name: string;
  serverType: ServerType;
  mcVersion: string;
  archivedAt: string;
  sizeBytes: number;
}
