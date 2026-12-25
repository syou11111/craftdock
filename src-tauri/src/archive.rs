use std::fs::{self, File};
use std::io;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use chrono::Utc;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::models::{ArchivedInstance, InstanceConfig};
use crate::storage::{
    INSTANCE_CONFIG_FILE, archives_dir, instance_dir, load_instance_config, validate_instance_id,
};

pub fn archive_instance(id: &str) -> Result<ArchivedInstance> {
    validate_instance_id(id)?;
    let cfg = load_instance_config(id)?;
    archive_instance_in_dirs(&cfg, &instance_dir(id), &archives_dir())
}

pub fn archive_instance_in_dirs(
    cfg: &InstanceConfig,
    inst_dir: &Path,
    arch_dir: &Path,
) -> Result<ArchivedInstance> {
    if !inst_dir.exists() {
        return Err(anyhow!("インスタンスフォルダが存在しません"));
    }
    fs::create_dir_all(arch_dir).context("archives ディレクトリの作成に失敗しました")?;

    let zip_path = arch_dir.join(format!("{}.zip", cfg.id));
    let meta_path = arch_dir.join(format!("{}.json", cfg.id));

    let file = File::create(&zip_path).context("アーカイブ ZIP の作成に失敗しました")?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for entry in WalkDir::new(inst_dir).into_iter().flatten() {
        let path = entry.path();
        if path.is_dir() {
            continue;
        }
        if path.file_name().and_then(|n| n.to_str()) == Some("session.lock") {
            continue;
        }
        let Ok(rel) = path.strip_prefix(inst_dir) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        zip.start_file(rel_str, options)?;
        let mut src = File::open(path)?;
        io::copy(&mut src, &mut zip)?;
    }

    zip.finish().context("アーカイブ ZIP の確定に失敗しました")?;
    let size_bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);

    let meta = ArchivedInstance {
        id: cfg.id.clone(),
        name: cfg.name.clone(),
        server_type: cfg.server_type,
        mc_version: cfg.mc_version.clone(),
        archived_at: Utc::now().to_rfc3339(),
        size_bytes,
    };
    fs::write(&meta_path, serde_json::to_string_pretty(&meta)?)
        .context("アーカイブメタデータの保存に失敗しました")?;

    fs::remove_dir_all(inst_dir).context("元インスタンスフォルダの削除に失敗しました")?;
    Ok(meta)
}

pub fn list_archived_instances() -> Result<Vec<ArchivedInstance>> {
    list_archived_in_dir(&archives_dir())
}

pub fn list_archived_in_dir(arch_dir: &Path) -> Result<Vec<ArchivedInstance>> {
    if !arch_dir.exists() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(arch_dir)?.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("json") {
            if let Ok(text) = fs::read_to_string(&path) {
                if let Ok(meta) = serde_json::from_str::<ArchivedInstance>(&text) {
                    if arch_dir.join(format!("{}.zip", meta.id)).is_file() {
                        items.push(meta);
                    }
                }
            }
        }
    }
    items.sort_by(|a, b| b.archived_at.cmp(&a.archived_at));
    Ok(items)
}

pub fn restore_archived_instance(id: &str) -> Result<InstanceConfig> {
    validate_instance_id(id)?;
    restore_archived_in_dirs(id, &instance_dir(id), &archives_dir())
}

pub fn restore_archived_in_dirs(
    id: &str,
    inst_dir: &Path,
    arch_dir: &Path,
) -> Result<InstanceConfig> {
    let zip_path = arch_dir.join(format!("{}.zip", id));
    let meta_path = arch_dir.join(format!("{}.json", id));
    if !zip_path.is_file() {
        return Err(anyhow!("アーカイブファイルが見つかりません"));
    }

    fs::create_dir_all(inst_dir)?;
    let file = File::open(&zip_path)?;
    let mut archive = ZipArchive::new(file).context("アーカイブ ZIP を開けませんでした")?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel_path) = entry.enclosed_name() else {
            continue;
        };
        let out_path = inst_dir.join(rel_path);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut outfile = File::create(&out_path)?;
            io::copy(&mut entry, &mut outfile)?;
        }
    }

    let cfg_path = inst_dir.join(INSTANCE_CONFIG_FILE);
    let text = fs::read_to_string(&cfg_path)
        .context("復元後の craftdock.instance.json が見つかりません")?;
    let cfg: InstanceConfig = serde_json::from_str(&text)?;

    let _ = fs::remove_file(&zip_path);
    let _ = fs::remove_file(&meta_path);

    Ok(cfg)
}

pub fn delete_archived_instance(id: &str) -> Result<()> {
    validate_instance_id(id)?;
    let arch_dir = archives_dir();
    let zip_path = arch_dir.join(format!("{}.zip", id));
    let meta_path = arch_dir.join(format!("{}.json", id));
    if zip_path.is_file() {
        fs::remove_file(zip_path)?;
    }
    if meta_path.is_file() {
        fs::remove_file(meta_path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ServerType;
    use uuid::Uuid;

    #[test]
    fn archive_and_restore_roundtrip() {
        let root = std::env::temp_dir().join(format!("craftdock-archive-test-{}", Uuid::new_v4()));
        let inst_dir = root.join("instance");
        let arch_dir = root.join("archives");
        fs::create_dir_all(inst_dir.join("world")).unwrap();

        let cfg = InstanceConfig {
            id: "test-inst-1".to_string(),
            name: "テストサーバー".to_string(),
            server_type: ServerType::Paper,
            mc_version: "1.21.4".to_string(),
            port: 25565,
            memory_mb: 2048,
            eula_accepted: true,
            auto_backup: true,
            java_major: 21,
            created_at: Utc::now().to_rfc3339(),
            last_started_at: None,
            loader_version: None,
            discord_webhook_url: None,
            geyser_enabled: false,
        };
        fs::write(
            inst_dir.join(INSTANCE_CONFIG_FILE),
            serde_json::to_string_pretty(&cfg).unwrap(),
        )
        .unwrap();
        fs::write(inst_dir.join("world/level.dat"), b"world-data").unwrap();

        let meta = archive_instance_in_dirs(&cfg, &inst_dir, &arch_dir).unwrap();
        assert!(!inst_dir.exists());
        assert!(arch_dir.join("test-inst-1.zip").is_file());
        assert_eq!(meta.name, "テストサーバー");

        let list = list_archived_in_dir(&arch_dir).unwrap();
        assert_eq!(list.len(), 1);

        let restored = restore_archived_in_dirs("test-inst-1", &inst_dir, &arch_dir).unwrap();
        assert_eq!(restored.id, "test-inst-1");
        assert_eq!(fs::read(inst_dir.join("world/level.dat")).unwrap(), b"world-data");
        assert!(!arch_dir.join("test-inst-1.zip").exists());
        assert!(!arch_dir.join("test-inst-1.json").exists());

        let _ = fs::remove_dir_all(&root);
    }
}
