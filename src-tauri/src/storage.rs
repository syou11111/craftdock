use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use sysinfo::System;
use uuid::Uuid;
use walkdir::WalkDir;

use crate::models::{
    AppConfig, CloneInstanceRequest, CopyServerDataRequest, InstanceConfig, ServerProperties,
    SystemMemoryInfo,
};

pub const INSTANCE_CONFIG_FILE: &str = "craftdock.instance.json";
pub const SERVER_PROPERTIES_FILE: &str = "server.properties";
pub const EULA_FILE: &str = "eula.txt";
pub const SERVER_JAR_FILE: &str = "server.jar";

pub fn base_dir() -> PathBuf {
    let local = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    local.join("CraftDock")
}

pub fn instances_dir() -> PathBuf {
    base_dir().join("instances")
}

pub fn instance_dir(id: &str) -> PathBuf {
    instances_dir().join(id)
}

pub fn runtimes_dir() -> PathBuf {
    base_dir().join("runtimes")
}

pub fn java_runtime_dir(major: u8) -> PathBuf {
    runtimes_dir().join(format!("java-{}", major))
}

pub fn backups_dir() -> PathBuf {
    base_dir().join("backups")
}

pub fn instance_backups_dir(id: &str) -> PathBuf {
    backups_dir().join(id)
}

pub fn archives_dir() -> PathBuf {
    base_dir().join("archives")
}

pub fn exports_dir() -> PathBuf {
    base_dir().join("exports")
}

pub fn library_dir() -> PathBuf {
    base_dir().join("library")
}

pub fn library_mods_dir() -> PathBuf {
    library_dir().join("mods")
}

pub fn library_servers_dir() -> PathBuf {
    library_dir().join("servers")
}

pub fn library_loaders_dir() -> PathBuf {
    library_dir().join("loaders")
}

pub fn library_templates_dir() -> PathBuf {
    library_dir().join("templates")
}

pub fn playit_dir() -> PathBuf {
    base_dir().join("tools").join("playit")
}

pub fn server_cache_dir() -> PathBuf {
    library_servers_dir()
}

pub fn loader_cache_dir() -> PathBuf {
    library_loaders_dir()
}

pub fn mod_cache_dir() -> PathBuf {
    library_mods_dir()
}

pub fn config_path() -> PathBuf {
    base_dir().join("config.json")
}

pub fn load_app_config() -> AppConfig {
    let path = config_path();
    if !path.is_file() {
        return AppConfig::default();
    }
    fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_app_config(cfg: &AppConfig) -> Result<()> {
    ensure_base_dirs()?;
    let normalized = AppConfig {
        curseforge_api_key: cfg
            .curseforge_api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        default_discord_webhook_url: cfg
            .default_discord_webhook_url
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        playit_public_address: cfg
            .playit_public_address
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    };
    let json = serde_json::to_string_pretty(&normalized)?;
    fs::write(config_path(), json).context("config.json の保存に失敗しました")?;
    Ok(())
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    if !src.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(dst)?;
    for entry in WalkDir::new(src).into_iter().flatten() {
        let path = entry.path();
        if path == src {
            continue;
        }
        if path.file_name().and_then(|n| n.to_str()) == Some("session.lock") {
            continue;
        }
        let Ok(rel) = path.strip_prefix(src) else {
            continue;
        };
        let target = dst.join(rel);
        if path.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(path, &target)?;
        }
    }
    Ok(())
}

pub fn copy_server_data(req: &CopyServerDataRequest) -> Result<Vec<String>> {
    validate_instance_id(&req.target_id)?;
    validate_instance_id(&req.source_id)?;
    if req.target_id == req.source_id {
        return Err(anyhow!("同じサーバーからは引き継ぎできません"));
    }
    let src_dir = instance_dir(&req.source_id);
    let dst_dir = instance_dir(&req.target_id);
    copy_server_data_in_dirs(&src_dir, &dst_dir, req)
}

pub fn copy_server_data_in_dirs(
    src_dir: &Path,
    dst_dir: &Path,
    req: &CopyServerDataRequest,
) -> Result<Vec<String>> {
    if !src_dir.is_dir() {
        return Err(anyhow!("コピー元のサーバーフォルダが見つかりません"));
    }
    fs::create_dir_all(dst_dir)?;
    let mut copied = Vec::new();

    if req.copy_ops {
        let src = src_dir.join("ops.json");
        if src.is_file() {
            fs::copy(&src, dst_dir.join("ops.json"))?;
            copied.push("ops.json".to_string());
        }
    }
    if req.copy_whitelist {
        let src = src_dir.join("whitelist.json");
        if src.is_file() {
            fs::copy(&src, dst_dir.join("whitelist.json"))?;
            copied.push("whitelist.json".to_string());
        }
    }
    if req.copy_mod_configs {
        let src = src_dir.join("config");
        if src.is_dir() {
            copy_dir_recursive(&src, &dst_dir.join("config"))?;
            copied.push("config/".to_string());
        }
    }

    if copied.is_empty() {
        return Err(anyhow!("コピー対象のファイルが見つかりませんでした"));
    }
    Ok(copied)
}

