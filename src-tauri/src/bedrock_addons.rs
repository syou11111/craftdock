use std::fs::{self, File};
use std::io::{self, Cursor, Read};
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;
use zip::ZipArchive;

use crate::models::{BedrockAddonEntry, ServerType};
use crate::storage::{
    instance_dir, load_instance_config, parse_properties_map, validate_instance_id,
};

const ADDON_MANIFEST_FILE: &str = "craftdock.bedrock_addons.json";

#[derive(Deserialize)]
struct ManifestJson {
    header: ManifestHeader,
    #[serde(default)]
    modules: Vec<ManifestModule>,
}

#[derive(Deserialize)]
struct ManifestHeader {
    #[serde(default)]
    name: String,
    uuid: String,
    version: Vec<u32>,
}

#[derive(Deserialize)]
struct ManifestModule {
    #[serde(rename = "type", default)]
    module_type: String,
}

fn sanitize_folder_name(name: &str, uuid: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        format!("pack_{}", &uuid[..uuid.len().min(8)])
    } else {
        format!("{}_{}", trimmed, &uuid[..uuid.len().min(6)])
    }
}

pub fn parse_bedrock_manifest(text: &str) -> Result<(String, String, Vec<u32>, String)> {
    // BOM やコメント行を軽く許容するため JSONC っぽく先頭 BOM を除く
    let cleaned = text.trim_start_matches('\u{feff}');
    let manifest: ManifestJson =
        serde_json::from_str(cleaned).context("manifest.json の解析に失敗しました")?;
    let pack_type = manifest
        .modules
        .iter()
        .find_map(|m| match m.module_type.to_ascii_lowercase().as_str() {
            "data" | "script" => Some("behavior".to_string()),
            "resources" => Some("resource".to_string()),
            _ => None,
        })
        .ok_or_else(|| anyhow!("manifest.json に behavior / resource モジュールが見つかりません"))?;

    let name = if manifest.header.name.trim().is_empty() || manifest.header.name == "pack.name" {
        manifest.header.uuid.clone()
    } else {
        manifest.header.name.trim().to_string()
    };

    Ok((name, manifest.header.uuid, manifest.header.version, pack_type))
}

fn addons_manifest_path(inst_dir: &Path) -> std::path::PathBuf {
    inst_dir.join(ADDON_MANIFEST_FILE)
}

pub fn load_bedrock_addons(inst_dir: &Path) -> Vec<BedrockAddonEntry> {
    let path = addons_manifest_path(inst_dir);
    if !path.is_file() {
        return Vec::new();
    }
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_bedrock_addons(inst_dir: &Path, entries: &[BedrockAddonEntry]) -> Result<()> {
    fs::create_dir_all(inst_dir)?;
    let json = serde_json::to_string_pretty(entries)?;
    fs::write(addons_manifest_path(inst_dir), json)
        .context("アドオン一覧の保存に失敗しました")?;
    Ok(())
}

fn read_level_name(inst_dir: &Path) -> String {
    let props_path = inst_dir.join("server.properties");
    if let Ok(text) = fs::read_to_string(props_path) {
        let map = parse_properties_map(&text);
        if let Some(v) = map.get("level-name") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    "Bedrock level".to_string()
}

pub fn sync_world_packs(inst_dir: &Path, entries: &[BedrockAddonEntry]) -> Result<()> {
    let level_name = read_level_name(inst_dir);
    let world_dir = inst_dir.join("worlds").join(level_name);
    fs::create_dir_all(&world_dir)?;

    let bp: Vec<_> = entries
        .iter()
        .filter(|e| e.enabled && e.pack_type == "behavior")
        .map(|e| {
            serde_json::json!({
                "pack_id": e.uuid,
                "version": e.version
            })
        })
        .collect();
    let rp: Vec<_> = entries
        .iter()
        .filter(|e| e.enabled && e.pack_type == "resource")
        .map(|e| {
            serde_json::json!({
                "pack_id": e.uuid,
                "version": e.version
            })
        })
        .collect();

    fs::write(
        world_dir.join("world_behavior_packs.json"),
        serde_json::to_string_pretty(&bp)?,
    )?;
    fs::write(
        world_dir.join("world_resource_packs.json"),
        serde_json::to_string_pretty(&rp)?,
    )?;
    Ok(())
}

fn extract_pack_from_reader<R: Read + io::Seek>(
    archive: &mut ZipArchive<R>,
    prefix: &str,
    inst_dir: &Path,
    entries: &mut Vec<BedrockAddonEntry>,
) -> Result<BedrockAddonEntry> {
    let manifest_entry_name = if prefix.is_empty() {
        "manifest.json".to_string()
    } else {
        format!("{}/manifest.json", prefix.trim_end_matches('/'))
    };

    let manifest_text = {
        let mut entry = archive
            .by_name(&manifest_entry_name)
            .with_context(|| format!("{} が見つかりません", manifest_entry_name))?;
        let mut text = String::new();
        entry.read_to_string(&mut text)?;
        text
    };

    let (name, uuid, version, pack_type) = parse_bedrock_manifest(&manifest_text)?;
    let folder_name = sanitize_folder_name(&name, &uuid);
    let base_dir = if pack_type == "behavior" {
        inst_dir.join("behavior_packs")
    } else {
        inst_dir.join("resource_packs")
    };
    let dest_dir = base_dir.join(&folder_name);
    if dest_dir.exists() {
        let _ = fs::remove_dir_all(&dest_dir);
    }
    fs::create_dir_all(&dest_dir)?;

    let prefix_slash = if prefix.is_empty() {
        String::new()
    } else {
        format!("{}/", prefix.trim_end_matches('/'))
    };

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let norm = entry.name().replace('\\', "/");
        let rel_str = if prefix_slash.is_empty() {
            norm.as_str()
        } else if let Some(r) = norm.strip_prefix(&prefix_slash) {
            r
        } else {
            continue;
        };
        if rel_str.is_empty() || rel_str.contains("..") {
            continue;
        }
        let out_path = dest_dir.join(rel_str);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&out_path)?;
        io::copy(&mut entry, &mut out)?;
    }

    let item = BedrockAddonEntry {
        uuid: uuid.clone(),
        name,
        pack_type: pack_type.clone(),
        folder_name,
        version,
        enabled: true,
    };
    entries.retain(|e| !(e.uuid == uuid && e.pack_type == pack_type));
    entries.push(item.clone());
    Ok(item)
}

