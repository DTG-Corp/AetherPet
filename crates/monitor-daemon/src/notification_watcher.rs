//! Legal, read-only OS Notification Watcher + background reminder scheduler.
//!
//! On macOS, polls the local Notification Center SQLite store (`db2/db`) in read-only mode
//! when Full Disk Access is available, and also works seamlessly with `/api/assistant/ingest`
//! (e.g. Apple Shortcuts or local bridges) on all platforms.

use chrono::Local;
use monitor_common::{ChatScope, IncomingNotification, PetEvent};
use monitor_core::AssistantEngine;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};
use tracing::{debug, info};

#[derive(Debug, Clone, Serialize)]
pub struct WatcherStatus {
    pub platform: String,
    pub mode: String,
    pub available: bool,
    pub detail: String,
    pub last_poll_ms: Option<i64>,
    pub ingested_count: u64,
}

impl Default for WatcherStatus {
    fn default() -> Self {
        Self {
            platform: std::env::consts::OS.to_string(),
            mode: "notification_center_readonly".to_string(),
            available: false,
            detail: "Initializing...".to_string(),
            last_poll_ms: None,
            ingested_count: 0,
        }
    }
}

/// Maps a macOS bundle identifier or raw app name to a friendly app label.
pub fn normalize_app_name(app_id: &str) -> String {
    let lower = app_id.to_ascii_lowercase();
    if lower.contains("zalo") {
        "Zalo".to_string()
    } else if lower.contains("telegram") {
        "Telegram".to_string()
    } else if lower.contains("whatsapp") {
        "WhatsApp".to_string()
    } else if lower.contains("slack") {
        "Slack".to_string()
    } else if lower.contains("messenger") || lower.contains("facebook.archon") {
        "Messenger".to_string()
    } else if lower.contains("discord") {
        "Discord".to_string()
    } else if lower.contains("safari") {
        "Safari".to_string()
    } else if lower.contains("chrome") {
        "Google Chrome".to_string()
    } else if lower.contains("edgemac") || lower.contains("microsoft edge") {
        "Microsoft Edge".to_string()
    } else if lower.contains("thebrowser.browser") || lower == "arc" {
        "Arc".to_string()
    } else if lower.contains("outlook") {
        "Microsoft Outlook".to_string()
    } else {
        app_id.to_string()
    }
}

fn is_browser_app(app_name: &str) -> bool {
    matches!(
        app_name,
        "Safari" | "Google Chrome" | "Microsoft Edge" | "Arc"
    )
}

fn looks_like_web_domain(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    !lower.contains(' ')
        && (lower.ends_with(".com")
            || lower.ends_with(".org")
            || lower.ends_with(".net")
            || lower.ends_with(".io")
            || lower.ends_with(".vn")
            || lower.ends_with(".co"))
}

/// Detects web/social feed notifications from browsers (e.g. Facebook via Safari)
/// so they are not misclassified as 1-on-1 private chat DMs.
fn detect_browser_social_or_feed(
    app_name: &str,
    title: &str,
    sub: Option<&str>,
    body: &str,
) -> Option<(String, String)> {
    if !is_browser_app(app_name) {
        return None;
    }

    let title_t = title.trim();
    let title_lower = title_t.to_ascii_lowercase();
    let sub_lower = sub.unwrap_or("").to_ascii_lowercase();
    let body_lower = body.to_ascii_lowercase();

    let is_messenger = title_lower.contains("messenger") || sub_lower.contains("messenger");
    if is_messenger {
        return None;
    }

    let is_facebook = title_lower.contains("facebook")
        || sub_lower.contains("facebook")
        || body_lower.contains("facebook");

    if is_facebook {
        let sender = if !title_t.is_empty() {
            title_t.to_string()
        } else {
            "Facebook".to_string()
        };
        return Some((sender, "Facebook".to_string()));
    }

    if let Some(s) = sub {
        if looks_like_web_domain(s) {
            let sender = if !title_t.is_empty() {
                title_t.to_string()
            } else {
                s.to_string()
            };
            return Some((sender, s.to_string()));
        }
    }

    None
}