pub fn ensure_base_dirs() -> Result<()> {
    fs::create_dir_all(instances_dir()).context("instances ディレクトリの作成に失敗しました")?;
    fs::create_dir_all(runtimes_dir()).context("runtimes ディレクトリの作成に失敗しました")?;
    fs::create_dir_all(backups_dir()).context("backups ディレクトリの作成に失敗しました")?;
    fs::create_dir_all(archives_dir()).context("archives ディレクトリの作成に失敗しました")?;
    fs::create_dir_all(exports_dir()).context("exports ディレクトリの作成に失敗しました")?;
    fs::create_dir_all(library_mods_dir()).context("library/mods ディレクトリの作成に失敗しました")?;
    fs::create_dir_all(library_servers_dir()).context("library/servers ディレクトリの作成に失敗しました")?;
    fs::create_dir_all(library_loaders_dir()).context("library/loaders ディレクトリの作成に失敗しました")?;
    fs::create_dir_all(library_templates_dir()).context("library/templates ディレクトリの作成に失敗しました")?;
    Ok(())
}

pub fn validate_instance_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains("..")
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(anyhow!("不正なインスタンス ID です: {}", id));
    }
    Ok(())
}

pub fn get_system_memory() -> SystemMemoryInfo {
    let mut sys = System::new();
    sys.refresh_memory();
    let total_mb = sys.total_memory() / (1024 * 1024);
    let recommended_mb = if total_mb >= 15000 {
        4096
    } else if total_mb >= 11000 {
        3072
    } else if total_mb >= 7000 {
        2048
    } else {
        1024
    };
    SystemMemoryInfo {
        total_mb,
        recommended_mb,
    }
}

pub fn save_instance_config(config: &InstanceConfig) -> Result<()> {
    validate_instance_id(&config.id)?;
    let dir = instance_dir(&config.id);
    fs::create_dir_all(&dir).context("インスタンスディレクトリの作成に失敗しました")?;
    let json = serde_json::to_string_pretty(config)?;
    fs::write(dir.join(INSTANCE_CONFIG_FILE), json)
        .context("インスタンス設定の保存に失敗しました")?;
    Ok(())
}

pub fn load_instance_config(id: &str) -> Result<InstanceConfig> {
    validate_instance_id(id)?;
    let path = instance_dir(id).join(INSTANCE_CONFIG_FILE);
    let text = fs::read_to_string(&path)
        .with_context(|| format!("インスタンス設定が見つかりません: {}", path.display()))?;
    let config: InstanceConfig = serde_json::from_str(&text)
        .with_context(|| format!("インスタンス設定の読み込みに失敗しました: {}", path.display()))?;
    Ok(config)
}

pub fn list_instances() -> Result<Vec<InstanceConfig>> {
    ensure_base_dirs()?;
    let mut items = Vec::new();
    let entries = fs::read_dir(instances_dir())?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let cfg_path = path.join(INSTANCE_CONFIG_FILE);
        if cfg_path.exists() {
            if let Ok(text) = fs::read_to_string(&cfg_path) {
                if let Ok(cfg) = serde_json::from_str::<InstanceConfig>(&text) {
                    items.push(cfg);
                }
            }
        }
    }
    items.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    Ok(items)
}

pub fn delete_instance_files(id: &str) -> Result<()> {
    validate_instance_id(id)?;
    let dir = instance_dir(id);
    if dir.exists() {
        fs::remove_dir_all(&dir).context("インスタンスフォルダの削除に失敗しました")?;
    }
    let backup_dir = instance_backups_dir(id);
    if backup_dir.exists() {
        let _ = fs::remove_dir_all(&backup_dir);
    }
    Ok(())
}

pub fn clone_instance(req: &CloneInstanceRequest) -> Result<InstanceConfig> {
    validate_instance_id(&req.source_id)?;
    if req.new_name.trim().is_empty() {
        return Err(anyhow!("新しいサーバー名を入力してください"));
    }
    let src_cfg = load_instance_config(&req.source_id)?;
    let src_dir = instance_dir(&req.source_id);
    let new_id = Uuid::new_v4().to_string();
    let dst_dir = instance_dir(&new_id);

    let new_cfg = clone_instance_in_dirs(&src_cfg, &src_dir, &new_id, &dst_dir, req)?;
    Ok(new_cfg)
}