pub fn install_bedrock_addon_bytes(
    inst_dir: &Path,
    bytes: &[u8],
    entries: &mut Vec<BedrockAddonEntry>,
) -> Result<usize> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).context("アドオンファイルを ZIP として開けません")?;

    // 1. ルートに manifest.json がある単一パック
    if archive.by_name("manifest.json").is_ok() {
        extract_pack_from_reader(&mut archive, "", inst_dir, entries)?;
        return Ok(1);
    }

    // 2. 入れ子の .mcpack / .zip またはサブフォルダの manifest.json を収集
    let mut nested_archives = Vec::new();
    let mut manifest_prefixes = Vec::new();
    for i in 0..archive.len() {
        let Ok(entry) = archive.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let norm = entry.name().replace('\\', "/");
        let lower = norm.to_ascii_lowercase();
        if lower.ends_with(".mcpack") || lower.ends_with(".zip") {
            nested_archives.push(norm);
        } else if lower.ends_with("/manifest.json") {
            if let Some(prefix) = norm.strip_suffix("/manifest.json") {
                // 最浅階層 (1段) のみ対象にして二重登録を防ぐ
                if !prefix.contains('/') {
                    manifest_prefixes.push(prefix.to_string());
                }
            }
        }
    }

    let mut installed = 0;
    for nested_name in nested_archives {
        let mut inner_bytes = Vec::new();
        if let Ok(mut entry) = archive.by_name(&nested_name) {
            if entry.read_to_end(&mut inner_bytes).is_ok() {
                if let Ok(count) = install_bedrock_addon_bytes(inst_dir, &inner_bytes, entries) {
                    installed += count;
                }
            }
        }
    }

    for prefix in manifest_prefixes {
        if extract_pack_from_reader(&mut archive, &prefix, inst_dir, entries).is_ok() {
            installed += 1;
        }
    }

    if installed == 0 {
        return Err(anyhow!("有効な Bedrock アドオン (manifest.json) が見つかりませんでした"));
    }
    Ok(installed)
}

pub fn list_bedrock_addons(instance_id: &str) -> Result<Vec<BedrockAddonEntry>> {
    validate_instance_id(instance_id)?;
    Ok(load_bedrock_addons(&instance_dir(instance_id)))
}

