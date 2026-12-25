use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use base64::Engine;
use serde::Deserialize;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::downloader::http_client;
use crate::library;
use crate::models::{
    ClientPackResult, LibraryModItem, ModEntry, ModSearchHit, ModSide, ModVersionOption, ServerType,
};
use crate::storage::{
    exports_dir, instance_dir, load_instance_config, mod_cache_dir, validate_instance_id,
};

const MODRINTH_API_BASE: &str = "https://api.modrinth.com/v2";
const MOD_STORE_DIR: &str = "mod_store";
const MOD_MANIFEST_FILE: &str = "craftdock.mods.json";

pub fn cached_mod_path(cache_key: &str) -> PathBuf {
    let safe: String = cache_key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    mod_cache_dir().join(safe)
}

/// グローバル Mod キャッシュ (`cache/mods/`) にあれば即コピー、無ければ DL してキャッシュにも保存する。
/// キャッシュヒット時は `Ok(true)` を返す。
pub async fn download_or_copy_cached_mod(
    client: &reqwest::Client,
    url: &str,
    cache_key: &str,
    dest: &Path,
) -> Result<bool> {
    let cache_path = cached_mod_path(cache_key);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    if cache_path.is_file() {
        if fs::copy(&cache_path, dest).is_ok() {
            return Ok(true);
        }
    }

    let bytes = client
        .get(url)
        .send()
        .await
        .context("Mod ファイルのダウンロードに失敗しました")?
        .error_for_status()?
        .bytes()
        .await?;

    fs::write(dest, &bytes).context("Mod ファイルの保存に失敗しました")?;
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&cache_path, &bytes);
    Ok(false)
}

const CLIENT_ONLY_KEYWORDS: &[&str] = &[
    "oculus",
    "mekalus",
    "embeddium",
    "rubidium",
    "sodium",
    "iris",
    "entityculling",
    "notenoughanimations",
    "fancymenu",
    "drippyloadingscreen",
    "immediatelyfast",
    "subtleeffects",
    "betterf3",
    "chat_heads",
    "3dskinlayers",
    "waveycapes",
    "firstperson",
];

