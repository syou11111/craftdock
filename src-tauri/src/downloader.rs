use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, Result, anyhow};
use futures_util::StreamExt;
use serde::Deserialize;
use sha1::{Digest as Sha1Digest, Sha1};
use sha2::Sha256;
use tauri::{AppHandle, Emitter};
use tokio::process::Command;
use walkdir::WalkDir;
use zip::ZipArchive;

use crate::models::{ServerType, SetupProgressEvent, VersionItem};
use crate::storage::{
    SERVER_JAR_FILE, copy_dir_recursive, java_runtime_dir, loader_cache_dir, server_cache_dir,
};

pub const USER_AGENT: &str = "CraftDock/0.1.0 (https://github.com/craftdock/craftdock)";
const MOJANG_MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const PAPER_API_BASE: &str = "https://fill.papermc.io/v3/projects/paper";
const FABRIC_META_BASE: &str = "https://meta.fabricmc.net/v2";
const NEOFORGE_VERSIONS_URL: &str =
    "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge";
const NEOFORGE_MAVEN_BASE: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";
const FORGE_PROMOTIONS_URL: &str =
    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
const FORGE_MAVEN_BASE: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
const BEDROCK_DOWNLOAD_LINKS_URL: &str =
    "https://net-secondary.web.minecraft-services.net/api/v1.0/download/links";

pub fn parse_mc_version_tuple(version: &str) -> (u32, u32, u32) {
    let mut parts = version.split('.');
    let major: u32 = parts
        .next()
        .map(|s| s.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("0"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let minor: u32 = parts
        .next()
        .map(|s| s.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("0"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let patch: u32 = parts
        .next()
        .map(|s| s.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("0"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (major, minor, patch)
}

pub fn required_java_for_mc(version: &str) -> u8 {
    let (major, minor, patch) = parse_mc_version_tuple(version);

    if major >= 26 {
        25
    } else if major == 1 && (minor > 20 || (minor == 20 && patch >= 5)) {
        21
    } else if major == 1 && minor >= 17 {
        17
    } else {
        8
    }
}

pub fn neoforge_to_mc_version(nf: &str) -> Option<String> {
    let base = nf.split('-').next()?;
    let nums: Vec<u32> = base
        .split('.')
        .map(|p| p.parse::<u32>().ok())
        .collect::<Option<Vec<_>>>()?;

    if nums.len() >= 4 && nums[0] >= 26 {
        if nums[2] == 0 {
            Some(format!("{}.{}", nums[0], nums[1]))
        } else {
            Some(format!("{}.{}.{}", nums[0], nums[1], nums[2]))
        }
    } else if nums.len() >= 3 && (20..=25).contains(&nums[0]) {
        if nums[1] == 0 {
            Some(format!("1.{}", nums[0]))
        } else {
            Some(format!("1.{}.{}", nums[0], nums[1]))
        }
    } else {
        None
    }
}

pub fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .context("HTTP クライアントの初期化に失敗しました")
}

fn emit_progress(app: Option<&AppHandle>, stage: &str, message: &str, percent: u8) {
    if let Some(handle) = app {
        let _ = handle.emit(
            "setup-progress",
            SetupProgressEvent {
                stage: stage.to_string(),
                message: message.to_string(),
                percent,
            },
        );
    }
}

async fn download_file_with_progress(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    app: Option<&AppHandle>,
    stage: &str,
    label: &str,
    base_pct: u8,
    span_pct: u8,
) -> Result<(String, String)> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }

    let response = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("ダウンロードリクエストに失敗しました: {}", url))?
        .error_for_status()
        .with_context(|| format!("サーバーからエラー応答が返りました: {}", url))?;

    let total_size = response.content_length().unwrap_or(0);
    let tmp_path = dest.with_extension("download.tmp");
    let mut file = File::create(&tmp_path)
        .with_context(|| format!("一時ファイル作成失敗: {}", tmp_path.display()))?;

    let mut sha1_hasher = Sha1::new();
    let mut sha256_hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_reported_pct: u8 = 255;

    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.context("ダウンロード中に通信エラーが発生しました")?;
        file.write_all(&bytes)?;
        sha1_hasher.update(&bytes);
        sha256_hasher.update(&bytes);
        downloaded += bytes.len() as u64;

        if total_size > 0 {
            let ratio = (downloaded as f64 / total_size as f64).min(1.0);
            let pct = base_pct + (ratio * span_pct as f64) as u8;
            if pct != last_reported_pct {
                last_reported_pct = pct;
                let mb_done = downloaded as f64 / (1024.0 * 1024.0);
                let mb_total = total_size as f64 / (1024.0 * 1024.0);
                emit_progress(
                    app,
                    stage,
                    &format!("{} ({:.1} / {:.1} MB)", label, mb_done, mb_total),
                    pct,
                );
            }
        }
    }

    file.flush()?;
    drop(file);

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp_path, dest).context("ダウンロードファイルの配置に失敗しました")?;

    let sha1_hex = hex::encode(sha1_hasher.finalize());
    let sha256_hex = hex::encode(sha256_hasher.finalize());
    Ok((sha1_hex, sha256_hex))
}

