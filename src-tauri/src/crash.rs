use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use regex::Regex;

use crate::models::CrashReportSummary;

fn find_latest_crash_report(inst_dir: &Path) -> Option<(String, String)> {
    let dir = inst_dir.join("crash-reports");
    if !dir.is_dir() {
        return None;
    }
    let mut best: Option<(SystemTime, String, std::path::PathBuf)> = None;
    for entry in fs::read_dir(&dir).ok()?.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("txt") {
            continue;
        }
        let modified = fs::metadata(&path)
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        if best.as_ref().is_none_or(|(t, _, _)| modified > *t) {
            best = Some((modified, name, path));
        }
    }

    let (modified, name, path) = best?;
    // 古いクラッシュレポートを誤検出しないよう直近 2 分以内のものだけ対象にする
    if let Ok(elapsed) = SystemTime::now().duration_since(modified) {
        if elapsed > Duration::from_secs(120) {
            return None;
        }
    }
    let text = fs::read_to_string(path).ok()?;
    Some((name, text))
}

pub fn analyze_crash_text(
    instance_id: &str,
    crash_file: Option<String>,
    text: &str,
) -> Option<CrashReportSummary> {
    let mod_file_re = Regex::new(r"(?i)Mod File:\s*.*?([^/\\\r\n]+\.jar)").ok()?;
    let failure_re = Regex::new(r"(?i)Failure message:\s*([^\r\n]+(?:\r?\n\s+[^\r\n]+){0,2})").ok()?;
    let desc_re = Regex::new(r"(?i)Description:\s*([^\r\n]+)").ok()?;

    let offending_mod_file = mod_file_re
        .captures(text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string());

    let lower = text.to_ascii_lowercase();

    // 1. クライアント専用 Mod 混入
    if lower.contains("invalid dist dedicated_server")
        || lower.contains("attempted to load class net/minecraft/client/")
    {
        let detail = match &offending_mod_file {
            Some(f) => format!("{} はクライアント専用のためサーバーで起動できません。", f),
            None => "クライアント専用 Mod がサーバーの mods/ に含まれています。".to_string(),
        };
        return Some(CrashReportSummary {
            instance_id: instance_id.to_string(),
            title: "クライアント専用 Mod が含まれています".to_string(),
            detail,
            offending_mod_file,
            is_client_only_error: true,
            crash_file,
        });
    }

    // 2. メモリ不足
    if lower.contains("outofmemoryerror") {
        return Some(CrashReportSummary {
            instance_id: instance_id.to_string(),
            title: "メモリ不足 (OutOfMemoryError)".to_string(),
            detail: "設定タブで割り当てメモリを増やしてください。".to_string(),
            offending_mod_file: None,
            is_client_only_error: false,
            crash_file,
        });
    }

    // 3. ポート競合
    if lower.contains("failed to bind to port") {
        return Some(CrashReportSummary {
            instance_id: instance_id.to_string(),
            title: "ポートが使用中です".to_string(),
            detail: "他のサーバーやアプリが同じポートを使用中です。".to_string(),
            offending_mod_file: None,
            is_client_only_error: false,
            crash_file,
        });
    }

    // 4. Mod 読み込み失敗
    if lower.contains("mod loading has failed")
        || lower.contains("failure message:")
        || lower.contains("missing or unsupported mandatory dependencies")
    {
        let msg = failure_re
            .captures(text)
            .and_then(|c| c.get(1))
            .map(|m| {
                m.as_str()
                    .lines()
                    .map(|l| l.trim())
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_else(|| "Mod の読み込み中にエラーが発生しました。".to_string());
        return Some(CrashReportSummary {
            instance_id: instance_id.to_string(),
            title: "Mod 読み込みエラー".to_string(),
            detail: msg,
            offending_mod_file,
            is_client_only_error: false,
            crash_file,
        });
    }

    // 5. その他クラッシュレポートがある場合
    if crash_file.is_some() {
        let desc = desc_re
            .captures(text)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_else(|| "予期しないエラーで停止しました。".to_string());
        return Some(CrashReportSummary {
            instance_id: instance_id.to_string(),
            title: "サーバーがクラッシュしました".to_string(),
            detail: desc,
            offending_mod_file,
            is_client_only_error: false,
            crash_file,
        });
    }

    None
}

pub fn analyze_crash(
    instance_id: &str,
    inst_dir: &Path,
    recent_logs: &[String],
) -> Option<CrashReportSummary> {
    if let Some((name, text)) = find_latest_crash_report(inst_dir) {
        if let Some(summary) = analyze_crash_text(instance_id, Some(name), &text) {
            return Some(summary);
        }
    }
    let joined = recent_logs.join("\n");
    analyze_crash_text(instance_id, None, &joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_client_only_mod_from_fml_crash() {
        let sample = "\
Description: Mod loading error has occurred
-- MOD oculus --
Details:
\tMod File: /C:/Users/owner/AppData/Local/CraftDock/instances/abc/mods/mekalus-mc1.20.1-1.8.0.1.jar
\tFailure message: Mekalus (Oculus) (oculus) has failed to load correctly
\t\tjava.lang.RuntimeException: Attempted to load class net/minecraft/client/gui/screens/Screen for invalid dist DEDICATED_SERVER
";
        let res = analyze_crash_text("abc", Some("crash.txt".to_string()), sample).unwrap();
        assert!(res.is_client_only_error);
        assert_eq!(
            res.offending_mod_file.as_deref(),
            Some("mekalus-mc1.20.1-1.8.0.1.jar")
        );
        assert_eq!(res.title, "クライアント専用 Mod が含まれています");
    }

    #[test]
    fn detects_oom_and_port_bind_errors() {
        let oom = analyze_crash_text("i", None, "java.lang.OutOfMemoryError: Java heap space").unwrap();
        assert_eq!(oom.title, "メモリ不足 (OutOfMemoryError)");
        assert!(!oom.is_client_only_error);

        let port = analyze_crash_text("i", None, "[Server thread/WARN]: **** FAILED TO BIND TO PORT!").unwrap();
        assert_eq!(port.title, "ポートが使用中です");
    }
}