fn text_matches_client_only_toml(text: &str) -> bool {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.starts_with("clientsideonly=true") {
            return true;
        }
        if let Some((key, val)) = lower.split_once('=') {
            let k = key.trim();
            if k == "modid" {
                let v = val.trim().trim_matches('"').trim_matches('\'');
                if CLIENT_ONLY_KEYWORDS.iter().any(|kw| v == *kw || v.contains(kw)) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn detect_client_only_jar(jar_path: &Path) -> bool {
    let fname = jar_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if CLIENT_ONLY_KEYWORDS.iter().any(|kw| fname.contains(kw)) {
        return true;
    }

    if let Ok(file) = File::open(jar_path) {
        if let Ok(mut archive) = ZipArchive::new(file) {
            if let Ok(mut entry) = archive.by_name("fabric.mod.json") {
                let mut text = String::new();
                if entry.read_to_string(&mut text).is_ok() {
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                        if json.get("environment").and_then(|v| v.as_str()) == Some("client") {
                            return true;
                        }
                    }
                }
            }
            if let Ok(mut entry) = archive.by_name("quilt.mod.json") {
                let mut text = String::new();
                if entry.read_to_string(&mut text).is_ok() {
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                        if json
                            .get("minecraft")
                            .and_then(|m| m.get("environment"))
                            .and_then(|v| v.as_str())
                            == Some("client")
                        {
                            return true;
                        }
                    }
                }
            }
            for toml_name in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
                if let Ok(mut entry) = archive.by_name(toml_name) {
                    let mut text = String::new();
                    if entry.read_to_string(&mut text).is_ok()
                        && text_matches_client_only_toml(&text)
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub fn runtime_mods_dir(inst_dir: &Path, server_type: ServerType) -> Option<PathBuf> {
    match server_type {
        ServerType::Vanilla | ServerType::Bedrock => None,
        ServerType::Paper => Some(inst_dir.join("plugins")),
        ServerType::Fabric | ServerType::Forge | ServerType::NeoForge => Some(inst_dir.join("mods")),
    }
}

pub async fn install_geyser_and_floodgate(instance_id: &str) -> Result<Vec<ModEntry>> {
    validate_instance_id(instance_id)?;
    let mut cfg = load_instance_config(instance_id)?;
    if cfg.server_type != ServerType::Paper {
        return Err(anyhow!("GeyserMC + Floodgate は Paper サーバー向けです"));
    }

    let client = http_client()?;
    let inst_dir = instance_dir(instance_id);
    let store = mod_store_dir(&inst_dir);
    fs::create_dir_all(&store)?;

    let targets = [
        (
            "geyser-spigot",
            "Geyser-Spigot.jar",
            "Geyser (統合版クロスプレイ)",
            "https://download.geysermc.org/v2/projects/geyser/versions/latest/builds/latest/downloads/spigot",
        ),
        (
            "floodgate-spigot",
            "floodgate-spigot.jar",
            "Floodgate",
            "https://download.geysermc.org/v2/projects/floodgate/versions/latest/builds/latest/downloads/spigot",
        ),
    ];

    let mut entries = load_mod_entries(&inst_dir);
    for (proj_id, filename, title, url) in targets {
        let dst_path = store.join(filename);
        let cache_key = format!("geyser-{}", filename);
        download_or_copy_cached_mod(&client, url, &cache_key, &dst_path).await?;
        entries.retain(|m| m.project_id.as_deref() != Some(proj_id) && m.filename != filename);
        entries.push(ModEntry {
            id: Uuid::new_v4().to_string(),
            filename: filename.to_string(),
            title: title.to_string(),
            version_number: Some("latest".to_string()),
            project_id: Some(proj_id.to_string()),
            server_side: ModSide::Required,
            client_side: ModSide::Unsupported,
            enabled: true,
            source: "geyser".to_string(),
        });
        let _ = library::register_mod_file_in_library(
            &dst_path,
            LibraryModItem {
                id: Uuid::new_v4().to_string(),
                filename: filename.to_string(),
                title: title.to_string(),
                version_number: Some("latest".to_string()),
                project_id: Some(proj_id.to_string()),
                server_side: ModSide::Required,
                client_side: ModSide::Unsupported,
                source: "geyser".to_string(),
                mc_version: Some(cfg.mc_version.clone()),
                server_type: Some(cfg.server_type),
                size_bytes: 0,
                storage_name: Some(cache_key),
            },
        );
    }

    save_mod_entries(&inst_dir, &entries)?;
    sync_active_mods(&inst_dir, cfg.server_type, &entries)?;

    cfg.geyser_enabled = true;
    let _ = crate::storage::save_instance_config(&cfg);
    Ok(entries)
}

pub fn mod_store_dir(inst_dir: &Path) -> PathBuf {
    inst_dir.join(MOD_STORE_DIR)
}

fn manifest_path(inst_dir: &Path) -> PathBuf {
    inst_dir.join(MOD_MANIFEST_FILE)
}

pub(crate) fn sanitize_jar_filename(name: &str) -> Result<String> {
    let base = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if base.is_empty()
        || base.contains('/')
        || base.contains('\\')
        || base.contains("..")
        || !base.to_ascii_lowercase().ends_with(".jar")
    {
        return Err(anyhow!("不正な .jar ファイル名です: {}", name));
    }
    Ok(base)
}

fn sanitize_export_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "craftdock".to_string()
    } else {
        cleaned.trim_matches('_').to_string()
    }
}

pub fn load_mod_entries(inst_dir: &Path) -> Vec<ModEntry> {
    let path = manifest_path(inst_dir);
    if !path.is_file() {
        return Vec::new();
    }
    fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_mod_entries(inst_dir: &Path, entries: &[ModEntry]) -> Result<()> {
    fs::create_dir_all(inst_dir)?;
    let json = serde_json::to_string_pretty(entries)?;
    fs::write(manifest_path(inst_dir), json).context("Mod 一覧の保存に失敗しました")?;
    Ok(())
}

/// mod_store/ から実行フォルダ (mods/ or plugins/) へサーバー互換かつ有効な Mod だけ同期する。
/// クライアント専用 (server_side == Unsupported) や無効化中の Mod は実行フォルダから除外する。
pub fn sync_active_mods(
    inst_dir: &Path,
    server_type: ServerType,
    entries: &[ModEntry],
) -> Result<()> {
    let Some(target_dir) = runtime_mods_dir(inst_dir, server_type) else {
        return Ok(());
    };
    let store = mod_store_dir(inst_dir);
    fs::create_dir_all(&store)?;
    fs::create_dir_all(&target_dir)?;

    let mut active_files = std::collections::HashSet::new();
    for entry in entries {
        if entry.enabled && entry.server_side != ModSide::Unsupported {
            let src = store.join(&entry.filename);
            let dst = target_dir.join(&entry.filename);
            if src.is_file() {
                if !dst.is_file() {
                    fs::copy(&src, &dst)
                        .with_context(|| format!("{} の配置に失敗しました", entry.filename))?;
                }
                active_files.insert(entry.filename.clone());
            }
        }
    }

    // マニフェスト管理下で無効 or クライアント専用になった JAR を実行フォルダから削除
    for entry in entries {
        if !active_files.contains(&entry.filename) {
            let dst = target_dir.join(&entry.filename);
            if dst.is_file() {
                let _ = fs::remove_file(&dst);
            }
        }
    }

    Ok(())
}

pub fn sync_active_mods_for_instance(instance_id: &str) -> Result<()> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    let inst_dir = instance_dir(instance_id);
    let entries = load_mod_entries(&inst_dir);
    if entries.is_empty() {
        return Ok(());
    }
    sync_active_mods(&inst_dir, cfg.server_type, &entries)
}

pub fn list_mods(instance_id: &str) -> Result<Vec<ModEntry>> {
    validate_instance_id(instance_id)?;
    let inst_dir = instance_dir(instance_id);
    Ok(load_mod_entries(&inst_dir))
}

pub fn toggle_mod(instance_id: &str, mod_id: &str, enabled: bool) -> Result<Vec<ModEntry>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    let inst_dir = instance_dir(instance_id);
    let mut entries = load_mod_entries(&inst_dir);

    let item = entries
        .iter_mut()
        .find(|m| m.id == mod_id)
        .ok_or_else(|| anyhow!("Mod が見つかりません"))?;
    item.enabled = enabled;

    save_mod_entries(&inst_dir, &entries)?;
    sync_active_mods(&inst_dir, cfg.server_type, &entries)?;
    Ok(entries)
}

pub fn update_mod_sides(
    instance_id: &str,
    mod_id: &str,
    server_side: ModSide,
    client_side: ModSide,
) -> Result<Vec<ModEntry>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    let inst_dir = instance_dir(instance_id);
    let mut entries = load_mod_entries(&inst_dir);

    let item = entries
        .iter_mut()
        .find(|m| m.id == mod_id)
        .ok_or_else(|| anyhow!("Mod が見つかりません"))?;
    item.server_side = server_side;
    item.client_side = client_side;

    save_mod_entries(&inst_dir, &entries)?;
    sync_active_mods(&inst_dir, cfg.server_type, &entries)?;
    Ok(entries)
}

pub fn remove_mod(instance_id: &str, mod_id: &str) -> Result<Vec<ModEntry>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    let inst_dir = instance_dir(instance_id);
    let mut entries = load_mod_entries(&inst_dir);

    if let Some(pos) = entries.iter().position(|m| m.id == mod_id) {
        let removed = entries.remove(pos);
        let store_path = mod_store_dir(&inst_dir).join(&removed.filename);
        if store_path.is_file() {
            let _ = fs::remove_file(store_path);
        }
        if let Some(runtime_dir) = runtime_mods_dir(&inst_dir, cfg.server_type) {
            let rt_path = runtime_dir.join(&removed.filename);
            if rt_path.is_file() {
                let _ = fs::remove_file(rt_path);
            }
        }
        save_mod_entries(&inst_dir, &entries)?;
    }

    Ok(entries)
}

