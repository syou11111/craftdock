use std::collections::HashMap;
use std::fs;

use anyhow::{Context, Result, anyhow};
use reqwest::header::{ACCEPT, HeaderMap, HeaderValue};
use serde::Deserialize;
use uuid::Uuid;

use crate::downloader::USER_AGENT;
use crate::library;
use crate::models::{
    LibraryModItem, ModEntry, ModSearchHit, ModSide, ModVersionOption, ServerType,
};
use crate::mods;
use crate::storage::{instance_dir, load_app_config, load_instance_config, validate_instance_id};

const CURSEFORGE_API_BASE: &str = "https://api.curseforge.com/v1";
const MINECRAFT_GAME_ID: &str = "432";

fn build_cf_client(api_key: &str) -> Result<reqwest::Client> {
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    let key_val = HeaderValue::from_str(api_key.trim())
        .context("CurseForge API キーの形式が不正です")?;
    headers.insert("x-api-key", key_val);

    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .default_headers(headers)
        .build()
        .context("CurseForge HTTP クライアントの初期化に失敗しました")
}

pub fn require_api_key() -> Result<String> {
    let cfg = load_app_config();
    cfg.curseforge_api_key
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("CurseForge API キーが未設定です"))
}

// --- API レスポンス型 ---

#[derive(Deserialize)]
struct CfListResponse<T> {
    data: Vec<T>,
}