/// Classifies a notification into `Private` vs `Group` and builds an `IncomingNotification`.
pub fn classify_notification(
    app_id: &str,
    title: &str,
    subtitle: Option<&str>,
    body: &str,
    timestamp_ms: i64,
) -> IncomingNotification {
    let app_name = normalize_app_name(app_id);
    let sub = subtitle.map(str::trim).filter(|s| !s.is_empty());

    let (chat_scope, sender, group_name) =
        if let Some((sender, site_group)) = detect_browser_social_or_feed(&app_name, title, sub, body)
        {
            (ChatScope::Group, sender, Some(site_group))
        } else if let Some(s) = sub {
            // Group notifications on macOS typically carry group name in title/subtitle.
            (ChatScope::Group, s.to_string(), Some(title.trim().to_string()))
        } else if title.contains("•") || title.contains(" | ") || title.to_ascii_lowercase().contains("nhóm") {
            (
                ChatScope::Group,
                title.trim().to_string(),
                Some(title.trim().to_string()),
            )
        } else {
            (ChatScope::Private, title.trim().to_string(), None)
        };

    let conv_target = group_name.as_deref().unwrap_or(&sender);
    let conversation_key = format!(
        "{}:{}:{}",
        app_name.to_ascii_lowercase(),
        match chat_scope {
            ChatScope::Private => "private",
            ChatScope::Group => "group",
        },
        conv_target.to_ascii_lowercase()
    );

    IncomingNotification {
        app_name,
        conversation_key,
        sender,
        group_name,
        chat_scope,
        body_preview: body.trim().chars().take(240).collect(),
        timestamp_ms,
    }
}

/// Spawns the background reminder evaluator + legal macOS Notification Watcher.
pub fn spawn_assistant_tasks(
    assistant: Arc<AssistantEngine>,
    event_tx: broadcast::Sender<PetEvent>,
    watcher_status: Arc<Mutex<WatcherStatus>>,
) {
    // 1. Background reminder evaluator (every 15 seconds)
    let eval_assistant = assistant.clone();
    let eval_tx = event_tx.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(15));
        loop {
            interval.tick().await;
            let now = Local::now();
            let now_ms = now.timestamp_millis();
            let local_hhmm = now.format("%H:%M").to_string();

            match eval_assistant.evaluate_due_reminders(now_ms, &local_hhmm).await {
                Ok(events) => {
                    for evt in events {
                        let _ = eval_tx.send(evt);
                    }
                }
                Err(err) => {
                    debug!(error = %err, "assistant reminder evaluation failed");
                }
            }
        }
    });

    // 2. Legal OS Notification Center Watcher
    tokio::spawn(async move {
        run_notification_watcher_loop(assistant, watcher_status).await;
    });
}