pub fn add_local_mod(
    instance_id: &str,
    filename: &str,
    data_base64: &str,
    server_side: ModSide,
    client_side: ModSide,
) -> Result<Vec<ModEntry>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    if cfg.server_type == ServerType::Vanilla {
        return Err(anyhow!("Vanilla では Mod / プラグインを追加できません"));
    }

    let safe_name = sanitize_jar_filename(filename)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data_base64)
        .context("ファイルデータのデコードに失敗しました")?;

    let inst_dir = instance_dir(instance_id);
    let store = mod_store_dir(&inst_dir);
    fs::create_dir_all(&store)?;
    let dst_path = store.join(&safe_name);
    fs::write(&dst_path, &bytes).context("ファイルの保存に失敗しました")?;

    let mut entries = load_mod_entries(&inst_dir);
    entries.retain(|m| m.filename != safe_name);
    let title = safe_name
        .strip_suffix(".jar")
        .unwrap_or(&safe_name)
        .to_string();

    entries.push(ModEntry {
        id: Uuid::new_v4().to_string(),
        filename: safe_name.clone(),
        title: title.clone(),
        version_number: None,
        project_id: None,
        server_side,
        client_side,
        enabled: true,
        source: "local".to_string(),
    });

    let _ = library::register_mod_file_in_library(
        &dst_path,
        LibraryModItem {
            id: Uuid::new_v4().to_string(),
            filename: safe_name.clone(),
            title,
            version_number: None,
            project_id: None,
            server_side,
            client_side,
            source: "local".to_string(),
            mc_version: Some(cfg.mc_version.clone()),
            server_type: Some(cfg.server_type),
            size_bytes: bytes.len() as u64,
            storage_name: Some(safe_name),
        },
    );

    save_mod_entries(&inst_dir, &entries)?;
    sync_active_mods(&inst_dir, cfg.server_type, &entries)?;
    Ok(entries)
}