#[derive(Deserialize)]
struct CfSingleResponse<T> {
    data: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfMod {
    id: u64,
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    download_count: f64,
    logo: Option<CfLogo>,
    links: Option<CfLinks>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfLogo {
    thumbnail_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfLinks {
    website_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CfHash {
    pub value: String,
    pub algo: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurseForgeFileInfo {
    pub id: u64,
    pub mod_id: u64,
    #[serde(default)]
    pub display_name: String,
    pub file_name: String,
    pub download_url: Option<String>,
    #[serde(default)]
    pub hashes: Vec<CfHash>,
    #[serde(default)]
    pub file_date: String,
    #[serde(default)]
    pub release_type: u32,
}

impl CurseForgeFileInfo {
    pub fn sha1(&self) -> Option<&str> {
        self.hashes
            .iter()
            .find(|h| h.algo == 1 && !h.value.trim().is_empty())
            .map(|h| h.value.as_str())
    }
}

pub async fn search_curseforge_mods(instance_id: &str, query: &str) -> Result<Vec<ModSearchHit>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    if cfg.server_type == ServerType::Vanilla {
        return Ok(Vec::new());
    }

    let api_key = require_api_key()?;
    let client = build_cf_client(&api_key)?;

    let class_id = if cfg.server_type == ServerType::Paper {
        "5"
    } else {
        "6"
    };

    let mut params: Vec<(&str, String)> = vec![
        ("gameId", MINECRAFT_GAME_ID.to_string()),
        ("classId", class_id.to_string()),
        ("gameVersion", cfg.mc_version.clone()),
        ("searchFilter", query.trim().to_string()),
        ("sortField", "2".to_string()),
        ("sortOrder", "desc".to_string()),
        ("pageSize", "20".to_string()),
    ];
    if let Some(loader_id) = cfg.server_type.curseforge_loader_id() {
        params.push(("modLoaderType", loader_id.to_string()));
    }

    let resp: CfListResponse<CfMod> = client
        .get(format!("{}/mods/search", CURSEFORGE_API_BASE))
        .query(&params)
        .send()
        .await
        .context("CurseForge 検索に失敗しました")?
        .error_for_status()
        .context("CurseForge API がエラーを返しました（API キーを確認してください）")?
        .json()
        .await
        .context("CurseForge 検索結果の解析に失敗しました")?;

    Ok(resp
        .data
        .into_iter()
        .map(|m| ModSearchHit {
            project_id: m.id.to_string(),
            title: m.name,
            description: m.summary,
            downloads: m.download_count.max(0.0) as u64,
            icon_url: m.logo.and_then(|l| l.thumbnail_url),
            server_side: ModSide::Unknown,
            client_side: ModSide::Unknown,
            website_url: m.links.and_then(|l| l.website_url),
        })
        .collect())
}

pub async fn list_curseforge_versions(
    instance_id: &str,
    mod_id: &str,
) -> Result<Vec<ModVersionOption>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    if cfg.server_type == ServerType::Vanilla {
        return Ok(Vec::new());
    }

    let api_key = require_api_key()?;
    let client = build_cf_client(&api_key)?;

    let mut params: Vec<(&str, String)> = vec![
        ("gameVersion", cfg.mc_version.clone()),
        ("pageSize", "50".to_string()),
    ];
    if let Some(loader_id) = cfg.server_type.curseforge_loader_id() {
        params.push(("modLoaderType", loader_id.to_string()));
    }

    let files_resp: CfListResponse<CurseForgeFileInfo> = client
        .get(format!("{}/mods/{}/files", CURSEFORGE_API_BASE, mod_id))
        .query(&params)
        .send()
        .await
        .context("CurseForge バージョン一覧の取得に失敗しました")?
        .error_for_status()?
        .json()
        .await?;

    let out = files_resp
        .data
        .into_iter()
        .filter(|f| f.file_name.to_ascii_lowercase().ends_with(".jar"))
        .map(|f| {
            let release_type = match f.release_type {
                2 => "beta",
                3 => "alpha",
                _ => "release",
            }
            .to_string();
            let version_number = if f.display_name.trim().is_empty() {
                f.file_name.clone()
            } else {
                f.display_name
            };
            ModVersionOption {
                version_id: f.id.to_string(),
                version_number,
                filename: f.file_name,
                release_type,
                date_published: if f.file_date.is_empty() {
                    None
                } else {
                    Some(f.file_date)
                },
            }
        })
        .collect();
    Ok(out)
}

pub async fn install_curseforge_mod(instance_id: &str, mod_id: &str) -> Result<Vec<ModEntry>> {
    install_curseforge_mod_version(instance_id, mod_id, None).await
}

pub async fn install_curseforge_mod_version(
    instance_id: &str,
    mod_id: &str,
    file_id: Option<u64>,
) -> Result<Vec<ModEntry>> {
    validate_instance_id(instance_id)?;
    let cfg = load_instance_config(instance_id)?;
    if cfg.server_type == ServerType::Vanilla {
        return Err(anyhow!("Vanilla では Mod / プラグインを導入できません"));
    }

    let api_key = require_api_key()?;
    let client = build_cf_client(&api_key)?;

    let mod_resp: CfSingleResponse<CfMod> = client
        .get(format!("{}/mods/{}", CURSEFORGE_API_BASE, mod_id))
        .send()
        .await
        .context("CurseForge Mod 情報の取得に失敗しました")?
        .error_for_status()?
        .json()
        .await?;

    let mut params: Vec<(&str, String)> = vec![
        ("gameVersion", cfg.mc_version.clone()),
        ("pageSize", "50".to_string()),
    ];
    if let Some(loader_id) = cfg.server_type.curseforge_loader_id() {
        params.push(("modLoaderType", loader_id.to_string()));
    }

    let files_resp: CfListResponse<CurseForgeFileInfo> = client
        .get(format!("{}/mods/{}/files", CURSEFORGE_API_BASE, mod_id))
        .query(&params)
        .send()
        .await
        .context("CurseForge ファイル一覧の取得に失敗しました")?
        .error_for_status()?
        .json()
        .await?;

    let file_info = if let Some(fid) = file_id {
        files_resp
            .data
            .iter()
            .find(|f| f.id == fid)
            .ok_or_else(|| anyhow!("指定されたファイルが見つかりません: {}", fid))?
    } else {
        files_resp
            .data
            .iter()
            .find(|f| f.file_name.to_ascii_lowercase().ends_with(".jar"))
            .or_else(|| files_resp.data.first())
            .ok_or_else(|| anyhow!("{} に対応するファイルが見つかりません", cfg.mc_version))?
    };

    let dl_url = match &file_info.download_url {
        Some(url) if !url.trim().is_empty() => url.clone(),
        _ => {
            let web_url = mod_resp
                .data
                .links
                .and_then(|l| l.website_url)
                .unwrap_or_default();
            if web_url.is_empty() {
                return Err(anyhow!(
                    "CurseForge の配布設定により自動ダウンロードできません。ブラウザから手動取得してください。"
                ));
            } else {
                return Err(anyhow!(
                    "CurseForge の配布設定により自動ダウンロードできません。手動取得: {}",
                    web_url
                ));
            }
        }
    };

    let safe_name = mods::sanitize_jar_filename(&file_info.file_name)?;
    let inst_dir = instance_dir(instance_id);
    let store = mods::mod_store_dir(&inst_dir);
    fs::create_dir_all(&store)?;
    let cache_key = format!("cf-{}-{}", mod_id, safe_name);
    let dst_path = store.join(&safe_name);
    mods::download_or_copy_cached_mod(&client, &dl_url, &cache_key, &dst_path).await?;

    let is_paper = cfg.server_type == ServerType::Paper;
    let is_client_only = !is_paper && mods::detect_client_only_jar(&dst_path);
    let project_key = format!("cf:{}", mod_id);
    let server_side = if is_client_only {
        ModSide::Unsupported
    } else {
        ModSide::Required
    };
    let client_side = if is_paper {
        ModSide::Unsupported
    } else {
        ModSide::Required
    };
    let version_number = if file_info.display_name.is_empty() {
        None
    } else {
        Some(file_info.display_name.clone())
    };
    let mut entries = mods::load_mod_entries(&inst_dir);
    entries.retain(|m| m.project_id.as_deref() != Some(project_key.as_str()) && m.filename != safe_name);
    entries.push(ModEntry {
        id: Uuid::new_v4().to_string(),
        filename: safe_name.clone(),
        title: mod_resp.data.name.clone(),
        version_number: version_number.clone(),
        project_id: Some(project_key.clone()),
        server_side,
        client_side,
        enabled: true,
        source: "curseforge".to_string(),
    });

    let _ = library::register_mod_file_in_library(
        &dst_path,
        LibraryModItem {
            id: Uuid::new_v4().to_string(),
            filename: safe_name,
            title: mod_resp.data.name,
            version_number,
            project_id: Some(project_key),
            server_side,
            client_side,
            source: "curseforge".to_string(),
            mc_version: Some(cfg.mc_version.clone()),
            server_type: Some(cfg.server_type),
            size_bytes: 0,
            storage_name: Some(cache_key),
        },
    );

    mods::save_mod_entries(&inst_dir, &entries)?;
    mods::sync_active_mods(&inst_dir, cfg.server_type, &entries)?;
    Ok(entries)
}

pub async fn fetch_files_by_ids(
    api_key: &str,
    file_ids: &[u64],
) -> Result<Vec<CurseForgeFileInfo>> {
    if file_ids.is_empty() {
        return Ok(Vec::new());
    }
    let client = build_cf_client(api_key)?;
    let mut out = Vec::new();

    for chunk in file_ids.chunks(100) {
        let body = serde_json::json!({ "fileIds": chunk });
        let resp: CfListResponse<CurseForgeFileInfo> = client
            .post(format!("{}/mods/files", CURSEFORGE_API_BASE))
            .json(&body)
            .send()
            .await
            .context("CurseForge ファイル情報の一括取得に失敗しました")?
            .error_for_status()
            .context("CurseForge API がエラーを返しました（API キーを確認してください）")?
            .json()
            .await
            .context("CurseForge ファイル情報の解析に失敗しました")?;
        out.extend(resp.data);
    }

    Ok(out)
}

pub async fn fetch_mod_urls_by_ids(
    api_key: &str,
    mod_ids: &[u64],
) -> Result<HashMap<u64, String>> {
    if mod_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let client = build_cf_client(api_key)?;
    let mut out = HashMap::new();

    let mut unique: Vec<u64> = mod_ids.to_vec();
    unique.sort_unstable();
    unique.dedup();

    for chunk in unique.chunks(100) {
        let body = serde_json::json!({ "modIds": chunk });
        let resp: CfListResponse<CfMod> = client
            .post(format!("{}/mods", CURSEFORGE_API_BASE))
            .json(&body)
            .send()
            .await
            .context("CurseForge Mod ページ情報の取得に失敗しました")?
            .error_for_status()?
            .json()
            .await?;
        for m in resp.data {
            if let Some(url) = m.links.and_then(|l| l.website_url) {
                if !url.trim().is_empty() {
                    out.insert(m.id, url);
                }
            }
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curseforge_file_info_extracts_sha1() {
        let info = CurseForgeFileInfo {
            id: 1,
            mod_id: 2,
            display_name: "Test".to_string(),
            file_name: "test.jar".to_string(),
            download_url: None,
            hashes: vec![
                CfHash {
                    value: "md5hash".to_string(),
                    algo: 2,
                },
                CfHash {
                    value: "sha1hash".to_string(),
                    algo: 1,
                },
            ],
            file_date: String::new(),
            release_type: 1,
        };
        assert_eq!(info.sha1(), Some("sha1hash"));
    }
}