async fn run_notification_watcher_loop(
    assistant: Arc<AssistantEngine>,
    watcher_status: Arc<Mutex<WatcherStatus>>,
) {
    #[cfg(not(target_os = "macos"))]
    {
        let mut st = watcher_status.lock().await;
        st.available = false;
        st.mode = "ingest_api".to_string();
        st.detail = "OS Notification Center DB polling is macOS-only; use /api/assistant/ingest.".to_string();
        let _ = assistant;
        return;
    }

    #[cfg(target_os = "macos")]
    {
        let db_path = match resolve_macos_notification_db() {
            Some(p) => p,
            None => {
                let mut st = watcher_status.lock().await;
                st.available = false;
                st.detail = "macOS Notification Center database not found; use /api/assistant/ingest or Apple Shortcuts.".to_string();
                return;
            }
        };

        info!(path = %db_path.display(), "Starting read-only macOS Notification Watcher");
        let mut last_seen_rec_id: i64 = query_max_record_id(&db_path).unwrap_or(0);
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));

        loop {
            interval.tick().await;
            let cfg = match assistant.get_config().await {
                Ok(c) => c,
                Err(_) => continue,
            };
            if !cfg.enabled || !cfg.notification_watcher_enabled {
                let mut st = watcher_status.lock().await;
                st.detail = "Paused by user settings.".to_string();
                continue;
            }

            let now_ms = chrono::Utc::now().timestamp_millis();
            match poll_macos_notifications(&db_path, last_seen_rec_id) {
                Ok(rows) => {
                    let mut newly_ingested = 0u64;
                    for row in rows {
                        if row.rec_id > last_seen_rec_id {
                            last_seen_rec_id = row.rec_id;
                        }
                        let notif = classify_notification(
                            &row.app_identifier,
                            &row.title,
                            row.subtitle.as_deref(),
                            &row.body,
                            now_ms,
                        );
                        if let Ok(Some(_)) = assistant.ingest_notification(notif).await {
                            newly_ingested += 1;
                        }
                    }
                    let mut st = watcher_status.lock().await;
                    st.available = true;
                    st.last_poll_ms = Some(now_ms);
                    st.ingested_count += newly_ingested;
                    st.detail = "Active (macOS Notification Center read-only)".to_string();
                }
                Err(err) => {
                    let mut st = watcher_status.lock().await;
                    st.available = false;
                    st.last_poll_ms = Some(now_ms);
                    st.detail = format!(
                        "Cannot read Notification DB ({err}). Grant Full Disk Access or use /api/assistant/ingest."
                    );
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
struct MacNotificationRow {
    rec_id: i64,
    app_identifier: String,
    title: String,
    subtitle: Option<String>,
    body: String,
}

#[cfg(target_os = "macos")]
fn resolve_macos_notification_db() -> Option<PathBuf> {
    if let Ok(out) = std::process::Command::new("getconf")
        .arg("DARWIN_USER_DIR")
        .output()
    {
        if out.status.success() {
            let dir = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let candidate = PathBuf::from(dir).join("com.apple.notificationcenter/db2/db");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn query_max_record_id(db_path: &PathBuf) -> Result<i64, String> {
    let out = std::process::Command::new("sqlite3")
        .arg("-readonly")
        .arg(db_path)
        .arg("SELECT COALESCE(MAX(rec_id), 0) FROM record;")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<i64>()
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn poll_macos_notifications(
    db_path: &PathBuf,
    after_rec_id: i64,
) -> Result<Vec<MacNotificationRow>, String> {
    let sql = format!(
        "SELECT r.rec_id, a.identifier, hex(r.data) AS hex_data \
         FROM record r JOIN app a ON r.app_id = a.app_id \
         WHERE r.rec_id > {after_rec_id} ORDER BY r.rec_id ASC LIMIT 25;"
    );
    let out = std::process::Command::new("sqlite3")
        .arg("-readonly")
        .arg("-json")
        .arg(db_path)
        .arg(&sql)
        .output()
        .map_err(|e| e.to_string())?;

    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }

    let raw_json = String::from_utf8_lossy(&out.stdout);
    if raw_json.trim().is_empty() {
        return Ok(Vec::new());
    }
    let items: Vec<serde_json::Value> =
        serde_json::from_str(&raw_json).map_err(|e| e.to_string())?;

    let mut rows = Vec::new();
    for item in items {
        let rec_id = item.get("rec_id").and_then(|v| v.as_i64()).unwrap_or(0);
        let app_identifier = item
            .get("identifier")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let hex_data = item
            .get("hex_data")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        let (title, subtitle, body) = decode_bplist_notification_fields(hex_data)
            .unwrap_or_else(|| (app_identifier.clone(), None, String::new()));

        rows.push(MacNotificationRow {
            rec_id,
            app_identifier,
            title,
            subtitle,
            body,
        });
    }
    Ok(rows)
}

#[cfg(target_os = "macos")]
fn decode_bplist_notification_fields(hex_data: &str) -> Option<(String, Option<String>, String)> {
    let bytes = hex_to_bytes(hex_data)?;
    let mut child = std::process::Command::new("plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    use std::io::Write;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&bytes);
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let req = val.get("req").unwrap_or(&val);
    let title = req
        .get("titl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let subtitle = req
        .get("subt")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());
    let body = req
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Some((title, subtitle, body))
}

#[cfg(target_os = "macos")]
fn hex_to_bytes(hex: &str) -> Option<Vec<u8>> {
    if hex.len() % 2 != 0 {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_private_vs_group_notifications() {
        let priv_n = classify_notification(
            "com.vng.zalo",
            "Nguyễn Văn A",
            None,
            "Chiều nay cafe không?",
            1000,
        );
        assert_eq!(priv_n.app_name, "Zalo");
        assert_eq!(priv_n.chat_scope, ChatScope::Private);
        assert_eq!(priv_n.sender, "Nguyễn Văn A");
        assert_eq!(priv_n.group_name, None);

        let grp_n = classify_notification(
            "ru.keepcoder.Telegram",
            "AetherPet Dev Group",
            Some("Minh"),
            "Đã push PR mới",
            2000,
        );
        assert_eq!(grp_n.app_name, "Telegram");
        assert_eq!(grp_n.chat_scope, ChatScope::Group);
        assert_eq!(grp_n.sender, "Minh");
        assert_eq!(grp_n.group_name.as_deref(), Some("AetherPet Dev Group"));

        let safari_fb_no_sub = classify_notification(
            "com.apple.Safari",
            "Facebook",
            None,
            "Alice commented on your post",
            3000,
        );
        assert_eq!(safari_fb_no_sub.app_name, "Safari");
        assert_eq!(safari_fb_no_sub.chat_scope, ChatScope::Group);
        assert_eq!(safari_fb_no_sub.group_name.as_deref(), Some("Facebook"));

        let safari_fb_domain = classify_notification(
            "com.apple.Safari",
            "Alice",
            Some("facebook.com"),
            "liked your photo",
            4000,
        );
        assert_eq!(safari_fb_domain.app_name, "Safari");
        assert_eq!(safari_fb_domain.chat_scope, ChatScope::Group);
        assert_eq!(safari_fb_domain.sender, "Alice");
        assert_eq!(safari_fb_domain.group_name.as_deref(), Some("Facebook"));
    }
}