pub fn copy_mods_from_instance(
    target_id: &str,
    source_id: &str,
    mod_ids: &[String],
) -> Result<Vec<ModEntry>> {
    validate_instance_id(target_id)?;
    validate_instance_id(source_id)?;
    if target_id == source_id {
        return Err(anyhow!("同じサーバーからはコピーできません"));
    }
    let target_cfg = load_instance_config(target_id)?;
    if target_cfg.server_type == ServerType::Vanilla {
        return Err(anyhow!("Vanilla には Mod / プラグインをコピーできません"));
    }
    let src_dir = instance_dir(source_id);
    let dst_dir = instance_dir(target_id);
    copy_mods_between_dirs(&src_dir, &dst_dir, target_cfg.server_type, mod_ids)
}

pub fn copy_mods_between_dirs(
    src_dir: &Path,
    dst_dir: &Path,
    target_server_type: ServerType,
    mod_ids: &[String],
) -> Result<Vec<ModEntry>> {
    let id_set: std::collections::HashSet<&str> = mod_ids.iter().map(|s| s.as_str()).collect();
    if id_set.is_empty() {
        return Ok(load_mod_entries(dst_dir));
    }

    let src_store = mod_store_dir(src_dir);
    let dst_store = mod_store_dir(dst_dir);
    fs::create_dir_all(&dst_store)?;

    let src_entries = load_mod_entries(src_dir);
    let mut dst_entries = load_mod_entries(dst_dir);

    for src in src_entries {
        if !id_set.contains(src.id.as_str()) {
            continue;
        }
        let src_file = src_store.join(&src.filename);
        if !src_file.is_file() {
            continue;
        }
        fs::copy(&src_file, dst_store.join(&src.filename))
            .with_context(|| format!("{} のコピーに失敗しました", src.filename))?;

        dst_entries.retain(|m| m.filename != src.filename);
        dst_entries.push(ModEntry {
            id: Uuid::new_v4().to_string(),
            ..src
        });
    }

    save_mod_entries(dst_dir, &dst_entries)?;
    sync_active_mods(dst_dir, target_server_type, &dst_entries)?;
    Ok(dst_entries)
}

#[derive(Deserialize)]
struct ModrinthSearchResponse {
    hits: Vec<ModrinthSearchHitRaw>,
}

#[derive(Deserialize)]
struct ModrinthSearchHitRaw {
    project_id: String,
    title: String,
    description: String,
    downloads: u64,
    icon_url: Option<String>,
    client_side: String,
    server_side: String,
}

#[derive(Deserialize)]
struct ModrinthProject {
    title: String,
    client_side: String,
    server_side: String,
}

#[derive(Deserialize)]
struct ModrinthVersion {
    #[serde(default)]
    id: String,
    version_number: String,
    #[serde(default)]
    version_type: String,
    #[serde(default)]
    date_published: Option<String>,
    files: Vec<ModrinthFile>,
}