fn server_cache_key(server_type: ServerType, mc_version: &str, suffix: &str) -> PathBuf {
    let type_name = match server_type {
        ServerType::Vanilla => "vanilla",
        ServerType::Paper => "paper",
        ServerType::Fabric => "fabric",
        ServerType::Forge => "forge",
        ServerType::NeoForge => "neoforge",
        ServerType::Bedrock => "bedrock",
    };
    server_cache_dir().join(format!("{}-{}{}", type_name, mc_version, suffix))
}

#[derive(Deserialize)]
struct BedrockLinksResponse {
    result: BedrockLinksResult,
}

#[derive(Deserialize)]
struct BedrockLinksResult {
    links: Vec<BedrockLinkItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BedrockLinkItem {
    download_type: String,
    download_url: String,
}

pub fn extract_bedrock_version_from_url(url: &str) -> Option<String> {
    let filename = url.rsplit('/').next()?;
    let stripped = filename
        .strip_prefix("bedrock-server-")?
        .strip_suffix(".zip")?;
    if stripped.is_empty() {
        None
    } else {
        Some(stripped.to_string())
    }
}

async fn fetch_bedrock_windows_link(client: &reqwest::Client) -> Result<(String, String)> {
    let resp: BedrockLinksResponse = client
        .get(BEDROCK_DOWNLOAD_LINKS_URL)
        .send()
        .await
        .context("Bedrock サーバー情報の取得に失敗しました")?
        .error_for_status()?
        .json()
        .await
        .context("Bedrock サーバー情報の解析に失敗しました")?;
    let item = resp
        .result
        .links
        .into_iter()
        .find(|l| l.download_type == "serverBedrockWindows")
        .ok_or_else(|| anyhow!("Windows 版 Bedrock サーバーのリンクが見つかりません"))?;
    let ver = extract_bedrock_version_from_url(&item.download_url)
        .unwrap_or_else(|| "latest".to_string());
    Ok((ver, item.download_url))
}

fn bedrock_http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .context("Bedrock 用 HTTP クライアントの初期化に失敗しました")
}

pub async fn download_bedrock_server(
    mc_version: &str,
    instance_dir: &Path,
    app: Option<&AppHandle>,
) -> Result<()> {
    let client = bedrock_http_client()?;
    let cache_path = server_cache_key(ServerType::Bedrock, mc_version, ".zip");
    if !cache_path.is_file() {
        emit_progress(app, "server", "Bedrock サーバー情報を取得中...", 20);
        let (_, dl_url) = fetch_bedrock_windows_link(&client).await?;
        download_file_with_progress(
            &client,
            &dl_url,
            &cache_path,
            app,
            "server",
            &format!("Bedrock {} をダウンロード中", mc_version),
            25,
            55,
        )
        .await?;
    } else {
        emit_progress(
            app,
            "server",
            &format!("Bedrock {} (キャッシュから展開)", mc_version),
            70,
        );
    }

    emit_progress(app, "server", "Bedrock サーバーを展開中...", 84);
    let zip_clone = cache_path.clone();
    let dst_clone = instance_dir.to_path_buf();
    tokio::task::spawn_blocking(move || extract_zip(&zip_clone, &dst_clone))
        .await
        .context("ZIP 展開タスクが失敗しました")??;
    Ok(())
}

fn try_copy_from_cache(cache_path: &Path, dest: &Path, app: Option<&AppHandle>, label: &str) -> bool {
    if cache_path.is_file() {
        if fs::copy(cache_path, dest).is_ok() {
            emit_progress(app, "server", &format!("{} (キャッシュから配置)", label), 90);
            return true;
        }
    }
    false
}

fn save_to_cache(src: &Path, cache_path: &Path) {
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::copy(src, cache_path);
}

