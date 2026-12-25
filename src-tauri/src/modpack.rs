use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;
use zip::ZipArchive;

use crate::curseforge;
use crate::downloader;
use crate::library;
use crate::models::{
    ImportModpackRequest, ImportModpackResult, InstanceConfig, LibraryModItem, ManualDownloadMod,
    ModEntry, ModSide, ModpackFormat, ModpackPreview, ServerProperties, ServerType,
    SetupProgressEvent,
};
use crate::mods;
use crate::storage;

// --- Modrinth .mrpack 構造 ---

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MrpackIndex {
    name: String,
    dependencies: HashMap<String, String>,
    #[serde(default)]
    files: Vec<MrpackFile>,
}

#[derive(Deserialize)]
struct MrpackFile {
    path: String,
    #[serde(default)]
    env: Option<MrpackEnv>,
    #[serde(default)]
    downloads: Vec<String>,
}

#[derive(Deserialize)]
struct MrpackEnv {
    #[serde(default)]
    client: String,
    #[serde(default)]
    server: String,
}

// --- CurseForge manifest.json 構造 ---

#[derive(Deserialize)]
struct CfManifest {
    name: String,
    minecraft: CfManifestMinecraft,
    #[serde(default)]
    overrides: Option<String>,
    #[serde(default)]
    files: Vec<CfManifestFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfManifestMinecraft {
    version: String,
    #[serde(default)]
    mod_loaders: Vec<CfManifestLoader>,
}

#[derive(Deserialize)]
struct CfManifestLoader {
    id: String,
    #[serde(default)]
    primary: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfManifestFile {
    #[serde(rename = "fileID")]
    file_id: u64,
}

fn emit_progress(app: &AppHandle, stage: &str, message: &str, percent: u8) {
    let _ = app.emit(
        "setup-progress",
        SetupProgressEvent {
            stage: stage.to_string(),
            message: message.to_string(),
            percent,
        },
    );
}

fn safe_join_rel(root: &Path, rel: &str) -> Result<PathBuf> {
    let normalized = rel.replace('\\', "/");
    let p = Path::new(&normalized);
    let mut out = root.to_path_buf();
    for comp in p.components() {
        match comp {
            Component::Normal(c) => out.push(c),
            Component::CurDir => {}
            _ => return Err(anyhow!("不正なパスです: {}", rel)),
        }
    }
    Ok(out)
}

fn read_zip_text(archive: &mut ZipArchive<File>, entry_name: &str) -> Option<String> {
    let mut entry = archive.by_name(entry_name).ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).ok()?;
    Some(text)
}

fn parse_mrpack_loader(deps: &HashMap<String, String>) -> (ServerType, Option<String>) {
    if let Some(v) = deps.get("neoforge") {
        (ServerType::NeoForge, Some(v.clone()))
    } else if let Some(v) = deps.get("fabric-loader") {
        (ServerType::Fabric, Some(v.clone()))
    } else if let Some(v) = deps.get("forge") {
        (ServerType::Forge, Some(v.clone()))
    } else {
        (ServerType::Vanilla, None)
    }
}

fn parse_cf_loader(loaders: &[CfManifestLoader]) -> (ServerType, Option<String>) {
    let selected = loaders
        .iter()
        .find(|l| l.primary)
        .or_else(|| loaders.first());
    let Some(loader) = selected else {
        return (ServerType::Vanilla, None);
    };
    let id = loader.id.as_str();
    if let Some(ver) = id.strip_prefix("neoforge-") {
        (ServerType::NeoForge, Some(ver.to_string()))
    } else if let Some(ver) = id.strip_prefix("fabric-") {
        (ServerType::Fabric, Some(ver.to_string()))
    } else if let Some(ver) = id.strip_prefix("forge-") {
        (ServerType::Forge, Some(ver.to_string()))
    } else {
        (ServerType::Vanilla, None)
    }
}

pub fn inspect_modpack(file_path: &Path) -> Result<ModpackPreview> {
    if !file_path.is_file() {
        return Err(anyhow!("ファイルが見つかりません"));
    }
    let file = File::open(file_path).context("Modパックファイルを開けませんでした")?;
    let mut archive = ZipArchive::new(file).context("有効な ZIP / .mrpack ファイルではありません")?;

    if let Some(text) = read_zip_text(&mut archive, "modrinth.index.json") {
        let index: MrpackIndex =
            serde_json::from_str(&text).context("modrinth.index.json の解析に失敗しました")?;
        let mc_version = index
            .dependencies
            .get("minecraft")
            .cloned()
            .ok_or_else(|| anyhow!("modrinth.index.json に Minecraft バージョンがありません"))?;
        let (server_type, loader_version) = parse_mrpack_loader(&index.dependencies);
        return Ok(ModpackPreview {
            format: ModpackFormat::Modrinth,
            name: index.name,
            mc_version,
            server_type,
            loader_version,
            file_count: index.files.len(),
            requires_curseforge_key: false,
        });
    }

    if let Some(text) = read_zip_text(&mut archive, "manifest.json") {
        let manifest: CfManifest =
            serde_json::from_str(&text).context("manifest.json の解析に失敗しました")?;
        let (server_type, loader_version) = parse_cf_loader(&manifest.minecraft.mod_loaders);
        return Ok(ModpackPreview {
            format: ModpackFormat::CurseForge,
            name: manifest.name,
            mc_version: manifest.minecraft.version,
            server_type,
            loader_version,
            file_count: manifest.files.len(),
            requires_curseforge_key: true,
        });
    }

    Err(anyhow!(
        "対応していない Modパック形式です（.mrpack または CurseForge .zip が必要です）"
    ))
}

fn extract_overrides_prefix(
    zip_path: &Path,
    prefix: &str,
    inst_dir: &Path,
    entries: &mut Vec<ModEntry>,
    source: &str,
) -> Result<usize> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)?;
    let prefix_norm = format!("{}/", prefix.trim_matches('/'));
    let store = mods::mod_store_dir(inst_dir);
    let mut added = 0;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name_norm = entry.name().replace('\\', "/");
        let Some(rel) = name_norm.strip_prefix(&prefix_norm) else {
            continue;
        };
        if rel.is_empty() {
            continue;
        }

        // mods/*.jar は mod_store に入れて管理対象にする
        if let Some(jar_rel) = rel.strip_prefix("mods/") {
            if !jar_rel.contains('/') && jar_rel.to_ascii_lowercase().ends_with(".jar") {
                let safe_name = mods::sanitize_jar_filename(jar_rel)?;
                fs::create_dir_all(&store)?;
                let dst_path = store.join(&safe_name);
                let mut out = File::create(&dst_path)?;
                io::copy(&mut entry, &mut out)?;
                drop(out);
                let server_side = if mods::detect_client_only_jar(&dst_path) {
                    ModSide::Unsupported
                } else {
                    ModSide::Required
                };
                entries.retain(|m| m.filename != safe_name);
                let title = safe_name.strip_suffix(".jar").unwrap_or(&safe_name).to_string();
                entries.push(ModEntry {
                    id: Uuid::new_v4().to_string(),
                    filename: safe_name,
                    title,
                    version_number: None,
                    project_id: None,
                    server_side,
                    client_side: ModSide::Required,
                    enabled: true,
                    source: source.to_string(),
                });
                added += 1;
                continue;
            }
        }

        let out_path = safe_join_rel(inst_dir, rel)?;
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&out_path)?;
        io::copy(&mut entry, &mut out)?;
    }

    Ok(added)
}