#[derive(Deserialize)]
struct ModrinthFile {
    url: String,
    filename: String,
    primary: bool,
    #[serde(default)]
    hashes: Option<ModrinthFileHashes>,
}

#[derive(Deserialize)]
struct ModrinthFileHashes {
    #[serde(default)]
    sha1: Option<String>,
}

#[derive(Deserialize)]
struct ModrinthVersionLookup {
    files: Vec<ModrinthFile>,
}

pub async fn lookup_modrinth_urls_by_sha1(
    hashes: &[String],
) -> Result<std::collections::HashMap<String, String>> {
    let mut out = std::collections::HashMap::new();
    let unique: Vec<String> = {
        let mut set = std::collections::BTreeSet::new();
        for h in hashes {
            let low = h.trim().to_ascii_lowercase();
            if !low.is_empty() {
                set.insert(low);
            }
        }
        set.into_iter().collect()
    };
    if unique.is_empty() {
        return Ok(out);
    }

    let client = http_client()?;
    for chunk in unique.chunks(100) {
        let body = serde_json::json!({
            "hashes": chunk,
            "algorithm": "sha1"
        });
        let resp: std::collections::HashMap<String, ModrinthVersionLookup> = client
            .post(format!("{}/version_files", MODRINTH_API_BASE))
            .json(&body)
            .send()
            .await
            .context("Modrinth ハッシュ照合に失敗しました")?
            .error_for_status()?
            .json()
            .await?;

        for (hash, ver) in resp {
            let hash_low = hash.to_ascii_lowercase();
            let chosen = ver
                .files
                .iter()
                .find(|f| {
                    f.hashes
                        .as_ref()
                        .and_then(|hs| hs.sha1.as_deref())
                        .map(|s| s.eq_ignore_ascii_case(&hash_low))
                        .unwrap_or(false)
                })
                .or_else(|| ver.files.iter().find(|f| f.primary))
                .or_else(|| ver.files.first());

            if let Some(f) = chosen {
                if f.filename.to_ascii_lowercase().ends_with(".jar") {
                    out.insert(hash_low, f.url.clone());
                }
            }
        }
    }

    Ok(out)
}

pub async fn search_mods(instance_id: &str, query: &str) -> Result<Vec<ModSearchHit>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    let (Some(loader), Some(project_type)) = (
        cfg.server_type.modrinth_loader(),
        cfg.server_type.modrinth_project_type(),
    ) else {
        return Ok(Vec::new());
    };

    let facets = serde_json::json!([
        [format!("project_type:{}", project_type)],
        [format!("categories:{}", loader)],
        [format!("versions:{}", cfg.mc_version)]
    ])
    .to_string();

    let client = http_client()?;
    let resp: ModrinthSearchResponse = client
        .get(format!("{}/search", MODRINTH_API_BASE))
        .query(&[
            ("query", query.trim()),
            ("limit", "20"),
            ("facets", facets.as_str()),
        ])
        .send()
        .await
        .context("Modrinth 検索に失敗しました")?
        .error_for_status()?
        .json()
        .await
        .context("Modrinth 検索結果の解析に失敗しました")?;

    Ok(resp
        .hits
        .into_iter()
        .map(|h| ModSearchHit {
            project_id: h.project_id,
            title: h.title,
            description: h.description,
            downloads: h.downloads,
            icon_url: h.icon_url,
            server_side: ModSide::from_modrinth(&h.server_side),
            client_side: ModSide::from_modrinth(&h.client_side),
            website_url: None,
        })
        .collect())
}