fn loader_cache_path(server_type: ServerType, mc_version: &str) -> PathBuf {
    let type_name = match server_type {
        ServerType::Forge => "forge",
        ServerType::NeoForge => "neoforge",
        _ => "other",
    };
    loader_cache_dir().join(format!("{}-{}", type_name, mc_version))
}

fn loader_cache_is_valid(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    if dir.join("libraries").is_dir() {
        return true;
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("forge-") && name.ends_with(".jar") {
                return true;
            }
        }
    }
    false
}

fn save_loader_artifacts_to_cache(inst_dir: &Path, cache_dir: &Path) {
    let _ = fs::create_dir_all(cache_dir);
    let Ok(entries) = fs::read_dir(inst_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if path.is_dir() && name == "libraries" {
            let _ = copy_dir_recursive(&path, &cache_dir.join("libraries"));
        } else if path.is_file()
            && (lower.starts_with("run.")
                || lower == "user_jvm_args.txt"
                || (lower.starts_with("forge-")
                    && lower.ends_with(".jar")
                    && !lower.contains("installer")))
        {
            let _ = fs::copy(&path, cache_dir.join(&name));
        }
    }
}

async fn run_installer_jar(
    java_exe: &Path,
    instance_dir: &Path,
    installer_path: &Path,
    app: Option<&AppHandle>,
    label: &str,
) -> Result<()> {
    emit_progress(
        app,
        "server",
        &format!("{} を実行中...", label),
        82,
    );

    let mut cmd = Command::new(java_exe);
    cmd.current_dir(instance_dir)
        .arg("-jar")
        .arg(installer_path)
        .arg("--installServer")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd
        .output()
        .await
        .with_context(|| format!("{} の起動に失敗しました", label))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if !stderr.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        let tail: String = detail.chars().rev().take(400).collect::<String>().chars().rev().collect();
        return Err(anyhow!("{} が失敗しました: {}", label, tail));
    }

    Ok(())
}

// --- API レスポンス型 ---

#[derive(Deserialize)]
struct MojangManifest {
    versions: Vec<MojangVersionEntry>,
}

#[derive(Deserialize)]
struct MojangVersionEntry {
    id: String,
    #[serde(rename = "type")]
    release_type: String,
    url: String,
}

#[derive(Deserialize)]
struct MojangVersionMeta {
    downloads: MojangDownloads,
}

#[derive(Deserialize)]
struct MojangDownloads {
    server: Option<MojangDownloadItem>,
}

#[derive(Deserialize)]
struct MojangDownloadItem {
    sha1: String,
    url: String,
}

