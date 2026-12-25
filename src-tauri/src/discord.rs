use std::time::Duration;

use anyhow::{Context, Result, anyhow};

pub async fn send_webhook(url: &str, content: &str) -> Result<()> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("Webhook URL が未設定です"));
    }
    if !trimmed.starts_with("https://discord.com/api/webhooks/")
        && !trimmed.starts_with("https://discordapp.com/api/webhooks/")
        && !trimmed.starts_with("https://ptb.discord.com/api/webhooks/")
        && !trimmed.starts_with("https://canary.discord.com/api/webhooks/")
    {
        return Err(anyhow!("有効な Discord Webhook URL を入力してください"));
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .context("HTTP クライアントの初期化に失敗しました")?;

    let payload = serde_json::json!({ "content": content });
    client
        .post(trimmed)
        .json(&payload)
        .send()
        .await
        .context("Discord への送信に失敗しました")?
        .error_for_status()
        .context("Discord Webhook がエラーを返しました")?;

    Ok(())
}

pub fn notify_async(url: Option<String>, content: String) {
    let Some(webhook_url) = url else { return };
    if webhook_url.trim().is_empty() {
        return;
    }
    tokio::spawn(async move {
        let _ = send_webhook(&webhook_url, &content).await;
    });
}
