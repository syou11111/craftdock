use std::fs::{self, File};
use std::io;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use chrono::Local;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::models::BackupItem;
use crate::storage::{instance_backups_dir, instance_dir, validate_instance_id};

const MAX_BACKUPS: usize = 10;
const CONFIG_FILES: &[&str] = &[
    "server.properties",
    "whitelist.json",
    "ops.json",
    "banned-players.json",
    "banned-ips.json",
    "allowlist.json",
    "permissions.json",
];

fn validate_backup_filename(filename: &str) -> Result<()> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || !filename.ends_with(".zip")
    {
        return Err(anyhow!("不正なバックアップファイル名です: {}", filename));
    }
    Ok(())
}

fn is_world_dir_name(name: &str) -> bool {
    name == "world" || name == "worlds" || name.starts_with("world_")
}

pub fn create_backup(instance_id: &str) -> Result<BackupItem> {
    validate_instance_id(instance_id)?;
    create_backup_in_dirs(&instance_dir(instance_id), &instance_backups_dir(instance_id))
}

pub fn create_backup_in_dirs(inst_dir: &Path, backup_dir: &Path) -> Result<BackupItem> {
    if !inst_dir.exists() {
        return Err(anyhow!("インスタンスフォルダが存在しません"));
    }
    fs::create_dir_all(backup_dir).context("バックアップフォルダの作成に失敗しました")?;

    let now = Local::now();
    let filename = format!("{}.zip", now.format("%Y%m%d-%H%M%S-%3f"));
    let zip_path = backup_dir.join(&filename);
    let file = File::create(&zip_path).context("バックアップ ZIP の作成に失敗しました")?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // ワールドディレクトリ (world, world_nether, world_the_end など)
    for entry in fs::read_dir(inst_dir)? {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_world_dir_name(name) {
            continue;
        }

        for item in WalkDir::new(&path).into_iter().flatten() {
            let item_path = item.path();
            if item_path.is_dir() {
                continue;
            }
            if item_path.file_name().and_then(|n| n.to_str()) == Some("session.lock") {
                continue;
            }
            let Ok(rel) = item_path.strip_prefix(inst_dir) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            zip.start_file(rel_str, options)?;
            let mut src = File::open(item_path)?;
            io::copy(&mut src, &mut zip)?;
        }
    }

    // 主要設定ファイル
    for name in CONFIG_FILES {
        let file_path = inst_dir.join(name);
        if file_path.is_file() {
            zip.start_file(*name, options)?;
            let mut src = File::open(&file_path)?;
            io::copy(&mut src, &mut zip)?;
        }
    }

    zip.finish().context("バックアップ ZIP の確定に失敗しました")?;
    let size_bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);

    prune_old_backups(backup_dir, MAX_BACKUPS)?;

    Ok(BackupItem {
        filename,
        created_at: now.to_rfc3339(),
        size_bytes,
    })
}

fn prune_old_backups(backup_dir: &Path, keep: usize) -> Result<()> {
    let mut files: Vec<_> = fs::read_dir(backup_dir)?
        .flatten()
        .filter(|e| {
            let p = e.path();
            p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("zip")
        })
        .collect();

    if files.len() <= keep {
        return Ok(());
    }

    // ファイル名 (YYYYMMDD-HHMMSS-mmm.zip) 降順
    files.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    for old in files.into_iter().skip(keep) {
        let _ = fs::remove_file(old.path());
    }
    Ok(())
}

pub fn list_backups(instance_id: &str) -> Result<Vec<BackupItem>> {
    validate_instance_id(instance_id)?;
    list_backups_in_dir(&instance_backups_dir(instance_id))
}

pub fn list_backups_in_dir(backup_dir: &Path) -> Result<Vec<BackupItem>> {
    if !backup_dir.exists() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(backup_dir)?.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("zip") {
            continue;
        }
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let meta = fs::metadata(&path)?;
        let created_at = meta
            .modified()
            .ok()
            .map(|t| chrono::DateTime::<chrono::Local>::from(t).to_rfc3339())
            .unwrap_or_default();
        items.push(BackupItem {
            filename,
            created_at,
            size_bytes: meta.len(),
        });
    }
    items.sort_by(|a, b| b.filename.cmp(&a.filename));
    Ok(items)
}

pub fn restore_backup(instance_id: &str, filename: &str) -> Result<()> {
    validate_instance_id(instance_id)?;
    restore_backup_in_dirs(
        &instance_dir(instance_id),
        &instance_backups_dir(instance_id),
        filename,
    )
}

pub fn restore_backup_in_dirs(inst_dir: &Path, backup_dir: &Path, filename: &str) -> Result<()> {
    validate_backup_filename(filename)?;
    let zip_path = backup_dir.join(filename);
    if !zip_path.is_file() {
        return Err(anyhow!("バックアップファイルが見つかりません: {}", filename));
    }

    // 既存ワールドフォルダを削除してクリーンに復元
    if inst_dir.exists() {
        for entry in fs::read_dir(inst_dir)?.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if is_world_dir_name(name) {
                        fs::remove_dir_all(&p)
                            .with_context(|| format!("既存ワールドの削除に失敗しました: {}", name))?;
                    }
                }
            }
        }
    } else {
        fs::create_dir_all(inst_dir)?;
    }

    let file = File::open(&zip_path)?;
    let mut archive = ZipArchive::new(file).context("バックアップ ZIP を開けませんでした")?;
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

    Ok(())
}

pub fn delete_backup(instance_id: &str, filename: &str) -> Result<()> {
    validate_instance_id(instance_id)?;
    validate_backup_filename(filename)?;
    let zip_path = instance_backups_dir(instance_id).join(filename);
    if zip_path.is_file() {
        fs::remove_file(&zip_path).context("バックアップファイルの削除に失敗しました")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn backup_and_restore_roundtrip() {
        let temp_root = std::env::temp_dir().join(format!("craftdock-test-{}", Uuid::new_v4()));
        let inst_dir = temp_root.join("instance");
        let backup_dir = temp_root.join("backups");

        fs::create_dir_all(inst_dir.join("world/region")).unwrap();
        fs::write(inst_dir.join("world/level.dat"), b"original-world").unwrap();
        fs::write(inst_dir.join("world/session.lock"), b"lock").unwrap();
        fs::write(inst_dir.join("server.properties"), b"motd=Hello\n").unwrap();

        let item = create_backup_in_dirs(&inst_dir, &backup_dir).unwrap();
        assert!(backup_dir.join(&item.filename).is_file());
        assert!(item.size_bytes > 0);

        // ワールドを書き換えて別ファイルも置く
        fs::write(inst_dir.join("world/level.dat"), b"corrupted").unwrap();
        fs::write(inst_dir.join("world/extra.tmp"), b"garbage").unwrap();

        restore_backup_in_dirs(&inst_dir, &backup_dir, &item.filename).unwrap();

        let restored = fs::read(inst_dir.join("world/level.dat")).unwrap();
        assert_eq!(restored, b"original-world");
        assert!(!inst_dir.join("world/extra.tmp").exists());
        assert!(!inst_dir.join("world/session.lock").exists());
        assert_eq!(
            fs::read_to_string(inst_dir.join("server.properties")).unwrap(),
            "motd=Hello\n"
        );

        let _ = fs::remove_dir_all(&temp_root);
    }
}
