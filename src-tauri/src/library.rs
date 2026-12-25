use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use base64::Engine;
use uuid::Uuid;
use walkdir::WalkDir;

use crate::models::{
    LibraryModItem, LibraryOverview, LibraryServerItem, LibraryTemplatesInfo, ModEntry, ModSide,
    ServerType,
};
use crate::mods;
use crate::storage::{
    instance_dir, library_dir, library_loaders_dir, library_mods_dir, library_servers_dir,
    library_templates_dir, load_instance_config, runtimes_dir, validate_instance_id,
};

const LIBRARY_MODS_MANIFEST: &str = "mods.json";

fn library_mods_manifest_path(lib_dir: &Path) -> PathBuf {
    lib_dir.join(LIBRARY_MODS_MANIFEST)
}

fn safe_single_segment(name: &str) -> Result<()> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(anyhow!("不正なファイル名です: {}", name));
    }
    Ok(())
}

fn dir_size_bytes(path: &Path) -> u64 {
    if path.is_file() {
        return fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    if !path.is_dir() {
        return 0;
    }
    WalkDir::new(path)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

pub fn load_library_mods() -> Vec<LibraryModItem> {
    load_library_mods_in_dir(&library_dir())
}

pub fn load_library_mods_in_dir(lib_dir: &Path) -> Vec<LibraryModItem> {
    let path = library_mods_manifest_path(lib_dir);
    if !path.is_file() {
        return Vec::new();
    }
    fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_library_mods_in_dir(lib_dir: &Path, items: &[LibraryModItem]) -> Result<()> {
    fs::create_dir_all(lib_dir)?;
    let json = serde_json::to_string_pretty(items)?;
    fs::write(library_mods_manifest_path(lib_dir), json)
        .context("ライブラリ mods.json の保存に失敗しました")?;
    Ok(())
}

pub fn register_mod_file_in_library(
    src_jar: &Path,
    mut meta: LibraryModItem,
) -> Result<LibraryModItem> {
    register_mod_file_in_dirs(&library_dir(), src_jar, &mut meta)?;
    Ok(meta)
}

pub fn register_mod_file_in_dirs(
    lib_dir: &Path,
    src_jar: &Path,
    meta: &mut LibraryModItem,
) -> Result<()> {
    let mods_dir = lib_dir.join("mods");
    fs::create_dir_all(&mods_dir)?;
    let safe_name = mods::sanitize_jar_filename(&meta.filename)?;
    let storage_name = meta
        .storage_name
        .clone()
        .unwrap_or_else(|| safe_name.clone());
    let dst = mods_dir.join(&storage_name);
    if src_jar != dst {
        fs::copy(src_jar, &dst).context("共有ライブラリへの Mod コピーに失敗しました")?;
    }
    let size_bytes = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
    meta.filename = safe_name;
    meta.storage_name = Some(storage_name);
    meta.size_bytes = size_bytes;

    let mut items = load_library_mods_in_dir(lib_dir);
    items.retain(|m| {
        !(m.filename == meta.filename
            && m.mc_version == meta.mc_version
            && m.server_type == meta.server_type)
    });
    if meta.id.is_empty() {
        meta.id = Uuid::new_v4().to_string();
    }
    items.push(meta.clone());
    items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    save_library_mods_in_dir(lib_dir, &items)?;
    Ok(())
}

pub fn add_local_mod_to_library(
    filename: &str,
    data_base64: &str,
    server_side: ModSide,
    client_side: ModSide,
    mc_version: Option<String>,
    server_type: Option<ServerType>,
) -> Result<Vec<LibraryModItem>> {
    let safe_name = mods::sanitize_jar_filename(filename)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data_base64)
        .context("ファイルデータのデコードに失敗しました")?;

    let lib_mods = library_mods_dir();
    fs::create_dir_all(&lib_mods)?;
    let target = lib_mods.join(&safe_name);
    fs::write(&target, &bytes).context("Mod ファイルの保存に失敗しました")?;

    let title = safe_name
        .strip_suffix(".jar")
        .unwrap_or(&safe_name)
        .to_string();
    let meta = LibraryModItem {
        id: Uuid::new_v4().to_string(),
        filename: safe_name.clone(),
        title,
        version_number: None,
        project_id: None,
        server_side,
        client_side,
        source: "local".to_string(),
        mc_version: mc_version.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        server_type,
        size_bytes: bytes.len() as u64,
        storage_name: Some(safe_name),
    };
    register_mod_file_in_library(&target, meta)?;
    Ok(load_library_mods())
}

pub fn delete_library_mod(mod_id: &str) -> Result<Vec<LibraryModItem>> {
    let lib_dir = library_dir();
    let mut items = load_library_mods_in_dir(&lib_dir);
    if let Some(pos) = items.iter().position(|m| m.id == mod_id) {
        let removed = items.remove(pos);
        let storage_name = removed.storage_name.unwrap_or(removed.filename.clone());
        // 他のエントリで同じファイルを参照していなければ実ファイルも削除
        let still_used = items.iter().any(|m| {
            m.storage_name.as_deref().unwrap_or(m.filename.as_str()) == storage_name
        });
        if !still_used {
            let p = library_mods_dir().join(&storage_name);
            if p.is_file() {
                let _ = fs::remove_file(p);
            }
        }
        save_library_mods_in_dir(&lib_dir, &items)?;
    }
    Ok(items)
}

pub fn apply_library_mods_to_instance(
    instance_id: &str,
    mod_ids: &[String],
) -> Result<Vec<ModEntry>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    if cfg.server_type == ServerType::Vanilla {
        return Err(anyhow!("Vanilla では Mod / プラグインを追加できません"));
    }
    let inst_dir = instance_dir(instance_id);
    apply_library_mods_in_dirs(&library_dir(), &inst_dir, cfg.server_type, mod_ids)
}

pub fn apply_library_mods_in_dirs(
    lib_dir: &Path,
    inst_dir: &Path,
    server_type: ServerType,
    mod_ids: &[String],
) -> Result<Vec<ModEntry>> {
    let id_set: std::collections::HashSet<&str> = mod_ids.iter().map(|s| s.as_str()).collect();
    if id_set.is_empty() {
        return Ok(mods::load_mod_entries(inst_dir));
    }

    let lib_mods_dir = lib_dir.join("mods");
    let lib_items = load_library_mods_in_dir(lib_dir);
    let dst_store = mods::mod_store_dir(inst_dir);
    fs::create_dir_all(&dst_store)?;

    let mut dst_entries = mods::load_mod_entries(inst_dir);

    for item in lib_items {
        if !id_set.contains(item.id.as_str()) {
            continue;
        }
        let storage_name = item.storage_name.as_deref().unwrap_or(&item.filename);
        let src_path = lib_mods_dir.join(storage_name);
        if !src_path.is_file() {
            continue;
        }
        fs::copy(&src_path, dst_store.join(&item.filename))
            .with_context(|| format!("{} の配置に失敗しました", item.filename))?;

        dst_entries.retain(|m| m.filename != item.filename);
        dst_entries.push(ModEntry {
            id: Uuid::new_v4().to_string(),
            filename: item.filename,
            title: item.title,
            version_number: item.version_number,
            project_id: item.project_id,
            server_side: item.server_side,
            client_side: item.client_side,
            enabled: true,
            source: item.source,
        });
    }

    mods::save_mod_entries(inst_dir, &dst_entries)?;
    mods::sync_active_mods(inst_dir, server_type, &dst_entries)?;
    Ok(dst_entries)
}

fn count_json_array(path: &Path) -> usize {
    if !path.is_file() {
        return 0;
    }
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_array().map(|a| a.len()))
        .unwrap_or(0)
}