#[derive(Deserialize)]
struct PaperV3ProjectResponse {
    versions: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct PaperV3Build {
    id: u32,
    channel: String,
    downloads: HashMap<String, PaperV3Download>,
}

#[derive(Deserialize)]
struct PaperV3Download {
    checksums: PaperV3Checksums,
    url: String,
}

#[derive(Deserialize)]
struct PaperV3Checksums {
    sha256: String,
}

#[derive(Deserialize)]
struct FabricGameVersion {
    version: String,
    stable: bool,
}

#[derive(Deserialize)]
struct FabricLoaderVersion {
    version: String,
    stable: bool,
}

#[derive(Deserialize)]
struct FabricInstallerVersion {
    version: String,
    stable: bool,
}

#[derive(Deserialize)]
struct NeoForgeVersionsResponse {
    versions: Vec<String>,
}

#[derive(Deserialize)]
struct ForgePromotionsResponse {
    promos: HashMap<String, String>,
}

fn filter_and_sort_paper_versions(versions_map: HashMap<String, Vec<String>>) -> Vec<String> {
    let mut all: Vec<String> = versions_map
        .into_values()
        .flatten()
        .filter(|id| !id.contains("-rc") && !id.contains("-pre"))
        .collect();
    all.sort_by(|a, b| parse_mc_version_tuple(b).cmp(&parse_mc_version_tuple(a)));
    all.dedup();
    all
}

fn collect_mc_versions_from_neoforge(versions: &[String]) -> Vec<String> {
    let mut list: Vec<String> = versions
        .iter()
        .filter_map(|v| neoforge_to_mc_version(v))
        .collect();
    list.sort_by(|a, b| parse_mc_version_tuple(b).cmp(&parse_mc_version_tuple(a)));
    list.dedup();
    list
}

fn collect_mc_versions_from_forge(promos: &HashMap<String, String>) -> Vec<String> {
    let mut list: Vec<String> = promos
        .keys()
        .filter_map(|k| {
            k.strip_suffix("-recommended")
                .or_else(|| k.strip_suffix("-latest"))
                .map(|s| s.to_string())
        })
        .collect();
    list.sort_by(|a, b| parse_mc_version_tuple(b).cmp(&parse_mc_version_tuple(a)));
    list.dedup();
    list
}

pub async fn list_mc_versions(server_type: ServerType) -> Result<Vec<VersionItem>> {
    let client = http_client()?;
    let ids: Vec<String> = match server_type {
        ServerType::Vanilla => {
            let manifest: MojangManifest = client
                .get(MOJANG_MANIFEST_URL)
                .send()
                .await
                .context("Mojang バージョン一覧の取得に失敗しました")?
                .error_for_status()?
                .json()
                .await
                .context("Mojang バージョン一覧の解析に失敗しました")?;
            manifest
                .versions
                .into_iter()
                .filter(|v| v.release_type == "release")
                .map(|v| v.id)
                .collect()
        }
        ServerType::Paper => {
            let project: PaperV3ProjectResponse = client
                .get(PAPER_API_BASE)
                .send()
                .await
                .context("PaperMC バージョン一覧の取得に失敗しました")?
                .error_for_status()?
                .json()
                .await
                .context("PaperMC バージョン一覧の解析に失敗しました")?;
            filter_and_sort_paper_versions(project.versions)
        }
        ServerType::Fabric => {
            let versions: Vec<FabricGameVersion> = client
                .get(format!("{}/versions/game", FABRIC_META_BASE))
                .send()
                .await
                .context("Fabric バージョン一覧の取得に失敗しました")?
                .error_for_status()?
                .json()
                .await
                .context("Fabric バージョン一覧の解析に失敗しました")?;
            versions
                .into_iter()
                .filter(|v| v.stable)
                .map(|v| v.version)
                .collect()
        }
        ServerType::NeoForge => {
            let resp: NeoForgeVersionsResponse = client
                .get(NEOFORGE_VERSIONS_URL)
                .send()
                .await
                .context("NeoForge バージョン一覧の取得に失敗しました")?
                .error_for_status()?
                .json()
                .await
                .context("NeoForge バージョン一覧の解析に失敗しました")?;
            collect_mc_versions_from_neoforge(&resp.versions)
        }
        ServerType::Forge => {
            let resp: ForgePromotionsResponse = client
                .get(FORGE_PROMOTIONS_URL)
                .send()
                .await
                .context("Forge バージョン一覧の取得に失敗しました")?
                .error_for_status()?
                .json()
                .await
                .context("Forge バージョン一覧の解析に失敗しました")?;
            collect_mc_versions_from_forge(&resp.promos)
        }
        ServerType::Bedrock => {
            let bds_client = bedrock_http_client()?;
            let (ver, _) = fetch_bedrock_windows_link(&bds_client).await?;
            vec![ver]
        }
    };

    Ok(ids
        .into_iter()
        .map(|id| {
            let required_java = if server_type == ServerType::Bedrock {
                0
            } else {
                required_java_for_mc(&id)
            };
            VersionItem {
                id,
                release_type: "release".to_string(),
                required_java,
            }
        })
        .collect())
}

pub async fn list_loader_versions(
    server_type: ServerType,
    mc_version: &str,
) -> Result<Vec<String>> {
    let client = http_client()?;
    match server_type {
        ServerType::Vanilla | ServerType::Paper | ServerType::Bedrock => Ok(Vec::new()),
        ServerType::Fabric => {
            let loaders: Vec<FabricLoaderVersion> = client
                .get(format!("{}/versions/loader", FABRIC_META_BASE))
                .send()
                .await
                .context("Fabric ローダー一覧の取得に失敗しました")?
                .error_for_status()?
                .json()
                .await?;
            let mut stable: Vec<String> = loaders
                .iter()
                .filter(|l| l.stable)
                .map(|l| l.version.clone())
                .collect();
            let unstable: Vec<String> = loaders
                .into_iter()
                .filter(|l| !l.stable)
                .map(|l| l.version)
                .collect();
            stable.extend(unstable);
            Ok(stable)
        }
        ServerType::NeoForge => {
            let resp: NeoForgeVersionsResponse = client
                .get(NEOFORGE_VERSIONS_URL)
                .send()
                .await
                .context("NeoForge バージョン一覧の取得に失敗しました")?
                .error_for_status()?
                .json()
                .await?;
            let mut matching: Vec<String> = resp
                .versions
                .into_iter()
                .filter(|v| neoforge_to_mc_version(v).as_deref() == Some(mc_version))
                .collect();
            matching.reverse();
            Ok(matching)
        }
        ServerType::Forge => {
            let resp: ForgePromotionsResponse = client
                .get(FORGE_PROMOTIONS_URL)
                .send()
                .await
                .context("Forge バージョン一覧の取得に失敗しました")?
                .error_for_status()?
                .json()
                .await?;
            let mut out = Vec::new();
            let rec_key = format!("{}-recommended", mc_version);
            let latest_key = format!("{}-latest", mc_version);
            if let Some(v) = resp.promos.get(&rec_key) {
                out.push(v.clone());
            }
            if let Some(v) = resp.promos.get(&latest_key) {
                if !out.contains(v) {
                    out.push(v.clone());
                }
            }
            Ok(out)
        }
    }
}

/// サーバー本体を導入し、ローダーバージョン（該当する場合）を返す。
/// Forge / NeoForge のインストーラー実行に Java が必要なため、`java_exe` は事前に用意すること。
pub async fn download_server_jar(
    server_type: ServerType,
    mc_version: &str,
    instance_dir: &Path,
    java_exe: &Path,
    requested_loader_version: Option<&str>,
    app: Option<&AppHandle>,
) -> Result<Option<String>> {
    let client = http_client()?;
    let dest = instance_dir.join(SERVER_JAR_FILE);
    let req_loader = requested_loader_version
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    match server_type {
        ServerType::Vanilla => {
            let cache_path = server_cache_key(ServerType::Vanilla, mc_version, ".jar");
            if try_copy_from_cache(&cache_path, &dest, app, &format!("Vanilla {}", mc_version)) {
                return Ok(None);
            }

            emit_progress(app, "server", "Mojang からバージョン情報を取得中...", 50);
            let manifest: MojangManifest = client
                .get(MOJANG_MANIFEST_URL)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;

            let entry = manifest
                .versions
                .into_iter()
                .find(|v| v.id == mc_version)
                .ok_or_else(|| anyhow!("指定された Vanilla バージョンが見つかりません: {}", mc_version))?;

            let meta: MojangVersionMeta = client
                .get(&entry.url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;

            let server_dl = meta.downloads.server.ok_or_else(|| {
                anyhow!("このバージョン ({}) にはサーバー jar がありません", mc_version)
            })?;

            let (sha1_hex, _) = download_file_with_progress(
                &client,
                &server_dl.url,
                &dest,
                app,
                "server",
                &format!("Vanilla {} をダウンロード中", mc_version),
                52,
                40,
            )
            .await?;

            if !sha1_hex.eq_ignore_ascii_case(&server_dl.sha1) {
                let _ = fs::remove_file(&dest);
                return Err(anyhow!(
                    "server.jar の SHA1 が一致しません（期待: {}, 実際: {}）",
                    server_dl.sha1,
                    sha1_hex
                ));
            }
            save_to_cache(&dest, &cache_path);
            Ok(None)
        }
        ServerType::Paper => {
            let cache_path = server_cache_key(ServerType::Paper, mc_version, ".jar");
            if try_copy_from_cache(&cache_path, &dest, app, &format!("Paper {}", mc_version)) {
                return Ok(None);
            }

            emit_progress(app, "server", "PaperMC からビルド情報を取得中...", 50);
            let builds_url = format!("{}/versions/{}/builds", PAPER_API_BASE, mc_version);
            let builds: Vec<PaperV3Build> = client
                .get(&builds_url)
                .send()
                .await
                .context("PaperMC ビルド一覧の取得に失敗しました")?
                .error_for_status()?
                .json()
                .await
                .context("PaperMC ビルド一覧の解析に失敗しました")?;

            let selected_build = builds
                .iter()
                .find(|b| {
                    (b.channel == "STABLE" || b.channel == "RECOMMENDED")
                        && b.downloads.contains_key("server:default")
                })
                .or_else(|| builds.iter().find(|b| b.downloads.contains_key("server:default")))
                .ok_or_else(|| anyhow!("Paper {} のビルドが見つかりません", mc_version))?;

            let server_dl = selected_build
                .downloads
                .get("server:default")
                .ok_or_else(|| anyhow!("Paper {} の server:default が見つかりません", mc_version))?;

            let (_, sha256_hex) = download_file_with_progress(
                &client,
                &server_dl.url,
                &dest,
                app,
                "server",
                &format!("Paper {} (build #{}) をダウンロード中", mc_version, selected_build.id),
                52,
                40,
            )
            .await?;

            if !sha256_hex.eq_ignore_ascii_case(&server_dl.checksums.sha256) {
                let _ = fs::remove_file(&dest);
                return Err(anyhow!(
                    "Paper server.jar の SHA256 が一致しません（期待: {}, 実際: {}）",
                    server_dl.checksums.sha256,
                    sha256_hex
                ));
            }
            save_to_cache(&dest, &cache_path);
            Ok(Some(format!("build-{}", selected_build.id)))
        }
        ServerType::Fabric => {
            let cache_ver = match req_loader {
                Some(lv) => format!("{}-{}", mc_version, lv),
                None => mc_version.to_string(),
            };
            let cache_path = server_cache_key(ServerType::Fabric, &cache_ver, ".jar");
            if try_copy_from_cache(&cache_path, &dest, app, &format!("Fabric {}", cache_ver)) {
                return Ok(req_loader.map(|s| s.to_string()));
            }

            emit_progress(app, "server", "Fabric ローダー情報を取得中...", 50);
            let loader_version = if let Some(lv) = req_loader {
                lv.to_string()
            } else {
                let loaders: Vec<FabricLoaderVersion> = client
                    .get(format!("{}/versions/loader", FABRIC_META_BASE))
                    .send()
                    .await
                    .context("Fabric ローダー一覧の取得に失敗しました")?
                    .error_for_status()?
                    .json()
                    .await?;
                loaders
                    .iter()
                    .find(|l| l.stable)
                    .or_else(|| loaders.first())
                    .map(|l| l.version.clone())
                    .ok_or_else(|| anyhow!("Fabric ローダーが見つかりません"))?
            };

            let installers: Vec<FabricInstallerVersion> = client
                .get(format!("{}/versions/installer", FABRIC_META_BASE))
                .send()
                .await
                .context("Fabric インストーラー一覧の取得に失敗しました")?
                .error_for_status()?
                .json()
                .await?;
            let installer = installers
                .iter()
                .find(|i| i.stable)
                .or_else(|| installers.first())
                .ok_or_else(|| anyhow!("Fabric インストーラーが見つかりません"))?;

            let dl_url = format!(
                "{}/versions/loader/{}/{}/{}/server/jar",
                FABRIC_META_BASE, mc_version, loader_version, installer.version
            );

            download_file_with_progress(
                &client,
                &dl_url,
                &dest,
                app,
                "server",
                &format!("Fabric {} ({}) をダウンロード中", mc_version, loader_version),
                52,
                40,
            )
            .await?;

            save_to_cache(&dest, &cache_path);
            Ok(Some(loader_version))
        }
        ServerType::NeoForge => {
            let cache_ver = match req_loader {
                Some(lv) => format!("{}-{}", mc_version, lv),
                None => mc_version.to_string(),
            };
            let l_cache = loader_cache_path(ServerType::NeoForge, &cache_ver);
            if loader_cache_is_valid(&l_cache) {
                emit_progress(app, "server", "NeoForge キャッシュから配置中...", 80);
                copy_dir_recursive(&l_cache, instance_dir)?;
                return Ok(req_loader.map(|s| s.to_string()));
            }

            let cache_path = server_cache_key(ServerType::NeoForge, &cache_ver, "-installer.jar");
            if cache_path.is_file() {
                run_installer_jar(java_exe, instance_dir, &cache_path, app, "NeoForge インストーラー (キャッシュ)")
                    .await?;
                save_loader_artifacts_to_cache(instance_dir, &l_cache);
                return Ok(req_loader.map(|s| s.to_string()));
            }

            let nf_ver = if let Some(lv) = req_loader {
                lv.to_string()
            } else {
                emit_progress(app, "server", "NeoForge バージョン情報を取得中...", 50);
                let resp: NeoForgeVersionsResponse = client
                    .get(NEOFORGE_VERSIONS_URL)
                    .send()
                    .await
                    .context("NeoForge バージョン一覧の取得に失敗しました")?
                    .error_for_status()?
                    .json()
                    .await?;

                let matching: Vec<&String> = resp
                    .versions
                    .iter()
                    .filter(|v| neoforge_to_mc_version(v).as_deref() == Some(mc_version))
                    .collect();

                matching
                    .iter()
                    .rev()
                    .find(|v| !v.contains("-beta") && !v.contains("-alpha"))
                    .or_else(|| matching.last())
                    .map(|v| (*v).clone())
                    .ok_or_else(|| anyhow!("NeoForge ({}) が見つかりません", mc_version))?
            };

            let dl_url = format!(
                "{}/{}/neoforge-{}-installer.jar",
                NEOFORGE_MAVEN_BASE, nf_ver, nf_ver
            );

            download_file_with_progress(
                &client,
                &dl_url,
                &cache_path,
                app,
                "server",
                &format!("NeoForge {} インストーラーを取得中", nf_ver),
                52,
                28,
            )
            .await?;

            run_installer_jar(java_exe, instance_dir, &cache_path, app, "NeoForge インストーラー")
                .await?;
            save_loader_artifacts_to_cache(instance_dir, &l_cache);

            Ok(Some(nf_ver))
        }
        ServerType::Forge => {
            let cache_ver = match req_loader {
                Some(lv) => format!("{}-{}", mc_version, lv),
                None => mc_version.to_string(),
            };
            let l_cache = loader_cache_path(ServerType::Forge, &cache_ver);
            if loader_cache_is_valid(&l_cache) {
                emit_progress(app, "server", "Forge キャッシュから配置中...", 80);
                copy_dir_recursive(&l_cache, instance_dir)?;
                return Ok(req_loader.map(|s| s.to_string()));
            }

            let cache_path = server_cache_key(ServerType::Forge, &cache_ver, "-installer.jar");
            if cache_path.is_file() {
                run_installer_jar(java_exe, instance_dir, &cache_path, app, "Forge インストーラー (キャッシュ)")
                    .await?;
                save_loader_artifacts_to_cache(instance_dir, &l_cache);
                return Ok(req_loader.map(|s| s.to_string()));
            }

            let forge_ver = if let Some(lv) = req_loader {
                lv.to_string()
            } else {
                emit_progress(app, "server", "Forge バージョン情報を取得中...", 50);
                let resp: ForgePromotionsResponse = client
                    .get(FORGE_PROMOTIONS_URL)
                    .send()
                    .await
                    .context("Forge バージョン一覧の取得に失敗しました")?
                    .error_for_status()?
                    .json()
                    .await?;

                let rec_key = format!("{}-recommended", mc_version);
                let latest_key = format!("{}-latest", mc_version);
                resp.promos
                    .get(&rec_key)
                    .or_else(|| resp.promos.get(&latest_key))
                    .cloned()
                    .ok_or_else(|| anyhow!("Forge ({}) が見つかりません", mc_version))?
            };

            let full_ver = format!("{}-{}", mc_version, forge_ver);
            let dl_url = format!(
                "{}/{}/forge-{}-installer.jar",
                FORGE_MAVEN_BASE, full_ver, full_ver
            );

            download_file_with_progress(
                &client,
                &dl_url,
                &cache_path,
                app,
                "server",
                &format!("Forge {} インストーラーを取得中", full_ver),
                52,
                28,
            )
            .await?;

            run_installer_jar(java_exe, instance_dir, &cache_path, app, "Forge インストーラー")
                .await?;
            save_loader_artifacts_to_cache(instance_dir, &l_cache);

            Ok(Some(forge_ver))
        }
        ServerType::Bedrock => {
            download_bedrock_server(mc_version, instance_dir, app).await?;
            Ok(None)
        }
    }
}

// --- Adoptium (Eclipse Temurin) Java 自動取得 ---

#[derive(Deserialize)]
struct AdoptiumAsset {
    binary: AdoptiumBinary,
}

#[derive(Deserialize)]
struct AdoptiumBinary {
    package: AdoptiumPackage,
}

#[derive(Deserialize)]
struct AdoptiumPackage {
    link: String,
    checksum: String,
}

pub fn find_java_executable(runtime_dir: &Path) -> Option<PathBuf> {
    if !runtime_dir.exists() {
        return None;
    }
    let target_name = if cfg!(target_os = "windows") {
        "java.exe"
    } else {
        "java"
    };

    for entry in WalkDir::new(runtime_dir).max_depth(4).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.file_name().and_then(|n| n.to_str()) == Some(target_name) {
            if path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                == Some("bin")
            {
                return Some(path.to_path_buf());
            }
        }
    }
    None
}

pub async fn ensure_java_runtime(major: u8, app: Option<&AppHandle>) -> Result<PathBuf> {
    let runtime_dir = java_runtime_dir(major);
    if let Some(existing) = find_java_executable(&runtime_dir) {
        emit_progress(app, "java", &format!("Java {} を使用します", major), 45);
        return Ok(existing);
    }

    emit_progress(app, "java", &format!("Java {} を確認中...", major), 5);

    let client = http_client()?;
    let api_url = format!(
        "https://api.adoptium.net/v3/assets/latest/{}/hotspot?architecture=x64&image_type=jre&os=windows&vendor=eclipse",
        major
    );

    let assets: Vec<AdoptiumAsset> = client
        .get(&api_url)
        .send()
        .await
        .context("Adoptium API への接続に失敗しました")?
        .error_for_status()
        .context("Adoptium API からエラー応答が返りました")?
        .json()
        .await
        .context("Adoptium API レスポンスの解析に失敗しました")?;

    let asset = assets
        .first()
        .ok_or_else(|| anyhow!("Java {} (Windows x64 JRE) が見つかりません", major))?;

    fs::create_dir_all(&runtime_dir)?;
    let zip_path = runtime_dir.join(format!("temurin-{}.zip", major));

    let (_, sha256_hex) = download_file_with_progress(
        &client,
        &asset.binary.package.link,
        &zip_path,
        app,
        "java",
        &format!("Java {} をダウンロード中", major),
        8,
        30,
    )
    .await?;

    if !sha256_hex.eq_ignore_ascii_case(&asset.binary.package.checksum) {
        let _ = fs::remove_file(&zip_path);
        return Err(anyhow!(
            "Java ZIP の SHA256 が一致しません（期待: {}, 実際: {}）",
            asset.binary.package.checksum,
            sha256_hex
        ));
    }

    emit_progress(app, "java", &format!("Java {} を展開中...", major), 40);

    let zip_path_clone = zip_path.clone();
    let runtime_dir_clone = runtime_dir.clone();
    tokio::task::spawn_blocking(move || extract_zip(&zip_path_clone, &runtime_dir_clone))
        .await
        .context("ZIP 展開タスクが失敗しました")??;

    let _ = fs::remove_file(&zip_path);

    let java_exe = find_java_executable(&runtime_dir)
        .ok_or_else(|| anyhow!("Java {} の展開後に java.exe が見つかりません", major))?;

    emit_progress(app, "java", &format!("Java {} の準備完了", major), 46);
    Ok(java_exe)
}

fn extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<()> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file).context("ZIP ファイルを開けませんでした")?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel_path) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest_dir.join(rel_path);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_java_version_mapping() {
        assert_eq!(required_java_for_mc("1.16.5"), 8);
        assert_eq!(required_java_for_mc("1.12.2"), 8);
        assert_eq!(required_java_for_mc("1.17.1"), 17);
        assert_eq!(required_java_for_mc("1.18.2"), 17);
        assert_eq!(required_java_for_mc("1.20.4"), 17);
        assert_eq!(required_java_for_mc("1.20.5"), 21);
        assert_eq!(required_java_for_mc("1.21.4"), 21);
        assert_eq!(required_java_for_mc("26.1"), 25);
        assert_eq!(required_java_for_mc("26.4.1"), 25);
    }

    #[test]
    fn paper_versions_filter_and_sort_descending() {
        let mut map = HashMap::new();
        map.insert(
            "1.21".to_string(),
            vec![
                "1.21.4".to_string(),
                "1.21.11-rc1".to_string(),
                "1.21.11".to_string(),
                "1.21.11-pre3".to_string(),
            ],
        );
        map.insert(
            "26.4".to_string(),
            vec![
                "26.4".to_string(),
                "26.4.1".to_string(),
                "26.4-rc-1".to_string(),
            ],
        );
        map.insert("1.7".to_string(), vec!["1.7.10".to_string()]);

        let sorted = filter_and_sort_paper_versions(map);
        assert_eq!(sorted, vec!["26.4.1", "26.4", "1.21.11", "1.21.4", "1.7.10"]);
    }

    #[test]
    fn neoforge_to_mc_version_conversion() {
        assert_eq!(neoforge_to_mc_version("26.4.1.5-beta"), Some("26.4.1".to_string()));
        assert_eq!(neoforge_to_mc_version("26.4.0.2"), Some("26.4".to_string()));
        assert_eq!(neoforge_to_mc_version("21.1.268"), Some("1.21.1".to_string()));
        assert_eq!(neoforge_to_mc_version("21.0.167"), Some("1.21".to_string()));
        assert_eq!(neoforge_to_mc_version("20.4.253"), Some("1.20.4".to_string()));
    }

    #[test]
    fn extract_bedrock_version_from_official_url() {
        let url = "https://www.minecraft.net/bedrockdedicatedserver/bin-win/bedrock-server-1.26.71.1.zip";
        assert_eq!(
            extract_bedrock_version_from_url(url),
            Some("1.26.71.1".to_string())
        );
    }
}