pub fn clone_instance_in_dirs(
    src_cfg: &InstanceConfig,
    src_dir: &Path,
    new_id: &str,
    dst_dir: &Path,
    req: &CloneInstanceRequest,
) -> Result<InstanceConfig> {
    if !src_dir.exists() {
        return Err(anyhow!("複製元のフォルダが見つかりません"));
    }
    fs::create_dir_all(dst_dir).context("複製先フォルダの作成に失敗しました")?;

    let copy_res: Result<()> = (|| {
        for entry in WalkDir::new(src_dir).into_iter().flatten() {
            let path = entry.path();
            if path == src_dir {
                continue;
            }
            let Ok(rel) = path.strip_prefix(src_dir) else {
                continue;
            };
            let Some(first_comp) = rel.components().next() else {
                continue;
            };
            let top = first_comp.as_os_str().to_string_lossy();

            if top == INSTANCE_CONFIG_FILE || top == "logs" || top == "crash-reports" {
                continue;
            }
            if path.file_name().and_then(|n| n.to_str()) == Some("session.lock") {
                continue;
            }
            if !req.include_world && (top == "world" || top.starts_with("world_")) {
                continue;
            }
            if !req.include_mods
                && (top == "mod_store"
                    || top == "mods"
                    || top == "plugins"
                    || top == "craftdock.mods.json")
            {
                continue;
            }

            let target = dst_dir.join(rel);
            if path.is_dir() {
                fs::create_dir_all(&target)?;
            } else {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(path, &target)?;
            }
        }
        Ok(())
    })();

    if let Err(e) = copy_res {
        let _ = fs::remove_dir_all(dst_dir);
        return Err(e);
    }

    let port = req.port.unwrap_or(src_cfg.port).max(1024);
        let new_cfg = InstanceConfig {
        id: new_id.to_string(),
        name: req.new_name.trim().to_string(),
        server_type: src_cfg.server_type,
        mc_version: src_cfg.mc_version.clone(),
        port,
        memory_mb: src_cfg.memory_mb,
        eula_accepted: src_cfg.eula_accepted,
        auto_backup: src_cfg.auto_backup,
        java_major: src_cfg.java_major,
        created_at: chrono::Utc::now().to_rfc3339(),
        last_started_at: None,
        loader_version: src_cfg.loader_version.clone(),
        discord_webhook_url: src_cfg.discord_webhook_url.clone(),
        geyser_enabled: src_cfg.geyser_enabled,
    };

    let json = serde_json::to_string_pretty(&new_cfg)?;
    fs::write(dst_dir.join(INSTANCE_CONFIG_FILE), json)
        .context("複製先インスタンス設定の保存に失敗しました")?;

    let _ = update_single_property(
        dst_dir,
        "motd",
        &format!("{} - CraftDock", new_cfg.name),
    );
    let _ = update_single_property(dst_dir, "server-port", &port.to_string());

    Ok(new_cfg)
}

pub fn write_eula(dir: &Path, accepted: bool) -> Result<()> {
    if !accepted {
        return Err(anyhow!("Minecraft EULA への同意が必要です"));
    }
    fs::create_dir_all(dir)?;
    let content = format!(
        "# Accepted by user via CraftDock on {}\neula=true\n",
        chrono::Utc::now().to_rfc3339()
    );
    fs::write(dir.join(EULA_FILE), content).context("eula.txt の書き込みに失敗しました")?;
    Ok(())
}

pub fn is_eula_accepted(dir: &Path) -> bool {
    let path = dir.join(EULA_FILE);
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    text.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.starts_with('#') && trimmed.eq_ignore_ascii_case("eula=true")
    })
}

pub fn parse_properties_map(content: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, val)) = line.split_once('=') {
            map.insert(key.trim().to_string(), val.to_string());
        }
    }
    map
}

pub fn update_properties_text(existing: &str, updates: &BTreeMap<String, String>) -> String {
    let mut remaining = updates.clone();
    let mut out_lines: Vec<String> = Vec::new();

    for line in existing.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some((key, _)) = line.split_once('=') {
                let k = key.trim();
                if let Some(new_val) = remaining.remove(k) {
                    out_lines.push(format!("{}={}", k, new_val));
                    continue;
                }
            }
        }
        out_lines.push(line.to_string());
    }

    for (k, v) in remaining {
        out_lines.push(format!("{}={}", k, v));
    }

    let mut result = out_lines.join("\n");
    if !result.is_empty() {
        result.push('\n');
    }
    result
}