pub fn get_templates_info() -> LibraryTemplatesInfo {
    get_templates_info_in_dir(&library_templates_dir())
}

pub fn get_templates_info_in_dir(tpl_dir: &Path) -> LibraryTemplatesInfo {
    let ops = tpl_dir.join("ops.json");
    let wl = tpl_dir.join("whitelist.json");
    LibraryTemplatesInfo {
        has_ops: ops.is_file(),
        ops_count: count_json_array(&ops),
        has_whitelist: wl.is_file(),
        whitelist_count: count_json_array(&wl),
    }
}

pub fn get_library_overview() -> Result<LibraryOverview> {
    let mods = load_library_mods();
    let mut servers = Vec::new();
    let mut total_size_bytes: u64 = mods.iter().map(|m| m.size_bytes).sum();

    let s_dir = library_servers_dir();
    if s_dir.is_dir() {
        for entry in fs::read_dir(&s_dir)?.flatten() {
            let path = entry.path();
            if path.is_file() {
                let key = entry.file_name().to_string_lossy().to_string();
                let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                total_size_bytes += size_bytes;
                servers.push(LibraryServerItem {
                    label: key.clone(),
                    key,
                    kind: "server".to_string(),
                    size_bytes,
                });
            }
        }
    }

    let l_dir = library_loaders_dir();
    if l_dir.is_dir() {
        for entry in fs::read_dir(&l_dir)?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let key = entry.file_name().to_string_lossy().to_string();
                let size_bytes = dir_size_bytes(&path);
                total_size_bytes += size_bytes;
                servers.push(LibraryServerItem {
                    label: format!("{} (構築済)", key),
                    key,
                    kind: "loader".to_string(),
                    size_bytes,
                });
            }
        }
    }

    let r_dir = runtimes_dir();
    if r_dir.is_dir() {
        for entry in fs::read_dir(&r_dir)?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let key = entry.file_name().to_string_lossy().to_string();
                let size_bytes = dir_size_bytes(&path);
                total_size_bytes += size_bytes;
                servers.push(LibraryServerItem {
                    label: key.to_uppercase(),
                    key,
                    kind: "java".to_string(),
                    size_bytes,
                });
            }
        }
    }

    servers.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.key.cmp(&b.key)));

    let templates = get_templates_info();
    total_size_bytes += dir_size_bytes(&library_templates_dir());

    Ok(LibraryOverview {
        mods,
        servers,
        templates,
        total_size_bytes,
    })
}