pub async fn list_modrinth_versions(
    instance_id: &str,
    project_id: &str,
) -> Result<Vec<ModVersionOption>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    let Some(loader) = cfg.server_type.modrinth_loader() else {
        return Ok(Vec::new());
    };

    let client = http_client()?;
    let loaders_param = serde_json::json!([loader]).to_string();
    let versions_param = serde_json::json!([cfg.mc_version]).to_string();
    let versions: Vec<ModrinthVersion> = client
        .get(format!(
            "{}/project/{}/version",
            MODRINTH_API_BASE, project_id
        ))
        .query(&[
            ("loaders", loaders_param.as_str()),
            ("game_versions", versions_param.as_str()),
        ])
        .send()
        .await
        .context("Mod バージョン一覧の取得に失敗しました")?
        .error_for_status()?
        .json()
        .await?;

    let mut out = Vec::new();
    for v in versions {
        let file = v
            .files
            .iter()
            .find(|f| f.primary && f.filename.to_ascii_lowercase().ends_with(".jar"))
            .or_else(|| {
                v.files
                    .iter()
                    .find(|f| f.filename.to_ascii_lowercase().ends_with(".jar"))
            });
        if let Some(f) = file {
            out.push(ModVersionOption {
                version_id: v.id,
                version_number: v.version_number,
                filename: f.filename.clone(),
                release_type: if v.version_type.is_empty() {
                    "release".to_string()
                } else {
                    v.version_type
                },
                date_published: v.date_published,
            });
        }
    }
    Ok(out)
}

pub async fn install_modrinth_mod(instance_id: &str, project_id: &str) -> Result<Vec<ModEntry>> {
    install_modrinth_mod_version(instance_id, project_id, None).await
}

pub async fn install_modrinth_mod_version(
    instance_id: &str,
    project_id: &str,
    version_id: Option<&str>,
) -> Result<Vec<ModEntry>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    let Some(loader) = cfg.server_type.modrinth_loader() else {
        return Err(anyhow!("Vanilla では Mod / プラグインを導入できません"));
    };

    let client = http_client()?;
    let project: ModrinthProject = client
        .get(format!("{}/project/{}", MODRINTH_API_BASE, project_id))
        .send()
        .await
        .context("Mod 情報の取得に失敗しました")?
        .error_for_status()?
        .json()
        .await?;

    let loaders_param = serde_json::json!([loader]).to_string();
    let versions_param = serde_json::json!([cfg.mc_version]).to_string();
    let versions: Vec<ModrinthVersion> = client
        .get(format!(
            "{}/project/{}/version",
            MODRINTH_API_BASE, project_id
        ))
        .query(&[
            ("loaders", loaders_param.as_str()),
            ("game_versions", versions_param.as_str()),
        ])
        .send()
        .await
        .context("Mod バージョン情報の取得に失敗しました")?
        .error_for_status()?
        .json()
        .await?;

    let selected = if let Some(vid) = version_id.filter(|s| !s.trim().is_empty()) {
        versions
            .iter()
            .find(|v| v.id == vid)
            .ok_or_else(|| anyhow!("指定されたバージョンが見つかりません: {}", vid))?
    } else {
        versions
            .first()
            .ok_or_else(|| anyhow!("{} に対応するバージョンが見つかりません", cfg.mc_version))?
    };

    let file = selected
        .files
        .iter()
        .find(|f| f.primary && f.filename.to_ascii_lowercase().ends_with(".jar"))
        .or_else(|| {
            selected
                .files
                .iter()
                .find(|f| f.filename.to_ascii_lowercase().ends_with(".jar"))
        })
        .ok_or_else(|| anyhow!("対応する .jar ファイルが見つかりません"))?;

    let safe_name = sanitize_jar_filename(&file.filename)?;
    let inst_dir = instance_dir(instance_id);
    let store = mod_store_dir(&inst_dir);
    fs::create_dir_all(&store)?;
    let cache_key = format!("mr-{}-{}", project_id, safe_name);
    let dst_path = store.join(&safe_name);
    download_or_copy_cached_mod(&client, &file.url, &cache_key, &dst_path).await?;

    let server_side = ModSide::from_modrinth(&project.server_side);
    let client_side = ModSide::from_modrinth(&project.client_side);

    let mut entries = load_mod_entries(&inst_dir);
    entries.retain(|m| m.project_id.as_deref() != Some(project_id) && m.filename != safe_name);
    entries.push(ModEntry {
        id: Uuid::new_v4().to_string(),
        filename: safe_name.clone(),
        title: project.title.clone(),
        version_number: Some(selected.version_number.clone()),
        project_id: Some(project_id.to_string()),
        server_side,
        client_side,
        enabled: true,
        source: "modrinth".to_string(),
    });

    let _ = library::register_mod_file_in_library(
        &dst_path,
        LibraryModItem {
            id: Uuid::new_v4().to_string(),
            filename: safe_name,
            title: project.title,
            version_number: Some(selected.version_number.clone()),
            project_id: Some(project_id.to_string()),
            server_side,
            client_side,
            source: "modrinth".to_string(),
            mc_version: Some(cfg.mc_version.clone()),
            server_type: Some(cfg.server_type),
            size_bytes: 0,
            storage_name: Some(cache_key),
        },
    );

    save_mod_entries(&inst_dir, &entries)?;
    sync_active_mods(&inst_dir, cfg.server_type, &entries)?;
    Ok(entries)
}

