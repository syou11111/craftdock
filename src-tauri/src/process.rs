use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use chrono::Local;
use regex::Regex;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::Mutex;
use walkdir::WalkDir;

use crate::backup;
use crate::crash;
use crate::discord;
use crate::downloader;
use crate::models::{RuntimeStats, ServerLogEvent, ServerStatus, ServerType};
use crate::mods;
use crate::storage::{
    SERVER_JAR_FILE, instance_dir, is_eula_accepted, load_app_config, load_instance_config,
    save_instance_config, update_single_property,
};

const MAX_LOG_LINES: usize = 1000;

fn logical_cpu_count() -> f32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as f32)
        .unwrap_or(1.0)
        .max(1.0)
}

fn normalize_cpu_percent(raw_cpu: f32) -> f32 {
    (raw_cpu / logical_cpu_count()).clamp(0.0, 100.0)
}

fn is_fatal_log_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("failed to start the minecraft server")
        || lower.contains("crash report saved to")
        || lower.contains("outofmemoryerror")
        || lower.contains("failed to bind to port")
}

struct InnerState {
    status: ServerStatus,
    running_instance_id: Option<String>,
    pid: Option<u32>,
    started_at: Option<Instant>,
    stdin: Option<ChildStdin>,
    logs: VecDeque<ServerLogEvent>,
    players: BTreeSet<String>,
    fatal_detected_at: Option<Instant>,
}

impl Default for InnerState {
    fn default() -> Self {
        Self {
            status: ServerStatus::Stopped,
            running_instance_id: None,
            pid: None,
            started_at: None,
            stdin: None,
            logs: VecDeque::with_capacity(MAX_LOG_LINES),
            players: BTreeSet::new(),
            fatal_detected_at: None,
        }
    }
}

#[derive(Clone, Default)]
pub struct ProcessManager {
    inner: Arc<Mutex<InnerState>>,
    child: Arc<Mutex<Option<Child>>>,
}