pub fn properties_to_map(props: &ServerProperties) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    map.insert("motd".to_string(), props.motd.clone());
    map.insert("difficulty".to_string(), props.difficulty.clone());
    map.insert("gamemode".to_string(), props.gamemode.clone());
    map.insert("max-players".to_string(), props.max_players.to_string());
    map.insert("pvp".to_string(), props.pvp.to_string());
    map.insert("white-list".to_string(), props.white_list.to_string());
    map.insert("online-mode".to_string(), props.online_mode.to_string());
    map.insert("view-distance".to_string(), props.view_distance.to_string());
    map.insert("server-port".to_string(), props.server_port.to_string());
    map.insert("level-seed".to_string(), props.level_seed.clone());
    map
}

pub fn read_server_properties(dir: &Path, default_port: u16) -> Result<ServerProperties> {
    let path = dir.join(SERVER_PROPERTIES_FILE);
    let mut props = ServerProperties {
        server_port: default_port,
        ..ServerProperties::default()
    };

    if !path.exists() {
        return Ok(props);
    }

    let content =
        fs::read_to_string(&path).context("server.properties の読み込みに失敗しました")?;
    let map = parse_properties_map(&content);

    if let Some(v) = map.get("motd") {
        props.motd = v.clone();
    }
    if let Some(v) = map.get("difficulty") {
        props.difficulty = v.clone();
    }
    if let Some(v) = map.get("gamemode") {
        props.gamemode = v.clone();
    }
    if let Some(v) = map.get("max-players").and_then(|s| s.trim().parse().ok()) {
        props.max_players = v;
    }
    if let Some(v) = map.get("pvp").and_then(|s| s.trim().parse().ok()) {
        props.pvp = v;
    }
    if let Some(v) = map.get("white-list").and_then(|s| s.trim().parse().ok()) {
        props.white_list = v;
    }
    if let Some(v) = map.get("online-mode").and_then(|s| s.trim().parse().ok()) {
        props.online_mode = v;
    }
    if let Some(v) = map.get("view-distance").and_then(|s| s.trim().parse().ok()) {
        props.view_distance = v;
    }
    if let Some(v) = map.get("server-port").and_then(|s| s.trim().parse().ok()) {
        props.server_port = v;
    }
    if let Some(v) = map.get("level-seed") {
        props.level_seed = v.clone();
    }

    Ok(props)
}

pub fn write_server_properties(dir: &Path, props: &ServerProperties) -> Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(SERVER_PROPERTIES_FILE);
    let existing = if path.exists() {
        fs::read_to_string(&path).unwrap_or_default()
    } else {
        "# Minecraft server properties (managed by CraftDock)\n".to_string()
    };
    let updates = properties_to_map(props);
    let updated = update_properties_text(&existing, &updates);
    fs::write(&path, updated).context("server.properties の保存に失敗しました")?;
    Ok(())
}