pub async fn import_modpack(
    app: AppHandle,
    req: ImportModpackRequest,
) -> Result<ImportModpackResult> {
    if req.name.trim().is_empty() {
        return Err(anyhow!("サーバー名を入力してください"));
    }
    if !req.eula_accepted {
        return Err(anyhow!("Minecraft EULA に同意する必要があります"));
    }

    let zip_path = PathBuf::from(&req.file_path);
    let preview = inspect_modpack(&zip_path)?;

    let cf_api_key = if preview.requires_curseforge_key {
        Some(curseforge::require_api_key()?)
    } else {
        None
    };

    storage::ensure_base_dirs()?;
    let id = Uuid::new_v4().to_string();
    let java_major = downloader::required_java_for_mc(&preview.mc_version);
    let inst_dir = storage::instance_dir(&id);
    fs::create_dir_all(&inst_dir)?;

    let setup_res: Result<ImportModpackResult> = async {
        // 1. Java & サーバー本体導入
        let java_exe = downloader::ensure_java_runtime(java_major, Some(&app)).await?;
        let installed_loader = downloader::download_server_jar(
            preview.server_type,
            &preview.mc_version,
            &inst_dir,
            &java_exe,
            preview.loader_version.as_deref(),
            Some(&app),
        )
        .await?;

        let port = req.port.unwrap_or(25565).max(1024);
        storage::write_eula(&inst_dir, true)?;
        let props = ServerProperties {
            motd: format!("{} - CraftDock", req.name.trim()),
            server_port: port,
            ..ServerProperties::default()
        };
        storage::write_server_properties(&inst_dir, &props)?;

        let mut mod_entries: Vec<ModEntry> = Vec::new();
        let mut manual_mods: Vec<ManualDownloadMod> = Vec::new();
        let mut skipped_assets: Vec<String> = Vec::new();
        let mut installed_mods: usize = 0;
        let mut modrinth_fallback_mods: usize = 0;

        let client = downloader::http_client()?;
        let store = mods::mod_store_dir(&inst_dir);
        fs::create_dir_all(&store)?;

        match preview.format {
            ModpackFormat::Modrinth => {
                let text = {
                    let file = File::open(&zip_path)?;
                    let mut archive = ZipArchive::new(file)?;
                    read_zip_text(&mut archive, "modrinth.index.json")
                        .ok_or_else(|| anyhow!("modrinth.index.json が見つかりません"))?
                };
                let index: MrpackIndex = serde_json::from_str(&text)?;
                let total = index.files.len().max(1);

                for (idx, mf) in index.files.iter().enumerate() {
                    let pct = 60 + ((idx as f32 / total as f32) * 30.0) as u8;
                    emit_progress(
                        &app,
                        "mods",
                        &format!("Mod を取得中 ({}/{})", idx + 1, index.files.len()),
                        pct.min(90),
                    );

                    let path_norm = mf.path.replace('\\', "/");
                    let is_mod_jar = path_norm.starts_with("mods/")
                        && path_norm.to_ascii_lowercase().ends_with(".jar");

                    let env_server = mf
                        .env
                        .as_ref()
                        .map(|e| ModSide::from_modrinth(&e.server))
                        .unwrap_or(ModSide::Required);
                    let env_client = mf
                        .env
                        .as_ref()
                        .map(|e| ModSide::from_modrinth(&e.client))
                        .unwrap_or(ModSide::Required);

                    if !is_mod_jar && env_server == ModSide::Unsupported {
                        skipped_assets.push(
                            Path::new(&path_norm)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&path_norm)
                                .to_string(),
                        );
                        continue;
                    }

                    let Some(url) = mf.downloads.first() else {
                        if is_mod_jar {
                            let fname = Path::new(&path_norm)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&path_norm)
                                .to_string();
                            manual_mods.push(ManualDownloadMod {
                                filename: fname,
                                mod_id: None,
                                file_id: None,
                                url: None,
                            });
                        } else {
                            skipped_assets.push(path_norm);
                        }
                        continue;
                    };

                    if is_mod_jar {
                        let safe_name = mods::sanitize_jar_filename(&path_norm)?;
                        let url_hash = hex::encode(Sha256::digest(url.as_bytes()));
                        let cache_key = format!("mrurl-{}-{}", &url_hash[..12], safe_name);
                        let dst_path = store.join(&safe_name);
                        if mods::download_or_copy_cached_mod(&client, url, &cache_key, &dst_path)
                            .await
                            .is_err()
                        {
                            manual_mods.push(ManualDownloadMod {
                                filename: safe_name,
                                mod_id: None,
                                file_id: None,
                                url: Some(url.clone()),
                            });
                            continue;
                        }
                        let title = safe_name.strip_suffix(".jar").unwrap_or(&safe_name).to_string();
                        mod_entries.retain(|m| m.filename != safe_name);
                        mod_entries.push(ModEntry {
                            id: Uuid::new_v4().to_string(),
                            filename: safe_name.clone(),
                            title: title.clone(),
                            version_number: None,
                            project_id: None,
                            server_side: env_server,
                            client_side: env_client,
                            enabled: true,
                            source: "modrinth".to_string(),
                        });
                        let _ = library::register_mod_file_in_library(
                            &dst_path,
                            LibraryModItem {
                                id: Uuid::new_v4().to_string(),
                                filename: safe_name,
                                title,
                                version_number: None,
                                project_id: None,
                                server_side: env_server,
                                client_side: env_client,
                                source: "modrinth".to_string(),
                                mc_version: Some(preview.mc_version.clone()),
                                server_type: Some(preview.server_type),
                                size_bytes: 0,
                                storage_name: Some(cache_key),
                            },
                        );
                        installed_mods += 1;
                    } else {
                        let bytes = match client.get(url).send().await {
                            Ok(r) if r.status().is_success() => match r.bytes().await {
                                Ok(b) => b,
                                Err(_) => {
                                    skipped_assets.push(path_norm);
                                    continue;
                                }
                            },
                            _ => {
                                skipped_assets.push(path_norm);
                                continue;
                            }
                        };
                        let out_path = safe_join_rel(&inst_dir, &path_norm)?;
                        if let Some(parent) = out_path.parent() {
                            fs::create_dir_all(parent)?;
                        }
                        fs::write(out_path, &bytes)?;
                    }
                }

                emit_progress(&app, "mods", "overrides を展開中...", 92);
                installed_mods +=
                    extract_overrides_prefix(&zip_path, "overrides", &inst_dir, &mut mod_entries, "modrinth")?;
                installed_mods += extract_overrides_prefix(
                    &zip_path,
                    "server-overrides",
                    &inst_dir,
                    &mut mod_entries,
                    "modrinth",
                )?;
            }
            ModpackFormat::CurseForge => {
                let text = {
                    let file = File::open(&zip_path)?;
                    let mut archive = ZipArchive::new(file)?;
                    read_zip_text(&mut archive, "manifest.json")
                        .ok_or_else(|| anyhow!("manifest.json が見つかりません"))?
                };
                let manifest: CfManifest = serde_json::from_str(&text)?;
                let api_key = cf_api_key.unwrap_or_default();

                let file_ids: Vec<u64> = manifest.files.iter().map(|f| f.file_id).collect();
                emit_progress(&app, "mods", "CurseForge ファイル情報を取得中...", 56);
                let infos = curseforge::fetch_files_by_ids(&api_key, &file_ids).await?;

                let mut direct_files = Vec::new();
                let mut restricted_files = Vec::new();
                for info in infos {
                    if !info.file_name.to_ascii_lowercase().ends_with(".jar") {
                        skipped_assets.push(info.file_name);
                        continue;
                    }
                    if info.download_url.as_deref().is_some_and(|u| !u.is_empty()) {
                        direct_files.push(info);
                    } else {
                        restricted_files.push(info);
                    }
                }

                // 配布制限 Mod を Modrinth の SHA1 照合で自動補完
                let restricted_hashes: Vec<String> = restricted_files
                    .iter()
                    .filter_map(|f| f.sha1().map(|s| s.to_string()))
                    .collect();
                let mr_fallback_map = if !restricted_hashes.is_empty() {
                    emit_progress(&app, "mods", "配布制限 Mod を Modrinth で照合中...", 59);
                    mods::lookup_modrinth_urls_by_sha1(&restricted_hashes)
                        .await
                        .unwrap_or_default()
                } else {
                    HashMap::new()
                };

                let total_dl = (direct_files.len() + restricted_files.len()).max(1);
                let mut done_dl: usize = 0;

                // 直接ダウンロード可能な Mod
                for info in direct_files {
                    done_dl += 1;
                    let pct = 60 + ((done_dl as f32 / total_dl as f32) * 30.0) as u8;
                    emit_progress(
                        &app,
                        "mods",
                        &format!("Mod を取得中 ({}/{})", done_dl, total_dl),
                        pct.min(90),
                    );
                    let dl_url = info.download_url.as_deref().unwrap_or_default();
                    let safe_name = mods::sanitize_jar_filename(&info.file_name)?;
                    let cache_key = format!("cf-{}-{}", info.mod_id, safe_name);
                    let dst_path = store.join(&safe_name);
                    if mods::download_or_copy_cached_mod(&client, dl_url, &cache_key, &dst_path)
                        .await
                        .is_err()
                    {
                        manual_mods.push(ManualDownloadMod {
                            filename: safe_name,
                            mod_id: Some(info.mod_id),
                            file_id: Some(info.id),
                            url: None,
                        });
                        continue;
                    }
                    let title = if !info.display_name.trim().is_empty() {
                        info.display_name.clone()
                    } else {
                        safe_name.strip_suffix(".jar").unwrap_or(&safe_name).to_string()
                    };
                    let server_side = if mods::detect_client_only_jar(&dst_path) {
                        ModSide::Unsupported
                    } else {
                        ModSide::Required
                    };
                    let project_key = format!("cf:{}", info.mod_id);
                    mod_entries.retain(|m| m.filename != safe_name);
                    mod_entries.push(ModEntry {
                        id: Uuid::new_v4().to_string(),
                        filename: safe_name.clone(),
                        title: title.clone(),
                        version_number: None,
                        project_id: Some(project_key.clone()),
                        server_side,
                        client_side: ModSide::Required,
                        enabled: true,
                        source: "curseforge".to_string(),
                    });
                    let _ = library::register_mod_file_in_library(
                        &dst_path,
                        LibraryModItem {
                            id: Uuid::new_v4().to_string(),
                            filename: safe_name,
                            title,
                            version_number: None,
                            project_id: Some(project_key),
                            server_side,
                            client_side: ModSide::Required,
                            source: "curseforge".to_string(),
                            mc_version: Some(preview.mc_version.clone()),
                            server_type: Some(preview.server_type),
                            size_bytes: 0,
                            storage_name: Some(cache_key),
                        },
                    );
                    installed_mods += 1;
                }

                // 配布制限 Mod（Modrinth フォールバック → だめなら手動案内）
                let mut unresolved = Vec::new();
                for info in restricted_files {
                    done_dl += 1;
                    let pct = 60 + ((done_dl as f32 / total_dl as f32) * 30.0) as u8;
                    emit_progress(
                        &app,
                        "mods",
                        &format!("Mod を取得中 ({}/{})", done_dl, total_dl),
                        pct.min(90),
                    );
                    let mr_url = info
                        .sha1()
                        .and_then(|h| mr_fallback_map.get(&h.to_ascii_lowercase()));

                    if let Some(url) = mr_url {
                        let safe_name = mods::sanitize_jar_filename(&info.file_name)?;
                        let cache_key = format!("cf-{}-{}", info.mod_id, safe_name);
                        let dst_path = store.join(&safe_name);
                        if mods::download_or_copy_cached_mod(&client, url, &cache_key, &dst_path)
                            .await
                            .is_ok()
                        {
                            let title = if !info.display_name.trim().is_empty() {
                                info.display_name.clone()
                            } else {
                                safe_name.strip_suffix(".jar").unwrap_or(&safe_name).to_string()
                            };
                            let server_side = if mods::detect_client_only_jar(&dst_path) {
                                ModSide::Unsupported
                            } else {
                                ModSide::Required
                            };
                            let project_key = format!("cf:{}", info.mod_id);
                            mod_entries.retain(|m| m.filename != safe_name);
                            mod_entries.push(ModEntry {
                                id: Uuid::new_v4().to_string(),
                                filename: safe_name.clone(),
                                title: title.clone(),
                                version_number: None,
                                project_id: Some(project_key.clone()),
                                server_side,
                                client_side: ModSide::Required,
                                enabled: true,
                                source: "modrinth".to_string(),
                            });
                            let _ = library::register_mod_file_in_library(
                                &dst_path,
                                LibraryModItem {
                                    id: Uuid::new_v4().to_string(),
                                    filename: safe_name,
                                    title,
                                    version_number: None,
                                    project_id: Some(project_key),
                                    server_side,
                                    client_side: ModSide::Required,
                                    source: "modrinth".to_string(),
                                    mc_version: Some(preview.mc_version.clone()),
                                    server_type: Some(preview.server_type),
                                    size_bytes: 0,
                                    storage_name: Some(cache_key),
                                },
                            );
                            installed_mods += 1;
                            modrinth_fallback_mods += 1;
                            continue;
                        }
                    }
                    unresolved.push(info);
                }

                // 残った手動取得対象に CurseForge ダウンロードページ URL を付与
                let unresolved_mod_ids: Vec<u64> = unresolved.iter().map(|f| f.mod_id).collect();
                let mod_urls = if !unresolved_mod_ids.is_empty() {
                    curseforge::fetch_mod_urls_by_ids(&api_key, &unresolved_mod_ids)
                        .await
                        .unwrap_or_default()
                } else {
                    HashMap::new()
                };

                for info in unresolved {
                    let url = match mod_urls.get(&info.mod_id) {
                        Some(base) => format!("{}/download/{}", base.trim_end_matches('/'), info.id),
                        None => format!(
                            "https://www.curseforge.com/projects/{}/files/{}",
                            info.mod_id, info.id
                        ),
                    };
                    manual_mods.push(ManualDownloadMod {
                        filename: info.file_name,
                        mod_id: Some(info.mod_id),
                        file_id: Some(info.id),
                        url: Some(url),
                    });
                }

                let overrides_dir = manifest.overrides.as_deref().unwrap_or("overrides");
                emit_progress(&app, "mods", "overrides を展開中...", 92);
                installed_mods += extract_overrides_prefix(
                    &zip_path,
                    overrides_dir,
                    &inst_dir,
                    &mut mod_entries,
                    "curseforge",
                )?;
            }
        }

        mods::save_mod_entries(&inst_dir, &mod_entries)?;
        mods::sync_active_mods(&inst_dir, preview.server_type, &mod_entries)?;

        let config = InstanceConfig {
            id: id.clone(),
            name: req.name.trim().to_string(),
            server_type: preview.server_type,
            mc_version: preview.mc_version,
            port,
            memory_mb: req.memory_mb.max(512),
            eula_accepted: true,
            auto_backup: req.auto_backup,
            java_major,
            created_at: chrono::Utc::now().to_rfc3339(),
            last_started_at: None,
            loader_version: installed_loader.or(preview.loader_version),
            discord_webhook_url: None,
            geyser_enabled: false,
        };
        storage::save_instance_config(&config)?;

        emit_progress(&app, "done", "読み込み完了", 100);
        Ok(ImportModpackResult {
            instance: config,
            installed_mods,
            modrinth_fallback_mods,
            manual_mods,
            skipped_assets,
        })
    }
    .await;

    match setup_res {
        Ok(res) => Ok(res),
        Err(e) => {
            let _ = fs::remove_dir_all(&inst_dir);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_temp_zip(name: &str, entry_name: &str, content: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("craftdock-{}-{}", Uuid::new_v4(), name));
        let file = File::create(&path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file(entry_name, SimpleFileOptions::default())
            .unwrap();
        zip.write_all(content.as_bytes()).unwrap();
        zip.finish().unwrap();
        path
    }

    #[test]
    fn inspect_modrinth_mrpack() {
        let index = serde_json::json!({
            "name": "Test Fabric Pack",
            "dependencies": {
                "minecraft": "1.21.1",
                "fabric-loader": "0.16.9"
            },
            "files": [
                {
                    "path": "mods/lithium.jar",
                    "env": { "client": "optional", "server": "required" },
                    "downloads": ["https://example.com/lithium.jar"]
                }
            ]
        })
        .to_string();

        let path = make_temp_zip("pack.mrpack", "modrinth.index.json", &index);
        let preview = inspect_modpack(&path).unwrap();
        let _ = fs::remove_file(&path);

        assert_eq!(preview.format, ModpackFormat::Modrinth);
        assert_eq!(preview.name, "Test Fabric Pack");
        assert_eq!(preview.mc_version, "1.21.1");
        assert_eq!(preview.server_type, ServerType::Fabric);
        assert_eq!(preview.loader_version.as_deref(), Some("0.16.9"));
        assert_eq!(preview.file_count, 1);
        assert!(!preview.requires_curseforge_key);
    }

    #[test]
    fn inspect_curseforge_zip() {
        let manifest = serde_json::json!({
            "name": "Test CF Pack",
            "minecraft": {
                "version": "1.20.1",
                "modLoaders": [
                    { "id": "forge-47.3.0", "primary": true }
                ]
            },
            "files": [
                { "projectID": 12345, "fileID": 67890 },
                { "projectID": 11111, "fileID": 22222 }
            ]
        })
        .to_string();

        let path = make_temp_zip("pack.zip", "manifest.json", &manifest);
        let preview = inspect_modpack(&path).unwrap();
        let _ = fs::remove_file(&path);

        assert_eq!(preview.format, ModpackFormat::CurseForge);
        assert_eq!(preview.name, "Test CF Pack");
        assert_eq!(preview.mc_version, "1.20.1");
        assert_eq!(preview.server_type, ServerType::Forge);
        assert_eq!(preview.loader_version.as_deref(), Some("47.3.0"));
        assert_eq!(preview.file_count, 2);
        assert!(preview.requires_curseforge_key);
    }
}
