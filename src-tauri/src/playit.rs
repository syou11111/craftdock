use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use regex::Regex;
use serde::Deserialize;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use crate::downloader::http_client;
use crate::models::PlayitStatus;
use crate::storage::playit_dir;

const PLAYIT_RELEASE_API: &str =
    "https://api.github.com/repos/playit-cloud/playit-agent/releases/latest";
const PLAYIT_PIPE: &str = r"\\.\pipe\craftdock-playit";
const MAX_PLAYIT_LOGS: usize = 100;

struct PlayitInner {
    running: bool,
    claim_url: Option<String>,
    tunnels: BTreeSet<String>,
    logs: VecDeque<String>,
    claim_cancelled: bool,
}

impl Default for PlayitInner {
    fn default() -> Self {
        Self {
            running: false,
            claim_url: None,
            tunnels: BTreeSet::new(),
            logs: VecDeque::with_capacity(MAX_PLAYIT_LOGS),
            claim_cancelled: false,
        }
    }
}

#[derive(Clone, Default)]
pub struct PlayitManager {
    inner: Arc<Mutex<PlayitInner>>,
    child: Arc<Mutex<Option<Child>>>,
}

pub fn playit_exe_path() -> PathBuf {
    playit_dir().join("playit.exe")
}

pub fn playitd_exe_path() -> PathBuf {
    playit_dir().join("playitd.exe")
}

pub fn playit_secret_path() -> PathBuf {
    playit_dir().join("playit.toml")
}

pub fn playit_log_path() -> PathBuf {
    playit_dir().join("playitd.log")
}

pub fn is_playit_installed() -> bool {
    playit_exe_path().is_file() && playitd_exe_path().is_file()
}

fn extract_secret_key(raw: &str) -> Option<String> {
    let Ok(re) = Regex::new(r"[0-9a-fA-F]{32,}") else {
        return None;
    };
    re.find_iter(raw).last().map(|m| m.as_str().to_string())
}

fn has_valid_secret() -> bool {
    let p = playit_secret_path();
    let Ok(raw) = fs::read_to_string(&p) else {
        return false;
    };
    if let Some(hex) = extract_secret_key(&raw) {
        let normalized = format!("secret_key = \"{}\"\n", hex);
        if raw.trim() != normalized.trim() {
            let _ = fs::write(&p, normalized);
        }
        return true;
    }
    false
}

fn strip_ansi(input: &str) -> String {
    let Ok(re) = Regex::new(r"\x1B\[[0-9;?]*[ -/]*[@-~]") else {
        return input.to_string();
    };
    re.replace_all(input, "").to_string()
}

fn parse_playit_line(line: &str) -> (Option<String>, Vec<String>) {
    let clean = strip_ansi(line);
    let mut claim_url = None;
    let mut tunnels = Vec::new();

    if let Ok(claim_re) = Regex::new(r"https://playit\.gg/claim/[A-Za-z0-9_-]+") {
        if let Some(m) = claim_re.find(&clean) {
            claim_url = Some(m.as_str().to_string());
        }
    }

    if let Ok(tunnel_re) = Regex::new(
        r"(?i)\b([a-z0-9-]+(?:\.[a-z0-9-]+)*\.(?:joinmc\.link|ply\.gg|playit\.gg)(?::\d{2,5})?)\b",
    ) {
        for cap in tunnel_re.captures_iter(&clean) {
            if let Some(m) = cap.get(1) {
                let addr = m.as_str().to_string();
                let low = addr.to_ascii_lowercase();
                if low != "playit.gg" && low != "www.playit.gg" && low != "api.playit.gg" {
                    tunnels.push(addr);
                }
            }
        }
    }

    (claim_url, tunnels)
}

fn push_log(inner: &mut PlayitInner, line: String) {
    if inner.logs.len() >= MAX_PLAYIT_LOGS {
        inner.logs.pop_front();
    }
    inner.logs.push_back(line);
}

fn snapshot(inner: &PlayitInner) -> PlayitStatus {
    PlayitStatus {
        installed: is_playit_installed(),
        running: inner.running,
        claim_url: inner.claim_url.clone(),
        tunnels: inner.tunnels.iter().cloned().collect(),
        logs: inner.logs.iter().cloned().collect(),
    }
}