pub fn update_single_property(dir: &Path, key: &str, value: &str) -> Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(SERVER_PROPERTIES_FILE);
    let existing = if path.exists() {
        fs::read_to_string(&path).unwrap_or_default()
    } else {
        "# Minecraft server properties (managed by CraftDock)\n".to_string()
    };
    let mut updates = BTreeMap::new();
    updates.insert(key.to_string(), value.to_string());
    let updated = update_properties_text(&existing, &updates);
    fs::write(&path, updated).context("server.properties の更新に失敗しました")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_update_preserves_comments_and_unknown_keys() {
        let input = "\
#Minecraft server properties
#Thu Dec 24 00:00:00 JST 2026
difficulty=easy
spawn-protection=16
motd=Old Message
custom-flag=keep-me
";
        let mut updates = BTreeMap::new();
        updates.insert("difficulty".to_string(), "hard".to_string());
        updates.insert("motd".to_string(), "New Message".to_string());
        updates.insert("server-port".to_string(), "25565".to_string());

        let result = update_properties_text(input, &updates);
        assert!(result.contains("#Minecraft server properties"));
        assert!(result.contains("#Thu Dec 24 00:00:00 JST 2026"));
        assert!(result.contains("difficulty=hard"));
        assert!(result.contains("spawn-protection=16"));
        assert!(result.contains("motd=New Message"));
        assert!(result.contains("custom-flag=keep-me"));
        assert!(result.contains("server-port=25565"));
        assert!(!result.contains("difficulty=easy"));
        assert!(!result.contains("motd=Old Message"));
    }

    #[test]
    fn validate_instance_id_rejects_traversal() {
        assert!(validate_instance_id("abc-123_XYZ").is_ok());
        assert!(validate_instance_id("").is_err());
        assert!(validate_instance_id("../evil").is_err());
        assert!(validate_instance_id("a/b").is_err());
        assert!(validate_instance_id("a\\b").is_err());
    }

    #[test]
    fn clone_instance_without_world_keeps_mods_and_config() {
        let root = std::env::temp_dir().join(format!("craftdock-clone-test-{}", Uuid::new_v4()));
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(src_dir.join("world")).unwrap();
        fs::create_dir_all(src_dir.join("mod_store")).unwrap();
        fs::create_dir_all(src_dir.join("mods")).unwrap();
        fs::create_dir_all(src_dir.join("logs")).unwrap();
        fs::write(src_dir.join("world/level.dat"), b"world").unwrap();
        fs::write(src_dir.join("mod_store/test.jar"), b"jar").unwrap();
        fs::write(src_dir.join("mods/test.jar"), b"jar").unwrap();
        fs::write(src_dir.join("craftdock.mods.json"), b"[]").unwrap();
        fs::write(src_dir.join("logs/latest.log"), b"log").unwrap();
        fs::write(src_dir.join("server.jar"), b"server").unwrap();
        fs::write(src_dir.join("server.properties"), b"difficulty=hard\nmotd=Old\n").unwrap();

        let src_cfg = InstanceConfig {
            id: "src-id".to_string(),
            name: "元サーバー".to_string(),
            server_type: crate::models::ServerType::Fabric,
            mc_version: "1.21.1".to_string(),
            port: 25565,
            memory_mb: 4096,
            eula_accepted: true,
            auto_backup: true,
            java_major: 21,
            created_at: "2026-01-01T00:00:00Z".to_string(),
            last_started_at: Some("2026-01-02T00:00:00Z".to_string()),
            loader_version: Some("0.16.9".to_string()),
            discord_webhook_url: None,
            geyser_enabled: false,
        };
        let req = CloneInstanceRequest {
            source_id: "src-id".to_string(),
            new_name: "新サーバー".to_string(),
            port: None,
            include_world: false,
            include_mods: true,
        };

        let cloned = clone_instance_in_dirs(&src_cfg, &src_dir, "dst-id", &dst_dir, &req).unwrap();
        assert_eq!(cloned.id, "dst-id");
        assert_eq!(cloned.name, "新サーバー");
        assert!(cloned.last_started_at.is_none());
        assert!(dst_dir.join("server.jar").is_file());
        assert!(dst_dir.join("mod_store/test.jar").is_file());
        assert!(dst_dir.join("mods/test.jar").is_file());
        assert!(dst_dir.join("craftdock.mods.json").is_file());
        assert!(!dst_dir.join("world").exists());
        assert!(!dst_dir.join("logs").exists());
        let props = fs::read_to_string(dst_dir.join("server.properties")).unwrap();
        assert!(props.contains("difficulty=hard"));
        assert!(props.contains("motd=新サーバー - CraftDock"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_server_data_copies_ops_whitelist_and_config() {
        let root = std::env::temp_dir().join(format!("craftdock-copydata-test-{}", Uuid::new_v4()));
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(src_dir.join("config/sub")).unwrap();
        fs::write(src_dir.join("ops.json"), b"[{\"name\":\"Alice\"}]").unwrap();
        fs::write(src_dir.join("whitelist.json"), b"[{\"name\":\"Bob\"}]").unwrap();
        fs::write(src_dir.join("config/sub/mod.toml"), b"enabled = true\n").unwrap();

        let req = CopyServerDataRequest {
            target_id: "dst".to_string(),
            source_id: "src".to_string(),
            copy_ops: true,
            copy_whitelist: true,
            copy_mod_configs: true,
        };
        let copied = copy_server_data_in_dirs(&src_dir, &dst_dir, &req).unwrap();
        assert_eq!(copied, vec!["ops.json", "whitelist.json", "config/"]);
        assert_eq!(
            fs::read_to_string(dst_dir.join("ops.json")).unwrap(),
            "[{\"name\":\"Alice\"}]"
        );
        assert_eq!(
            fs::read_to_string(dst_dir.join("whitelist.json")).unwrap(),
            "[{\"name\":\"Bob\"}]"
        );
        assert_eq!(
            fs::read_to_string(dst_dir.join("config/sub/mod.toml")).unwrap(),
            "enabled = true\n"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