pub fn delete_library_server_item(kind: &str, key: &str) -> Result<LibraryOverview> {
    safe_single_segment(key)?;
    match kind {
        "server" => {
            let p = library_servers_dir().join(key);
            if p.is_file() {
                fs::remove_file(p)?;
            }
        }
        "loader" => {
            let p = library_loaders_dir().join(key);
            if p.is_dir() {
                fs::remove_dir_all(p)?;
            }
        }
        "java" => {
            let p = runtimes_dir().join(key);
            if p.is_dir() {
                fs::remove_dir_all(p)?;
            }
        }
        _ => return Err(anyhow!("不明な種別です: {}", kind)),
    }
    get_library_overview()
}

pub fn save_templates_from_instance(
    instance_id: &str,
    save_ops: bool,
    save_whitelist: bool,
) -> Result<Vec<String>> {
    validate_instance_id(instance_id)?;
    save_templates_in_dirs(
        &instance_dir(instance_id),
        &library_templates_dir(),
        save_ops,
        save_whitelist,
    )
}

pub fn save_templates_in_dirs(
    inst_dir: &Path,
    tpl_dir: &Path,
    save_ops: bool,
    save_whitelist: bool,
) -> Result<Vec<String>> {
    fs::create_dir_all(tpl_dir)?;
    let mut saved = Vec::new();
    if save_ops {
        let src = inst_dir.join("ops.json");
        if src.is_file() {
            fs::copy(&src, tpl_dir.join("ops.json"))?;
            saved.push("ops.json".to_string());
        }
    }
    if save_whitelist {
        let src = inst_dir.join("whitelist.json");
        if src.is_file() {
            fs::copy(&src, tpl_dir.join("whitelist.json"))?;
            saved.push("whitelist.json".to_string());
        }
    }
    if saved.is_empty() {
        return Err(anyhow!("保存対象のファイルが見つかりませんでした"));
    }
    Ok(saved)
}

pub fn apply_templates_to_instance(
    instance_id: &str,
    apply_ops: bool,
    apply_whitelist: bool,
) -> Result<Vec<String>> {
    validate_instance_id(instance_id)?;
    apply_templates_in_dirs(
        &library_templates_dir(),
        &instance_dir(instance_id),
        apply_ops,
        apply_whitelist,
    )
}