fn find_modloader_win_args(inst_dir: &Path) -> Option<String> {
    let candidates = [
        inst_dir.join("libraries/net/neoforged/neoforge"),
        inst_dir.join("libraries/net/minecraftforge/forge"),
    ];

    for base in candidates {
        if !base.exists() {
            continue;
        }
        let mut found = Vec::new();
        for entry in WalkDir::new(&base).max_depth(3).into_iter().flatten() {
            if entry.file_type().is_file()
                && entry.file_name().to_str() == Some("win_args.txt")
            {
                if let Ok(rel) = entry.path().strip_prefix(inst_dir) {
                    found.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        found.sort();
        if let Some(last) = found.pop() {
            return Some(last);
        }
    }
    None
}

fn find_legacy_forge_jar(inst_dir: &Path) -> Option<String> {
    let entries = fs::read_dir(inst_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("forge-") && lower.ends_with(".jar") && !lower.contains("installer") {
            return Some(name.to_string());
        }
    }
    None
}

fn build_server_command(java_exe: &Path, inst_dir: &Path, xms: u64, xmx: u64) -> Result<Command> {
    let mut cmd = Command::new(java_exe);
    cmd.current_dir(inst_dir);

    if let Some(rel_win_args) = find_modloader_win_args(inst_dir) {
        let jvm_args_content = format!("-Xms{}M\n-Xmx{}M\n", xms, xmx);
        fs::write(inst_dir.join("user_jvm_args.txt"), jvm_args_content)
            .context("user_jvm_args.txt の書き込みに失敗しました")?;
        cmd.arg("@user_jvm_args.txt")
            .arg(format!("@{}", rel_win_args))
            .arg("nogui");
    } else if inst_dir.join(SERVER_JAR_FILE).is_file() {
        cmd.arg(format!("-Xms{}M", xms))
            .arg(format!("-Xmx{}M", xmx))
            .arg("-jar")
            .arg(SERVER_JAR_FILE)
            .arg("nogui");
    } else if let Some(forge_jar) = find_legacy_forge_jar(inst_dir) {
        cmd.arg(format!("-Xms{}M", xms))
            .arg(format!("-Xmx{}M", xmx))
            .arg("-jar")
            .arg(forge_jar)
            .arg("nogui");
    } else {
        return Err(anyhow!("起動用のサーバーファイルが見つかりません"));
    }

    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    Ok(cmd)
}

fn detect_log_level(line: &str) -> &'static str {
    let upper = line.to_ascii_uppercase();
    if upper.contains("/ERROR")
        || upper.contains("ERROR]")
        || upper.contains("EXCEPTION")
        || upper.contains("FATAL")
        || upper.contains("CRASH")
    {
        "ERROR"
    } else if upper.contains("/WARN") || upper.contains("WARN]") {
        "WARN"
    } else {
        "INFO"
    }
}

fn push_and_emit_log(
    state: &mut InnerState,
    app: &AppHandle,
    instance_id: &str,
    line: String,
    forced_level: Option<&str>,
) {
    let level = forced_level
        .unwrap_or_else(|| detect_log_level(&line))
        .to_string();
    let event = ServerLogEvent {
        instance_id: instance_id.to_string(),
        line,
        level,
        timestamp: Local::now().format("%H:%M:%S").to_string(),
    };
    if state.logs.len() >= MAX_LOG_LINES {
        state.logs.pop_front();
    }
    state.logs.push_back(event.clone());
    let _ = app.emit("server-log", event);
}

fn snapshot_stats(state: &InnerState, cpu_percent: f32, memory_mb: u64) -> RuntimeStats {
    let uptime_secs = state
        .started_at
        .map(|t| t.elapsed().as_secs())
        .unwrap_or(0);
    RuntimeStats {
        running_instance_id: state.running_instance_id.clone(),
        status: state.status,
        uptime_secs,
        cpu_percent,
        memory_mb,
        players: state.players.iter().cloned().collect(),
    }
}

impl ProcessManager {
    pub async fn get_stats(&self) -> RuntimeStats {
        let state = self.inner.lock().await;
        if let Some(pid) = state.pid {
            let mut sys = System::new();
            let target = Pid::from_u32(pid);
            sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[target]),
                true,
                ProcessRefreshKind::nothing().with_cpu().with_memory(),
            );
            if let Some(proc_info) = sys.process(target) {
                let mem_mb = proc_info.memory() / (1024 * 1024);
                return snapshot_stats(&state, normalize_cpu_percent(proc_info.cpu_usage()), mem_mb);
            }
        }
        snapshot_stats(&state, 0.0, 0)
    }

    pub async fn is_active(&self) -> bool {
        let state = self.inner.lock().await;
        state.status != ServerStatus::Stopped
    }

    pub async fn running_instance_id(&self) -> Option<String> {
        let state = self.inner.lock().await;
        state.running_instance_id.clone()
    }

    pub async fn get_logs(&self, instance_id: &str) -> Vec<ServerLogEvent> {
        let state = self.inner.lock().await;
        state
            .logs
            .iter()
            .filter(|l| l.instance_id == instance_id)
            .cloned()
            .collect()
    }

    pub async fn start_server(&self, app: AppHandle, instance_id: String) -> Result<()> {
        {
            let state = self.inner.lock().await;
            if state.status != ServerStatus::Stopped {
                let active_name = state
                    .running_instance_id
                    .as_deref()
                    .and_then(|id| load_instance_config(id).ok())
                    .map(|c| c.name)
                    .unwrap_or_else(|| "別のサーバー".to_string());
                return Err(anyhow!(
                    "「{}」が稼働中です。同時に起動できるのは 1 つのみです。",
                    active_name
                ));
            }
        }

        let mut config = load_instance_config(&instance_id)?;
        let inst_dir = instance_dir(&instance_id);
        if !config.eula_accepted || !is_eula_accepted(&inst_dir) {
            return Err(anyhow!("Minecraft EULA に同意していないため起動できません"));
        }

        let is_bedrock = config.server_type == ServerType::Bedrock;
        let java_exe = if is_bedrock {
            None
        } else {
            Some(downloader::ensure_java_runtime(config.java_major, Some(&app)).await?)
        };

        // 起動前に管理下の Mod / プラグインを同期（クライアント専用・無効を除外）
        if !is_bedrock {
            let _ = mods::sync_active_mods_for_instance(&instance_id);
        }

        if config.auto_backup
            && (inst_dir.join("world").exists() || inst_dir.join("worlds").exists())
        {
            let id_for_backup = instance_id.clone();
            {
                let mut state = self.inner.lock().await;
                push_and_emit_log(
                    &mut state,
                    &app,
                    &instance_id,
                    "[CraftDock] 自動バックアップを作成中...".to_string(),
                    Some("INFO"),
                );
            }
            let backup_res = tokio::task::spawn_blocking(move || backup::create_backup(&id_for_backup))
                .await
                .context("バックアップタスクが中断されました")?;
            match backup_res {
                Ok(b) => {
                    let mut state = self.inner.lock().await;
                    push_and_emit_log(
                        &mut state,
                        &app,
                        &instance_id,
                        format!("[CraftDock] 自動バックアップ完了: {}", b.filename),
                        Some("INFO"),
                    );
                }
                Err(e) => {
                    return Err(anyhow!("起動前自動バックアップに失敗しました: {}", e));
                }
            }
        }

        update_single_property(&inst_dir, "server-port", &config.port.to_string())?;

        let xmx = config.memory_mb.max(512);
        let xms = xmx.min(1024);

        let mut cmd = if is_bedrock {
            let exe = inst_dir.join("bedrock_server.exe");
            if !exe.is_file() {
                return Err(anyhow!("bedrock_server.exe が見つかりません"));
            }
            let mut c = Command::new(&exe);
            c.current_dir(&inst_dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            #[cfg(target_os = "windows")]
            {
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                c.creation_flags(CREATE_NO_WINDOW);
            }
            c
        } else {
            build_server_command(java_exe.as_deref().unwrap(), &inst_dir, xms, xmx)?
        };
        let mut child = cmd
            .spawn()
            .context("サーバープロセスの起動に失敗しました")?;

        let pid = child.id();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        {
            let mut child_guard = self.child.lock().await;
            *child_guard = Some(child);
        }

        {
            let mut state = self.inner.lock().await;
            state.status = ServerStatus::Starting;
            state.running_instance_id = Some(instance_id.clone());
            state.pid = pid;
            state.started_at = Some(Instant::now());
            state.stdin = stdin;
            state.players.clear();
            state.logs.clear();
            state.fatal_detected_at = None;

            let start_msg = if is_bedrock {
                format!(
                    "[CraftDock] 「{}」を起動中 (Bedrock / UDP {})",
                    config.name, config.port
                )
            } else {
                format!(
                    "[CraftDock] 「{}」を起動中 (Java {} / {}MB / Port {})",
                    config.name, config.java_major, xmx, config.port
                )
            };
            push_and_emit_log(&mut state, &app, &instance_id, start_msg, Some("INFO"));
            let _ = app.emit("server-stats", snapshot_stats(&state, 0.0, 0));
        }

        config.last_started_at = Some(chrono::Utc::now().to_rfc3339());
        let _ = save_instance_config(&config);

        let webhook_url = config
            .discord_webhook_url
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| load_app_config().default_discord_webhook_url);
        let server_name = config.name.clone();
        let server_port = config.port;

        let join_re = Regex::new(r":\s+([A-Za-z0-9_]{1,16}) joined the game").ok();
        let leave_re = Regex::new(r":\s+([A-Za-z0-9_]{1,16}) left the game").ok();
        let bds_join_re = Regex::new(r"Player connected:\s*([^,\r\n]+),").ok();
        let bds_leave_re = Regex::new(r"Player disconnected:\s*([^,\r\n]+),").ok();

        if let Some(out) = stdout {
            let inner_clone = self.inner.clone();
            let app_clone = app.clone();
            let id_clone = instance_id.clone();
            let join_re_clone = join_re.clone();
            let leave_re_clone = leave_re.clone();
            let bds_join_re_clone = bds_join_re.clone();
            let bds_leave_re_clone = bds_leave_re.clone();
            let wh = webhook_url.clone();
            let sname = server_name.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut state = inner_clone.lock().await;
                    let mut stats_changed = false;

                    if state.status == ServerStatus::Starting
                        && (line.contains("Done (") || line.contains("Server started."))
                    {
                        state.status = ServerStatus::Running;
                        stats_changed = true;
                        discord::notify_async(
                            wh.clone(),
                            format!("🟢 **{}** が起動しました (接続: `127.0.0.1:{}`)", sname, server_port),
                        );
                    }
                    if state.fatal_detected_at.is_none() && is_fatal_log_line(&line) {
                        state.fatal_detected_at = Some(Instant::now());
                    }
                    if let Some(re) = &join_re_clone {
                        if let Some(caps) = re.captures(&line) {
                            if let Some(name) = caps.get(1) {
                                let p = name.as_str().to_string();
                                if state.players.insert(p.clone()) {
                                    stats_changed = true;
                                    discord::notify_async(wh.clone(), format!("➕ {} が参加しました", p));
                                }
                            }
                        }
                    }
                    if let Some(re) = &bds_join_re_clone {
                        if let Some(caps) = re.captures(&line) {
                            if let Some(name) = caps.get(1) {
                                let p = name.as_str().trim().to_string();
                                if !p.is_empty() && state.players.insert(p.clone()) {
                                    stats_changed = true;
                                    discord::notify_async(wh.clone(), format!("➕ {} が参加しました", p));
                                }
                            }
                        }
                    }
                    if let Some(re) = &leave_re_clone {
                        if let Some(caps) = re.captures(&line) {
                            if let Some(name) = caps.get(1) {
                                let p = name.as_str().to_string();
                                if state.players.remove(&p) {
                                    stats_changed = true;
                                    discord::notify_async(wh.clone(), format!("➖ {} が退出しました", p));
                                }
                            }
                        }
                    }
                    if let Some(re) = &bds_leave_re_clone {
                        if let Some(caps) = re.captures(&line) {
                            if let Some(name) = caps.get(1) {
                                let p = name.as_str().trim().to_string();
                                if !p.is_empty() && state.players.remove(&p) {
                                    stats_changed = true;
                                    discord::notify_async(wh.clone(), format!("➖ {} が退出しました", p));
                                }
                            }
                        }
                    }

                    push_and_emit_log(&mut state, &app_clone, &id_clone, line, None);
                    if stats_changed {
                        let _ = app_clone.emit("server-stats", snapshot_stats(&state, 0.0, 0));
                    }
                }
            });
        }

        if let Some(err) = stderr {
            let inner_clone = self.inner.clone();
            let app_clone = app.clone();
            let id_clone = instance_id.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut state = inner_clone.lock().await;
                    push_and_emit_log(&mut state, &app_clone, &id_clone, line, Some("WARN"));
                }
            });
        }

        let inner_mon = self.inner.clone();
        let child_mon = self.child.clone();
        let app_mon = app.clone();
        let id_mon = instance_id.clone();
        let wh_stop = webhook_url;
        let sname_stop = server_name;
        tokio::spawn(async move {
            let mut sys = System::new();
            let mut tick: u32 = 0;

            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                tick = tick.wrapping_add(1);

                // 致命的エラー検出から 3 秒経っても終了しない場合は自動で強制終了
                let should_force_kill_fatal = {
                    let state = inner_mon.lock().await;
                    state
                        .fatal_detected_at
                        .is_some_and(|t| t.elapsed() >= Duration::from_secs(3))
                };

                let exit_status = {
                    let mut child_guard = child_mon.lock().await;
                    match child_guard.as_mut() {
                        Some(c) => match c.try_wait() {
                            Ok(Some(status)) => {
                                *child_guard = None;
                                Some(Some(status))
                            }
                            Ok(None) => {
                                if should_force_kill_fatal {
                                    let _ = c.kill().await;
                                    *child_guard = None;
                                    Some(None)
                                } else {
                                    None
                                }
                            }
                            Err(_) => {
                                *child_guard = None;
                                Some(None)
                            }
                        },
                        None => Some(None),
                    }
                };

                if let Some(status_opt) = exit_status {
                    let (msg, crash_summary) = {
                        let mut state = inner_mon.lock().await;
                        let had_fatal = state.fatal_detected_at.is_some();
                        let exit_nonzero = status_opt.map(|s| !s.success()).unwrap_or(false);
                        let is_stopping_intentionally = state.status == ServerStatus::Stopping;

                        let recent_lines: Vec<String> = state
                            .logs
                            .iter()
                            .rev()
                            .take(200)
                            .map(|l| l.line.clone())
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .collect();

                        let summary = if !is_stopping_intentionally && (had_fatal || exit_nonzero) {
                            crash::analyze_crash(&id_mon, &instance_dir(&id_mon), &recent_lines)
                        } else {
                            None
                        };

                        let msg = if had_fatal && status_opt.is_none() {
                            "[CraftDock] 致命的エラーを検出したためプロセスを停止しました".to_string()
                        } else {
                            match status_opt {
                                Some(s) => format!("[CraftDock] サーバーが停止しました ({})", s),
                                None => "[CraftDock] サーバープロセスが終了しました".to_string(),
                            }
                        };

                        state.status = ServerStatus::Stopped;
                        state.running_instance_id = None;
                        state.pid = None;
                        state.started_at = None;
                        state.stdin = None;
                        state.players.clear();
                        state.fatal_detected_at = None;
                        push_and_emit_log(&mut state, &app_mon, &id_mon, msg.clone(), Some("INFO"));
                        let _ = app_mon.emit("server-stats", snapshot_stats(&state, 0.0, 0));
                        (msg, summary)
                    };
                    if let Some(summary) = crash_summary {
                        let _ = app_mon.emit("server-crash", summary);
                    }
                    let _ = msg;
                    discord::notify_async(
                        wh_stop,
                        format!("🔴 **{}** が停止しました", sname_stop),
                    );
                    break;
                }

                if tick % 4 == 0 {
                    let state = inner_mon.lock().await;
                    let (cpu, mem_mb) = if let Some(pid) = state.pid {
                        let target = Pid::from_u32(pid);
                        sys.refresh_processes_specifics(
                            ProcessesToUpdate::Some(&[target]),
                            true,
                            ProcessRefreshKind::nothing().with_cpu().with_memory(),
                        );
                        if let Some(p) = sys.process(target) {
                            (normalize_cpu_percent(p.cpu_usage()), p.memory() / (1024 * 1024))
                        } else {
                            (0.0, 0)
                        }
                    } else {
                        (0.0, 0)
                    };
                    let _ = app_mon.emit("server-stats", snapshot_stats(&state, cpu, mem_mb));
                }
            }
        });

        Ok(())
    }

    pub async fn send_command(&self, app: &AppHandle, command: &str) -> Result<()> {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return Ok(());
        }

        let mut state = self.inner.lock().await;
        if state.status == ServerStatus::Stopped {
            return Err(anyhow!("サーバーが起動していません"));
        }
        let inst_id = state.running_instance_id.clone().unwrap_or_default();

        if let Some(stdin) = state.stdin.as_mut() {
            stdin
                .write_all(format!("{}\n", trimmed).as_bytes())
                .await
                .context("コマンド送信に失敗しました")?;
            stdin.flush().await.context("コマンド送信の反映に失敗しました")?;
            push_and_emit_log(
                &mut state,
                app,
                &inst_id,
                format!("> {}", trimmed),
                Some("INFO"),
            );
            Ok(())
        } else {
            Err(anyhow!("サーバーの標準入力に接続できません"))
        }
    }

    pub async fn stop_server(&self, app: &AppHandle) -> Result<()> {
        {
            let mut state = self.inner.lock().await;
            if state.status == ServerStatus::Stopped {
                return Ok(());
            }
            if state.status != ServerStatus::Stopping {
                state.status = ServerStatus::Stopping;
                let inst_id = state.running_instance_id.clone().unwrap_or_default();
                if let Some(stdin) = state.stdin.as_mut() {
                    let _ = stdin.write_all(b"stop\n").await;
                    let _ = stdin.flush().await;
                }
                push_and_emit_log(
                    &mut state,
                    app,
                    &inst_id,
                    "[CraftDock] stop コマンドを送信しました".to_string(),
                    Some("INFO"),
                );
                let _ = app.emit("server-stats", snapshot_stats(&state, 0.0, 0));
            }
        }

        for _ in 0..60 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let state = self.inner.lock().await;
            if state.status == ServerStatus::Stopped {
                return Ok(());
            }
        }

        Err(anyhow!("30 秒経ってもサーバーが停止しませんでした"))
    }

    pub async fn force_kill_server(&self, app: &AppHandle) -> Result<()> {
        let mut child_guard = self.child.lock().await;
        if let Some(mut child) = child_guard.take() {
            let _ = child.kill().await;
        }
        drop(child_guard);

        let mut state = self.inner.lock().await;
        let inst_id = state.running_instance_id.clone().unwrap_or_default();
        state.status = ServerStatus::Stopped;
        state.running_instance_id = None;
        state.pid = None;
        state.started_at = None;
        state.stdin = None;
        state.players.clear();
        if !inst_id.is_empty() {
            push_and_emit_log(
                &mut state,
                app,
                &inst_id,
                "[CraftDock] 強制終了しました".to_string(),
                Some("WARN"),
            );
        }
        let _ = app.emit("server-stats", snapshot_stats(&state, 0.0, 0));
        Ok(())
    }

    pub async fn restart_server(&self, app: AppHandle, instance_id: String) -> Result<()> {
        if self.is_active().await {
            self.stop_server(&app).await?;
        }
        self.start_server(app, instance_id).await
    }
}