pub fn export_client_mod_pack(instance_id: &str) -> Result<ClientPackResult> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    let inst_dir = instance_dir(instance_id);
    let store = mod_store_dir(&inst_dir);
    let entries = load_mod_entries(&inst_dir);

    let client_mods: Vec<&ModEntry> = entries
        .iter()
        .filter(|m| m.enabled && m.client_side != ModSide::Unsupported)
        .filter(|m| store.join(&m.filename).is_file())
        .collect();

    if client_mods.is_empty() {
        return Err(anyhow!("共有対象のクライアント Mod がありません"));
    }

    let out_dir = exports_dir();
    fs::create_dir_all(&out_dir)?;
    let zip_name = format!("{}-client-mods.zip", sanitize_export_name(&cfg.name));
    let zip_path = out_dir.join(zip_name);

    let file = File::create(&zip_path).context("共有 ZIP の作成に失敗しました")?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for m in &client_mods {
        let src_path = store.join(&m.filename);
        zip.start_file(format!("mods/{}", m.filename), options)?;
        let mut src = File::open(&src_path)?;
        std::io::copy(&mut src, &mut zip)?;
    }

    let mut readme = format!(
        "CraftDock Client Mod Pack\nサーバー: {}\nバージョン: {}\nローダー: {}\n\nMod 一覧 ({}):\n",
        cfg.name,
        cfg.mc_version,
        cfg.server_type.display_name(),
        client_mods.len()
    );
    for m in &client_mods {
        readme.push_str(&format!("- {} ({})\n", m.title, m.filename));
    }
    readme.push_str("\nmods/ 内のファイルを .minecraft/mods/ に配置してください。\n");

    zip.start_file("README.txt", options)?;
    zip.write_all(readme.as_bytes())?;
    zip.finish()?;

    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", zip_path.display()))
            .spawn();
    }

    Ok(ClientPackResult {
        zip_path: zip_path.to_string_lossy().to_string(),
        mod_count: client_mods.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_active_mods_excludes_client_only_and_disabled() {
        let root = std::env::temp_dir().join(format!("craftdock-mods-test-{}", Uuid::new_v4()));
        let store = mod_store_dir(&root);
        fs::create_dir_all(&store).unwrap();
        fs::write(store.join("both.jar"), b"both").unwrap();
        fs::write(store.join("client.jar"), b"client").unwrap();
        fs::write(store.join("disabled.jar"), b"disabled").unwrap();

        let entries = vec![
            ModEntry {
                id: "1".to_string(),
                filename: "both.jar".to_string(),
                title: "Both".to_string(),
                version_number: None,
                project_id: None,
                server_side: ModSide::Required,
                client_side: ModSide::Required,
                enabled: true,
                source: "local".to_string(),
            },
            ModEntry {
                id: "2".to_string(),
                filename: "client.jar".to_string(),
                title: "Client Only".to_string(),
                version_number: None,
                project_id: None,
                server_side: ModSide::Unsupported,
                client_side: ModSide::Required,
                enabled: true,
                source: "local".to_string(),
            },
            ModEntry {
                id: "3".to_string(),
                filename: "disabled.jar".to_string(),
                title: "Disabled".to_string(),
                version_number: None,
                project_id: None,
                server_side: ModSide::Required,
                client_side: ModSide::Required,
                enabled: false,
                source: "local".to_string(),
            },
        ];

        // 事前に古いファイルが mods/ にあった場合も削除されること
        let mods_dir = root.join("mods");
        fs::create_dir_all(&mods_dir).unwrap();
        fs::write(mods_dir.join("client.jar"), b"old").unwrap();

        sync_active_mods(&root, ServerType::Fabric, &entries).unwrap();

        assert!(mods_dir.join("both.jar").is_file());
        assert!(!mods_dir.join("client.jar").exists());
        assert!(!mods_dir.join("disabled.jar").exists());
        // mod_store にはすべて残る
        assert!(store.join("both.jar").is_file());
        assert!(store.join("client.jar").is_file());
        assert!(store.join("disabled.jar").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_mods_between_instances() {
        let root = std::env::temp_dir().join(format!("craftdock-modcopy-test-{}", Uuid::new_v4()));
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(mod_store_dir(&src_dir)).unwrap();
        fs::write(mod_store_dir(&src_dir).join("a.jar"), b"mod-a").unwrap();
        fs::write(mod_store_dir(&src_dir).join("b.jar"), b"mod-b").unwrap();

        let src_entries = vec![
            ModEntry {
                id: "id-a".to_string(),
                filename: "a.jar".to_string(),
                title: "Mod A".to_string(),
                version_number: Some("1.0".to_string()),
                project_id: Some("proj-a".to_string()),
                server_side: ModSide::Required,
                client_side: ModSide::Required,
                enabled: true,
                source: "modrinth".to_string(),
            },
            ModEntry {
                id: "id-b".to_string(),
                filename: "b.jar".to_string(),
                title: "Mod B".to_string(),
                version_number: None,
                project_id: None,
                server_side: ModSide::Unsupported,
                client_side: ModSide::Required,
                enabled: true,
                source: "local".to_string(),
            },
        ];
        save_mod_entries(&src_dir, &src_entries).unwrap();

        let result = copy_mods_between_dirs(
            &src_dir,
            &dst_dir,
            ServerType::Fabric,
            &["id-a".to_string(), "id-b".to_string()],
        )
        .unwrap();

        assert_eq!(result.len(), 2);
        assert!(mod_store_dir(&dst_dir).join("a.jar").is_file());
        assert!(mod_store_dir(&dst_dir).join("b.jar").is_file());
        // サーバー互換の a.jar だけ mods/ に入り、クライアント専用の b.jar は除外される
        assert!(dst_dir.join("mods/a.jar").is_file());
        assert!(!dst_dir.join("mods/b.jar").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cached_mod_path_sanitizes_key() {
        let p = cached_mod_path("mr-abc/def:1.0?.jar");
        let name = p.file_name().unwrap().to_str().unwrap();
        assert_eq!(name, "mr-abc_def_1.0_.jar");
    }

    #[test]
    fn detect_client_only_jar_by_filename_and_fabric_json() {
        let root = std::env::temp_dir().join(format!("craftdock-clientdet-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();

        let oculus_jar = root.join("mekalus-mc1.20.1-1.8.0.1.jar");
        fs::write(&oculus_jar, b"dummy").unwrap();
        assert!(detect_client_only_jar(&oculus_jar));

        let fabric_client_jar = root.join("my-custom-hud-1.0.jar");
        {
            let f = File::create(&fabric_client_jar).unwrap();
            let mut zip = ZipWriter::new(f);
            zip.start_file("fabric.mod.json", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"{"id":"hud","environment":"client"}"#)
                .unwrap();
            zip.finish().unwrap();
        }
        assert!(detect_client_only_jar(&fabric_client_jar));

        let normal_jar = root.join("create-1.20.1.jar");
        fs::write(&normal_jar, b"dummy").unwrap();
        assert!(!detect_client_only_jar(&normal_jar));

        let toml_client_jar = root.join("mystery-render-1.0.jar");
        {
            let f = File::create(&toml_client_jar).unwrap();
            let mut zip = ZipWriter::new(f);
            zip.start_file("META-INF/mods.toml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"mystery\"\nclientSideOnly = true\n")
                .unwrap();
            zip.finish().unwrap();
        }
        assert!(detect_client_only_jar(&toml_client_jar));

        let quilt_client_jar = root.join("quilt-hud-1.0.jar");
        {
            let f = File::create(&quilt_client_jar).unwrap();
            let mut zip = ZipWriter::new(f);
            zip.start_file("quilt.mod.json", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"{"minecraft":{"environment":"client"}}"#)
                .unwrap();
            zip.finish().unwrap();
        }
        assert!(detect_client_only_jar(&quilt_client_jar));

        let _ = fs::remove_dir_all(&root);
    }
}