pub fn apply_templates_in_dirs(
    tpl_dir: &Path,
    inst_dir: &Path,
    apply_ops: bool,
    apply_whitelist: bool,
) -> Result<Vec<String>> {
    fs::create_dir_all(inst_dir)?;
    let mut applied = Vec::new();
    if apply_ops {
        let src = tpl_dir.join("ops.json");
        if src.is_file() {
            fs::copy(&src, inst_dir.join("ops.json"))?;
            applied.push("ops.json".to_string());
        }
    }
    if apply_whitelist {
        let src = tpl_dir.join("whitelist.json");
        if src.is_file() {
            fs::copy(&src, inst_dir.join("whitelist.json"))?;
            applied.push("whitelist.json".to_string());
        }
    }
    if applied.is_empty() {
        return Err(anyhow!("ライブラリに該当テンプレートがありません"));
    }
    Ok(applied)
}

pub fn delete_library_template(kind: &str) -> Result<LibraryTemplatesInfo> {
    let tpl_dir = library_templates_dir();
    let file = match kind {
        "ops" => tpl_dir.join("ops.json"),
        "whitelist" => tpl_dir.join("whitelist.json"),
        _ => return Err(anyhow!("不明なテンプレート種別です: {}", kind)),
    };
    if file.is_file() {
        fs::remove_file(file)?;
    }
    Ok(get_templates_info_in_dir(&tpl_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_and_apply_library_mods() {
        let root = std::env::temp_dir().join(format!("craftdock-lib-test-{}", Uuid::new_v4()));
        let lib_dir = root.join("library");
        let inst_dir = root.join("instance");
        fs::create_dir_all(&root).unwrap();
        let src_jar = root.join("lithium.jar");
        fs::write(&src_jar, b"dummy-jar").unwrap();

        let mut meta = LibraryModItem {
            id: "lib-1".to_string(),
            filename: "lithium.jar".to_string(),
            title: "Lithium".to_string(),
            version_number: Some("0.14".to_string()),
            project_id: Some("gvQqBUqZ".to_string()),
            server_side: ModSide::Required,
            client_side: ModSide::Optional,
            source: "modrinth".to_string(),
            mc_version: Some("1.21.4".to_string()),
            server_type: Some(ServerType::Fabric),
            size_bytes: 0,
            storage_name: None,
        };
        register_mod_file_in_dirs(&lib_dir, &src_jar, &mut meta).unwrap();
        assert!(lib_dir.join("mods/lithium.jar").is_file());
        assert_eq!(load_library_mods_in_dir(&lib_dir).len(), 1);

        let entries = apply_library_mods_in_dirs(
            &lib_dir,
            &inst_dir,
            ServerType::Fabric,
            &["lib-1".to_string()],
        )
        .unwrap();
        assert_eq!(entries.len(), 1);
        assert!(mods::mod_store_dir(&inst_dir).join("lithium.jar").is_file());
        assert!(inst_dir.join("mods/lithium.jar").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn save_and_apply_templates_roundtrip() {
        let root = std::env::temp_dir().join(format!("craftdock-tpl-test-{}", Uuid::new_v4()));
        let src_inst = root.join("src");
        let dst_inst = root.join("dst");
        let tpl_dir = root.join("templates");
        fs::create_dir_all(&src_inst).unwrap();
        fs::write(src_inst.join("ops.json"), b"[{\"name\":\"Admin\"}]").unwrap();
        fs::write(
            src_inst.join("whitelist.json"),
            b"[{\"name\":\"Alice\"},{\"name\":\"Bob\"}]",
        )
        .unwrap();

        let saved = save_templates_in_dirs(&src_inst, &tpl_dir, true, true).unwrap();
        assert_eq!(saved, vec!["ops.json", "whitelist.json"]);

        let info = get_templates_info_in_dir(&tpl_dir);
        assert!(info.has_ops);
        assert_eq!(info.ops_count, 1);
        assert!(info.has_whitelist);
        assert_eq!(info.whitelist_count, 2);

        let applied = apply_templates_in_dirs(&tpl_dir, &dst_inst, true, true).unwrap();
        assert_eq!(applied, vec!["ops.json", "whitelist.json"]);
        assert_eq!(
            fs::read_to_string(dst_inst.join("ops.json")).unwrap(),
            "[{\"name\":\"Admin\"}]"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