pub fn install_bedrock_addons(instance_id: &str, file_paths: &[String]) -> Result<Vec<BedrockAddonEntry>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    if cfg.server_type != ServerType::Bedrock {
        return Err(anyhow!("Bedrock サーバー専用機能です"));
    }
    let inst_dir = instance_dir(instance_id);
    let mut entries = load_bedrock_addons(&inst_dir);
    let mut total = 0;

    for fp in file_paths {
        let bytes = fs::read(fp).with_context(|| format!("ファイルを読み込めません: {}", fp))?;
        total += install_bedrock_addon_bytes(&inst_dir, &bytes, &mut entries)?;
    }

    if total == 0 {
        return Err(anyhow!("導入できたパックがありませんでした"));
    }

    save_bedrock_addons(&inst_dir, &entries)?;
    sync_world_packs(&inst_dir, &entries)?;
    Ok(entries)
}

pub fn toggle_bedrock_addon(
    instance_id: &str,
    pack_type: &str,
    uuid: &str,
    enabled: bool,
) -> Result<Vec<BedrockAddonEntry>> {
    validate_instance_id(instance_id)?;
    let inst_dir = instance_dir(instance_id);
    let mut entries = load_bedrock_addons(&inst_dir);
    let item = entries
        .iter_mut()
        .find(|e| e.uuid == uuid && e.pack_type == pack_type)
        .ok_or_else(|| anyhow!("アドオンが見つかりません"))?;
    item.enabled = enabled;
    save_bedrock_addons(&inst_dir, &entries)?;
    sync_world_packs(&inst_dir, &entries)?;
    Ok(entries)
}

pub fn remove_bedrock_addon(
    instance_id: &str,
    pack_type: &str,
    uuid: &str,
) -> Result<Vec<BedrockAddonEntry>> {
    validate_instance_id(instance_id)?;
    let inst_dir = instance_dir(instance_id);
    let mut entries = load_bedrock_addons(&inst_dir);
    if let Some(pos) = entries
        .iter()
        .position(|e| e.uuid == uuid && e.pack_type == pack_type)
    {
        let removed = entries.remove(pos);
        let dir = if removed.pack_type == "behavior" {
            inst_dir.join("behavior_packs").join(&removed.folder_name)
        } else {
            inst_dir.join("resource_packs").join(&removed.folder_name)
        };
        if dir.is_dir() {
            let _ = fs::remove_dir_all(dir);
        }
        save_bedrock_addons(&inst_dir, &entries)?;
        sync_world_packs(&inst_dir, &entries)?;
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use uuid::Uuid;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_pack_bytes(manifest_json: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = ZipWriter::new(Cursor::new(&mut buf));
            zip.start_file("manifest.json", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(manifest_json.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn install_mcaddon_extracts_both_packs_and_syncs_world_json() {
        let root = std::env::temp_dir().join(format!("craftdock-bdsaddon-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("server.properties"), b"level-name=myworld\n").unwrap();

        let bp_bytes = make_pack_bytes(
            r#"{
                "header": {"name": "Cool BP", "uuid": "11111111-1111-1111-1111-111111111111", "version": [1, 2, 3]},
                "modules": [{"type": "data"}]
            }"#,
        );
        let rp_bytes = make_pack_bytes(
            r#"{
                "header": {"name": "Cool RP", "uuid": "22222222-2222-2222-2222-222222222222", "version": [1, 2, 3]},
                "modules": [{"type": "resources"}]
            }"#,
        );

        let mut mcaddon = Vec::new();
        {
            let mut zip = ZipWriter::new(Cursor::new(&mut mcaddon));
            zip.start_file("cool_bp.mcpack", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&bp_bytes).unwrap();
            zip.start_file("cool_rp.mcpack", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&rp_bytes).unwrap();
            zip.finish().unwrap();
        }

        let mut entries = Vec::new();
        let count = install_bedrock_addon_bytes(&root, &mcaddon, &mut entries).unwrap();
        assert_eq!(count, 2);
        assert_eq!(entries.len(), 2);

        sync_world_packs(&root, &entries).unwrap();
        let bp_json = fs::read_to_string(root.join("worlds/myworld/world_behavior_packs.json")).unwrap();
        let rp_json = fs::read_to_string(root.join("worlds/myworld/world_resource_packs.json")).unwrap();
        assert!(bp_json.contains("11111111-1111-1111-1111-111111111111"));
        assert!(rp_json.contains("22222222-2222-2222-2222-222222222222"));

        let _ = fs::remove_dir_all(&root);
    }
}
