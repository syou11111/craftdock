use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerType {
    Vanilla,
    Paper,
    Fabric,
    Forge,
    NeoForge,
    Bedrock,
}

impl ServerType {
    pub fn display_name(&self) -> &'static str {
        match self {
            ServerType::Vanilla => "Vanilla",
            ServerType::Paper => "Paper",
            ServerType::Fabric => "Fabric",
            ServerType::Forge => "Forge",
            ServerType::NeoForge => "NeoForge",
            ServerType::Bedrock => "Bedrock",
        }
    }

    pub fn modrinth_loader(&self) -> Option<&'static str> {
        match self {
            ServerType::Vanilla | ServerType::Bedrock => None,
            ServerType::Paper => Some("paper"),
            ServerType::Fabric => Some("fabric"),
            ServerType::Forge => Some("forge"),
            ServerType::NeoForge => Some("neoforge"),
        }
    }

    pub fn modrinth_project_type(&self) -> Option<&'static str> {
        match self {
            ServerType::Vanilla | ServerType::Bedrock => None,
            ServerType::Paper => Some("plugin"),
            ServerType::Fabric | ServerType::Forge | ServerType::NeoForge => Some("mod"),
        }
    }

    pub fn curseforge_loader_id(&self) -> Option<u32> {
        match self {
            ServerType::Forge => Some(1),
            ServerType::Fabric => Some(4),
            ServerType::NeoForge => Some(6),
            ServerType::Vanilla | ServerType::Paper | ServerType::Bedrock => None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default)]
    pub curseforge_api_key: Option<String>,
    #[serde(default)]
    pub default_discord_webhook_url: Option<String>,
    #[serde(default)]
    pub playit_public_address: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerStatus {
    Stopped,
    Starting,
    Running,
    Stopping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceConfig {
    pub id: String,
    pub name: String,
    pub server_type: ServerType,
    pub mc_version: String,
    pub port: u16,
    pub memory_mb: u64,
    pub eula_accepted: bool,
    pub auto_backup: bool,
    pub java_major: u8,
    pub created_at: String,
    pub last_started_at: Option<String>,
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default)]
    pub discord_webhook_url: Option<String>,
    #[serde(default)]
    pub geyser_enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateInstanceRequest {
    pub name: String,
    pub server_type: ServerType,
    pub mc_version: String,
    pub port: Option<u16>,
    pub memory_mb: u64,
    pub auto_backup: bool,
    pub eula_accepted: bool,
    pub difficulty: String,
    pub gamemode: String,
    pub max_players: u32,
    pub motd: Option<String>,
    #[serde(default)]
    pub loader_version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstanceConfigRequest {
    pub id: String,
    pub name: String,
    pub port: u16,
    pub memory_mb: u64,
    pub auto_backup: bool,
    #[serde(default)]
    pub discord_webhook_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStats {
    pub running_instance_id: Option<String>,
    pub status: ServerStatus,
    pub uptime_secs: u64,
    pub cpu_percent: f32,
    pub memory_mb: u64,
    pub players: Vec<String>,
}

impl Default for RuntimeStats {
    fn default() -> Self {
        Self {
            running_instance_id: None,
            status: ServerStatus::Stopped,
            uptime_secs: 0,
            cpu_percent: 0.0,
            memory_mb: 0,
            players: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerProperties {
    pub motd: String,
    pub difficulty: String,
    pub gamemode: String,
    pub max_players: u32,
    pub pvp: bool,
    pub white_list: bool,
    pub online_mode: bool,
    pub view_distance: u32,
    pub server_port: u16,
    pub level_seed: String,
}

impl Default for ServerProperties {
    fn default() -> Self {
        Self {
            motd: "CraftDock Minecraft Server".to_string(),
            difficulty: "normal".to_string(),
            gamemode: "survival".to_string(),
            max_players: 10,
            pvp: true,
            white_list: false,
            online_mode: true,
            view_distance: 10,
            server_port: 25565,
            level_seed: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionItem {
    pub id: String,
    pub release_type: String,
    pub required_java: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupItem {
    pub filename: String,
    pub created_at: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemMemoryInfo {
    pub total_mb: u64,
    pub recommended_mb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupProgressEvent {
    pub stage: String,
    pub message: String,
    pub percent: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerLogEvent {
    pub instance_id: String,
    pub line: String,
    pub level: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReportSummary {
    pub instance_id: String,
    pub title: String,
    pub detail: String,
    pub offending_mod_file: Option<String>,
    pub is_client_only_error: bool,
    pub crash_file: Option<String>,
}

// --- Mod / プラグイン管理 ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModSide {
    Required,
    Optional,
    Unsupported,
    Unknown,
}

impl ModSide {
    pub fn from_modrinth(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "required" => ModSide::Required,
            "optional" => ModSide::Optional,
            "unsupported" => ModSide::Unsupported,
            _ => ModSide::Unknown,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModEntry {
    pub id: String,
    pub filename: String,
    pub title: String,
    pub version_number: Option<String>,
    pub project_id: Option<String>,
    pub server_side: ModSide,
    pub client_side: ModSide,
    pub enabled: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSearchHit {
    pub project_id: String,
    pub title: String,
    pub description: String,
    pub downloads: u64,
    pub icon_url: Option<String>,
    pub server_side: ModSide,
    pub client_side: ModSide,
    #[serde(default)]
    pub website_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModVersionOption {
    pub version_id: String,
    pub version_number: String,
    pub filename: String,
    pub release_type: String,
    pub date_published: Option<String>,
}

// --- Modパック読み込み ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModpackFormat {
    Modrinth,
    CurseForge,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackPreview {
    pub format: ModpackFormat,
    pub name: String,
    pub mc_version: String,
    pub server_type: ServerType,
    pub loader_version: Option<String>,
    pub file_count: usize,
    pub requires_curseforge_key: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportModpackRequest {
    pub file_path: String,
    pub name: String,
    #[serde(default)]
    pub port: Option<u16>,
    pub memory_mb: u64,
    pub auto_backup: bool,
    pub eula_accepted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualDownloadMod {
    pub filename: String,
    pub mod_id: Option<u64>,
    pub file_id: Option<u64>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportModpackResult {
    pub instance: InstanceConfig,
    pub installed_mods: usize,
    pub modrinth_fallback_mods: usize,
    pub manual_mods: Vec<ManualDownloadMod>,
    pub skipped_assets: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloneInstanceRequest {
    pub source_id: String,
    pub new_name: String,
    #[serde(default)]
    pub port: Option<u16>,
    pub include_world: bool,
    pub include_mods: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyServerDataRequest {
    pub target_id: String,
    pub source_id: String,
    pub copy_ops: bool,
    pub copy_whitelist: bool,
    pub copy_mod_configs: bool,
}

// --- 共有ライブラリ ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryModItem {
    pub id: String,
    pub filename: String,
    pub title: String,
    pub version_number: Option<String>,
    pub project_id: Option<String>,
    pub server_side: ModSide,
    pub client_side: ModSide,
    pub source: String,
    #[serde(default)]
    pub mc_version: Option<String>,
    #[serde(default)]
    pub server_type: Option<ServerType>,
    pub size_bytes: u64,
    #[serde(default)]
    pub storage_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryServerItem {
    pub key: String,
    pub kind: String,
    pub label: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryTemplatesInfo {
    pub has_ops: bool,
    pub ops_count: usize,
    pub has_whitelist: bool,
    pub whitelist_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryOverview {
    pub mods: Vec<LibraryModItem>,
    pub servers: Vec<LibraryServerItem>,
    pub templates: LibraryTemplatesInfo,
    pub total_size_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayitStatus {
    pub installed: bool,
    pub running: bool,
    pub claim_url: Option<String>,
    pub tunnels: Vec<String>,
    pub logs: Vec<String>,
}

// --- 統合版 (Bedrock) アドオン ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedrockAddonEntry {
    pub uuid: String,
    pub name: String,
    pub pack_type: String,
    pub folder_name: String,
    pub version: Vec<u32>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientPackResult {
    pub zip_path: String,
    pub mod_count: usize,
}

// --- インスタンスアーカイブ ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedInstance {
    pub id: String,
    pub name: String,
    pub server_type: ServerType,
    pub mc_version: String,
    pub archived_at: String,
    pub size_bytes: u64,
}