#[derive(Deserialize)]
struct GhRelease {
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

async fn download_release_asset(
    client: &reqwest::Client,
    rel: &GhRelease,
    preferred: &str,
    fallback: &str,
    dest: &PathBuf,
) -> Result<()> {
    let asset = rel
        .assets
        .iter()
        .find(|a| a.name == preferred)
        .or_else(|| rel.assets.iter().find(|a| a.name == fallback))
        .ok_or_else(|| anyhow!("{} がリリースに見つかりませんでした", preferred))?;

    let bytes = client
        .get(&asset.browser_download_url)
        .send()
        .await
        .with_context(|| format!("{} のダウンロードに失敗しました", asset.name))?
        .error_for_status()?
        .bytes()
        .await?;

    fs::write(dest, &bytes).with_context(|| format!("{} の保存に失敗しました", dest.display()))?;
    Ok(())
}

pub async fn install_playit() -> Result<()> {
    let client = http_client()?;
    let rel: GhRelease = client
        .get(PLAYIT_RELEASE_API)
        .send()
        .await
        .context("playit.gg リリース情報の取得に失敗しました")?
        .error_for_status()?
        .json()
        .await?;

    let dir = playit_dir();
    fs::create_dir_all(&dir)?;

    if !playit_exe_path().is_file() {
        download_release_asset(
            &client,
            &rel,
            "playit-windows-x86_64-signed.exe",
            "playit-windows-x86_64.exe",
            &playit_exe_path(),
        )
        .await?;
    }

    if !playitd_exe_path().is_file() {
        download_release_asset(
            &client,
            &rel,
            "playitd-windows-x86_64-signed.exe",
            "playitd-windows-x86_64.exe",
            &playitd_exe_path(),
        )
        .await?;
    }

    Ok(())
}

async fn run_playit_cli(args: &[&str]) -> Result<String> {
    let mut cmd = Command::new(playit_exe_path());
    cmd.current_dir(playit_dir())
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let out = cmd.output().await.context("playit.exe の実行に失敗しました")?;
    let stdout = strip_ansi(&String::from_utf8_lossy(&out.stdout))
        .trim()
        .to_string();
    let stderr = strip_ansi(&String::from_utf8_lossy(&out.stderr))
        .trim()
        .to_string();

    if out.status.success() {
        Ok(stdout)
    } else {
        Err(anyhow!(
            "{}",
            if !stderr.is_empty() { stderr } else { stdout }
        ))
    }
}

async fn spawn_daemon(
    inner: Arc<Mutex<PlayitInner>>,
    child_slot: Arc<Mutex<Option<Child>>>,
    app: AppHandle,
) -> Result<()> {
    let dir = playit_dir();
    fs::create_dir_all(&dir)?;
    let secret_path = playit_secret_path();
    let log_path = playit_log_path();
    let _ = fs::remove_file(&log_path);

    let mut cmd = Command::new(playitd_exe_path());
    cmd.current_dir(&dir)
        .arg("--secret-path")
        .arg(&secret_path)
        .arg("--log-path")
        .arg(&log_path)
        .arg("--socket-path")
        .arg(PLAYIT_PIPE)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().context("playitd.exe の起動に失敗しました")?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    {
        let mut cg = child_slot.lock().await;
        *cg = Some(child);
    }

    {
        let mut guard = inner.lock().await;
        guard.running = true;
        guard.claim_url = None;
        push_log(&mut guard, "[CraftDock] playitd を起動しました".to_string());
        let _ = app.emit("playit-status", snapshot(&guard));
    }

    // stdout / stderr 読み取り
    if let Some(out) = stdout {
        let inner_c = inner.clone();
        let app_c = app.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(raw)) = lines.next_line().await {
                let clean = strip_ansi(&raw);
                if clean.trim().is_empty() {
                    continue;
                }
                let (_, tunnels) = parse_playit_line(&clean);
                let mut guard = inner_c.lock().await;
                for t in tunnels {
                    guard.tunnels.insert(t);
                }
                push_log(&mut guard, clean);
                let _ = app_c.emit("playit-status", snapshot(&guard));
            }
        });
    }

    if let Some(err) = stderr {
        let inner_c = inner.clone();
        let app_c = app.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(raw)) = lines.next_line().await {
                let clean = strip_ansi(&raw);
                if clean.trim().is_empty() {
                    continue;
                }
                let (_, tunnels) = parse_playit_line(&clean);
                let mut guard = inner_c.lock().await;
                for t in tunnels {
                    guard.tunnels.insert(t);
                }
                push_log(&mut guard, clean);
                let _ = app_c.emit("playit-status", snapshot(&guard));
            }
        });
    }

    // log_path の tail + 終了監視
    let inner_mon = inner.clone();
    let child_mon = child_slot.clone();
    let app_mon = app.clone();
    tokio::spawn(async move {
        let mut last_len: usize = 0;
        loop {
            tokio::time::sleep(Duration::from_millis(800)).await;

            if let Ok(content) = fs::read_to_string(&log_path) {
                if content.len() > last_len {
                    let slice = &content[last_len..];
                    let mut guard = inner_mon.lock().await;
                    let mut changed = false;
                    for line in slice.lines() {
                        let clean = strip_ansi(line);
                        if clean.trim().is_empty() {
                            continue;
                        }
                        let (_, tunnels) = parse_playit_line(&clean);
                        for t in tunnels {
                            guard.tunnels.insert(t);
                        }
                        push_log(&mut guard, clean);
                        changed = true;
                    }
                    last_len = content.len();
                    if changed {
                        let _ = app_mon.emit("playit-status", snapshot(&guard));
                    }
                }
            }

            let exited = {
                let mut cg = child_mon.lock().await;
                match cg.as_mut() {
                    Some(c) => matches!(c.try_wait(), Ok(Some(_)) | Err(_)),
                    None => true,
                }
            };
            if exited {
                let mut cg = child_mon.lock().await;
                *cg = None;
                drop(cg);
                let mut guard = inner_mon.lock().await;
                guard.running = false;
                let _ = app_mon.emit("playit-status", snapshot(&guard));
                break;
            }
        }
    });

    Ok(())
}

impl PlayitManager {
    pub async fn get_status(&self) -> PlayitStatus {
        let inner = self.inner.lock().await;
        snapshot(&inner)
    }

    pub async fn start(&self, app: AppHandle) -> Result<PlayitStatus> {
        {
            let inner = self.inner.lock().await;
            if inner.running {
                return Ok(snapshot(&inner));
            }
        }

        if !is_playit_installed() {
            install_playit().await?;
        }

        if has_valid_secret() {
            spawn_daemon(self.inner.clone(), self.child.clone(), app).await?;
            let guard = self.inner.lock().await;
            return Ok(snapshot(&guard));
        }

        // 未認証の場合は claim code を生成し、認証 URL を表示して裏で承認待ちする
        let code = run_playit_cli(&["claim", "generate"]).await?;
        let claim_url = run_playit_cli(&["claim", "url", &code])
            .await
            .unwrap_or_else(|_| format!("https://playit.gg/claim/{}", code));

        let status = {
            let mut guard = self.inner.lock().await;
            guard.running = true;
            guard.claim_cancelled = false;
            guard.claim_url = Some(claim_url.clone());
            guard.tunnels.clear();
            guard.logs.clear();
            push_log(
                &mut guard,
                "[CraftDock] 初回認証ページを開いて承認してください".to_string(),
            );
            let s = snapshot(&guard);
            let _ = app.emit("playit-status", s.clone());
            s
        };

        let inner_c = self.inner.clone();
        let child_c = self.child.clone();
        let app_c = app.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(3)).await;
                {
                    let guard = inner_c.lock().await;
                    if guard.claim_cancelled || !guard.running {
                        break;
                    }
                }
                match run_playit_cli(&["claim", "exchange", &code]).await {
                    Ok(secret_out) => {
                        if let Some(hex) = extract_secret_key(&secret_out) {
                            let content = format!("secret_key = \"{}\"\n", hex);
                            let _ = fs::write(playit_secret_path(), content);
                            {
                                let mut guard = inner_c.lock().await;
                                push_log(
                                    &mut guard,
                                    "[CraftDock] 認証完了。playitd を起動します".to_string(),
                                );
                                let _ = app_c.emit("playit-status", snapshot(&guard));
                            }
                            if let Err(e) =
                                spawn_daemon(inner_c.clone(), child_c.clone(), app_c.clone()).await
                            {
                                let mut guard = inner_c.lock().await;
                                guard.running = false;
                                push_log(&mut guard, format!("[CraftDock] 起動失敗: {}", e));
                                let _ = app_c.emit("playit-status", snapshot(&guard));
                            }
                            break;
                        }
                    }
                    Err(_) => {
                        // まだ承認されていないので待機を続ける
                    }
                }
            }
        });

        Ok(status)
    }

    pub async fn stop(&self, app: &AppHandle) -> Result<PlayitStatus> {
        {
            let mut inner = self.inner.lock().await;
            inner.claim_cancelled = true;
            inner.claim_url = None;
        }
        let mut cg = self.child.lock().await;
        if let Some(mut child) = cg.take() {
            let _ = child.kill().await;
        }
        drop(cg);

        let mut inner = self.inner.lock().await;
        inner.running = false;
        push_log(&mut inner, "[CraftDock] playit.gg を停止しました".to_string());
        let s = snapshot(&inner);
        let _ = app.emit("playit-status", s.clone());
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_claim_url_and_tunnel_address() {
        let (claim, tunnels) = parse_playit_line(
            "Open https://playit.gg/claim/abcd1234efgh to claim this agent",
        );
        assert_eq!(
            claim.as_deref(),
            Some("https://playit.gg/claim/abcd1234efgh")
        );
        assert!(tunnels.is_empty());

        let (claim2, tunnels2) =
            parse_playit_line("tunnel active: example-server.joinmc.link -> 127.0.0.1:25565");
        assert!(claim2.is_none());
        assert_eq!(tunnels2, vec!["example-server.joinmc.link"]);
    }

    #[test]
    fn extract_secret_key_from_multiline_output() {
        let raw = "Open this link:\nhttps://playit.gg/claim/5dd1178a55\nProgram approved.\n0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n";
        assert_eq!(
            extract_secret_key(raw).as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
    }
}
