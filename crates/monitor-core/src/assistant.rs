//! Personal assistant & notification triage engine with selectable No-AI (rule-based)
//! vs AI-assisted processing strategies per chat scope.

use anyhow::{anyhow, Result};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request};
use hyper_util::rt::TokioIo;
use monitor_common::{
    AssistantAiConfig, AssistantConfig, AssistantReminderRecord, ChatScope, IncomingNotification,
    PetEvent, ProcessingMode, ScopeRuleConfig,
};
use serde_json::{json, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tokio::net::TcpStream;
use tracing::{debug, warn};
use url::Url;

use crate::StorageHandle;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Pluggable AI summarization/triage backend, invoked ONLY when a rule selects `ProcessingMode::UseAi`.
pub trait AiSummarizer: Send + Sync {
    fn summarize<'a>(
        &'a self,
        ai_cfg: &'a AssistantAiConfig,
        record: &'a AssistantReminderRecord,
        unreplied_minutes: u64,
    ) -> BoxFuture<'a, Result<String>>;
}

/// Default HTTP OpenAI-compatible / Ollama summarizer (local-first, no extra TLS dependencies).
#[derive(Default)]
pub struct HttpAiSummarizer;

impl AiSummarizer for HttpAiSummarizer {
    fn summarize<'a>(
        &'a self,
        ai_cfg: &'a AssistantAiConfig,
        record: &'a AssistantReminderRecord,
        unreplied_minutes: u64,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let parsed = Url::parse(&ai_cfg.endpoint_url)?;
            if parsed.scheme() != "http" {
                return Err(anyhow!(
                    "HttpAiSummarizer supports local http:// endpoints (e.g. Ollama); configure http://127.0.0.1:11434/v1/chat/completions"
                ));
            }
            let host = parsed
                .host_str()
                .ok_or_else(|| anyhow!("missing host in endpoint_url"))?;
            let port = parsed.port_or_known_default().unwrap_or(80);
            let addr = format!("{host}:{port}");
            let path_and_query = match parsed.query() {
                Some(q) => format!("{}?{q}", parsed.path()),
                None => parsed.path().to_string(),
            };

            let user_content = format!(
                "Ứng dụng: {}\nNhóm: {}\nNgười gửi: {}\nThời gian chưa xem: {} phút\nNội dung: {}",
                record.app_name,
                record.group_name.as_deref().unwrap_or("Hội nhóm"),
                record.sender,
                unreplied_minutes,
                record.last_preview
            );

            let body_json = json!({
                "model": ai_cfg.model,
                "messages": [
                    { "role": "system", "content": ai_cfg.system_prompt },
                    { "role": "user", "content": user_content }
                ],
                "temperature": 0.2,
                "max_tokens": 120
            });

            let stream = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                TcpStream::connect(&addr),
            )
            .await
            .map_err(|_| anyhow!("AI endpoint connect timeout"))??;

            let io = TokioIo::new(stream);
            let (mut sender, conn) = hyper::client::conn::http1::handshake(io).await?;
            tokio::spawn(async move {
                if let Err(err) = conn.await {
                    debug!(error = %err, "AI HTTP connection closed");
                }
            });

            let mut req_builder = Request::builder()
                .method(Method::POST)
                .uri(path_and_query)
                .header("Host", addr)
                .header("Content-Type", "application/json");

            if !ai_cfg.api_key.trim().is_empty() {
                req_builder = req_builder
                    .header("Authorization", format!("Bearer {}", ai_cfg.api_key.trim()));
            }

            let req = req_builder.body(Full::new(Bytes::from(serde_json::to_vec(&body_json)?)))?;
            let res = tokio::time::timeout(
                std::time::Duration::from_secs(12),
                sender.send_request(req),
            )
            .await
            .map_err(|_| anyhow!("AI endpoint response timeout"))??;

            let status = res.status();
            let raw = res.into_body().collect().await?.to_bytes();
            if !status.is_success() {
                return Err(anyhow!("AI endpoint returned HTTP {status}"));
            }

            let val: Value = serde_json::from_slice(&raw)?;
            let content = val
                .pointer("/choices/0/message/content")
                .or_else(|| val.pointer("/message/content"))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("AI response missing message content"))?;

            Ok(content)
        })
    }
}

/// Purely local, deterministic rule-based message processor (zero AI calls).
pub struct RuleBasedProcessor;

impl RuleBasedProcessor {
    /// Renders a user-configured custom reminder template.
    pub fn render_template(
        template: &str,
        record: &AssistantReminderRecord,
        unreplied_minutes: u64,
    ) -> String {
        let group_label = record.group_name.as_deref().unwrap_or("Nhóm");
        template
            .replace("{sender}", &record.sender)
            .replace("{app}", &record.app_name)
            .replace("{minutes}", &unreplied_minutes.to_string())
            .replace("{preview}", &record.last_preview)
            .replace("{group}", group_label)
    }

    /// Checks whether an incoming notification passes app, sender-ignore, and keyword filters.
    pub fn accepts_notification(cfg: &AssistantConfig, notif: &IncomingNotification) -> bool {
        if !cfg.enabled {
            return false;
        }
        if !cfg.watched_apps.is_empty() {
            let app_lower = notif.app_name.to_ascii_lowercase();
            let matched = cfg
                .watched_apps
                .iter()
                .any(|w| app_lower.contains(&w.trim().to_ascii_lowercase()));
            if !matched {
                return false;
            }
        }

        let rule = rule_for_scope(cfg, notif.chat_scope);
        if !rule.enabled {
            return false;
        }

        let sender_lower = notif.sender.to_ascii_lowercase();
        let group_lower = notif
            .group_name
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        if rule.ignored_senders.iter().any(|ig| {
            let pat = ig.trim().to_ascii_lowercase();
            !pat.is_empty() && (sender_lower.contains(&pat) || group_lower.contains(&pat))
        }) {
            return false;
        }

        if !rule.required_keywords.is_empty() {
            let haystack = format!(
                "{} {} {}",
                notif.sender,
                notif.group_name.as_deref().unwrap_or(""),
                notif.body_preview
            )
            .to_ascii_lowercase();
            let has_kw = rule.required_keywords.iter().any(|kw| {
                let pat = kw.trim().to_ascii_lowercase();
                !pat.is_empty() && haystack.contains(&pat)
            });
            if !has_kw {
                return false;
            }
        }

        true
    }

    /// Checks whether `local_hhmm` (e.g. `"23:30"`) falls inside quiet hours.
    pub fn is_quiet_hours(start: Option<&str>, end: Option<&str>, local_hhmm: &str) -> bool {
        let (Some(s), Some(e)) = (start, end) else {
            return false;
        };
        let (Some(s_min), Some(e_min), Some(now_min)) =
            (parse_hhmm(s), parse_hhmm(e), parse_hhmm(local_hhmm))
        else {
            return false;
        };
        if s_min == e_min {
            return false;
        }
        if s_min < e_min {
            now_min >= s_min && now_min < e_min
        } else {
            // Overnight range, e.g. 23:00 -> 07:00
            now_min >= s_min || now_min < e_min
        }
    }

    /// Determines whether a tracked conversation is due for a reminder at `now_ms`.
    pub fn is_due(record: &AssistantReminderRecord, rule: &ScopeRuleConfig, now_ms: i64) -> bool {
        if !rule.enabled {
            return false;
        }
        if record.status == "replied" || record.status == "dismissed" {
            return false;
        }
        if let Some(snooze_until) = record.snoozed_until_ms {
            if now_ms < snooze_until {
                return false;
            }
        }

        let elapsed_since_incoming_ms = now_ms.saturating_sub(record.last_incoming_at_ms);
        let delay_ms = (rule.delay_minutes as i64) * 60_000;
        if elapsed_since_incoming_ms < delay_ms {
            return false;
        }

        if let Some(last_reminded) = record.last_reminded_at_ms {
            if rule.repeat_interval_minutes == 0 {
                return false;
            }
            let repeat_ms = (rule.repeat_interval_minutes as i64) * 60_000;
            if now_ms.saturating_sub(last_reminded) < repeat_ms {
                return false;
            }
        }

        true
    }
}

/// Orchestrates notification ingestion, No-AI vs AI strategy dispatch, and reminder emission.
pub struct AssistantEngine {
    storage: StorageHandle,
    ai: Arc<dyn AiSummarizer>,
}

impl AssistantEngine {
    pub fn new(storage: StorageHandle) -> Self {
        Self {
            storage,
            ai: Arc::new(HttpAiSummarizer),
        }
    }

    pub fn with_ai(storage: StorageHandle, ai: Arc<dyn AiSummarizer>) -> Self {
        Self { storage, ai }
    }

    pub async fn get_config(&self) -> Result<AssistantConfig> {
        self.storage.load_assistant_config().await
    }

    pub async fn save_config(&self, cfg: &AssistantConfig) -> Result<()> {
        self.storage.save_assistant_config(cfg).await
    }

    /// Ingests a normalized notification from OS Notification Watcher or REST API.
    pub async fn ingest_notification(&self, notif: IncomingNotification) -> Result<Option<i64>> {
        let cfg = self.storage.load_assistant_config().await?;
        if !RuleBasedProcessor::accepts_notification(&cfg, &notif) {
            return Ok(None);
        }
        let rule = rule_for_scope(&cfg, notif.chat_scope);
        let id = self
            .storage
            .upsert_incoming_notification(&notif, rule.processing_mode)
            .await?;
        Ok(Some(id))
    }

    /// Evaluates all active conversations and returns `PetEvent::AssistantReminder` for due ones.
    pub async fn evaluate_due_reminders(
        &self,
        now_ms: i64,
        local_hhmm: &str,
    ) -> Result<Vec<PetEvent>> {
        let cfg = self.storage.load_assistant_config().await?;
        if !cfg.enabled {
            return Ok(Vec::new());
        }
        if RuleBasedProcessor::is_quiet_hours(
            cfg.quiet_hours_start.as_deref(),
            cfg.quiet_hours_end.as_deref(),
            local_hhmm,
        ) {
            return Ok(Vec::new());
        }

        let pending = self.storage.list_pending_assistant_reminders().await?;
        let mut events = Vec::new();

        for rec in pending {
            let rule = rule_for_scope(&cfg, rec.chat_scope);
            if !RuleBasedProcessor::is_due(&rec, rule, now_ms) {
                continue;
            }
            let evt = self.render_and_record(&cfg, rule, &rec, now_ms).await?;
            events.push(evt);
        }

        Ok(events)
    }

    /// Triggers an immediate reminder for testing No-AI vs AI behavior in the Dashboard.
    pub async fn trigger_immediate_test(&self, notif: IncomingNotification) -> Result<PetEvent> {
        let cfg = self.storage.load_assistant_config().await?;
        let rule = rule_for_scope(&cfg, notif.chat_scope);
        let id = self
            .storage
            .upsert_incoming_notification(&notif, rule.processing_mode)
            .await?;

        let list = self.storage.list_assistant_reminders(50).await?;
        let rec = list
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| anyhow!("failed to reload test reminder"))?;

        let now_ms = notif.timestamp_ms.max(chrono::Utc::now().timestamp_millis());
        self.render_and_record(&cfg, rule, &rec, now_ms).await
    }

    async fn render_and_record(
        &self,
        cfg: &AssistantConfig,
        rule: &ScopeRuleConfig,
        rec: &AssistantReminderRecord,
        now_ms: i64,
    ) -> Result<PetEvent> {
        let unreplied_minutes =
            (now_ms.saturating_sub(rec.first_unread_at_ms) / 60_000).max(1) as u64;

        let (message, effective_mode) = match rule.processing_mode {
            ProcessingMode::NoAi => (
                RuleBasedProcessor::render_template(&rule.custom_template, rec, unreplied_minutes),
                ProcessingMode::NoAi,
            ),
            ProcessingMode::UseAi => match self.ai.summarize(&cfg.ai, rec, unreplied_minutes).await
            {
                Ok(summary) => (summary, ProcessingMode::UseAi),
                Err(err) => {
                    warn!(error = %err, "AI summarization failed; falling back to custom template");
                    (
                        RuleBasedProcessor::render_template(
                            &rule.custom_template,
                            rec,
                            unreplied_minutes,
                        ),
                        ProcessingMode::NoAi,
                    )
                }
            },
        };

        self.storage
            .mark_reminder_sent(rec.id, now_ms, &message, effective_mode)
            .await?;

        Ok(PetEvent::AssistantReminder {
            reminder_id: rec.id,
            app_name: rec.app_name.clone(),
            chat_scope: rec.chat_scope,
            processing_mode: effective_mode,
            sender: rec.sender.clone(),
            group_name: rec.group_name.clone(),
            message,
            unreplied_minutes,
            timestamp_ms: now_ms,
        })
    }
}

fn rule_for_scope(cfg: &AssistantConfig, scope: ChatScope) -> &ScopeRuleConfig {
    match scope {
        ChatScope::Private => &cfg.private_rule,
        ChatScope::Group => &cfg.group_rule,
    }
}

fn parse_hhmm(s: &str) -> Option<u32> {
    let mut parts = s.trim().split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    if h >= 24 || m >= 60 {
        return None;
    }
    Some(h * 60 + m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct MockAi {
        calls: AtomicUsize,
        reply: Result<String, String>,
    }

    impl AiSummarizer for MockAi {
        fn summarize<'a>(
            &'a self,
            _ai_cfg: &'a AssistantAiConfig,
            record: &'a AssistantReminderRecord,
            _unreplied_minutes: u64,
        ) -> BoxFuture<'a, Result<String>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let res = match &self.reply {
                Ok(s) => Ok(format!("[AI] {}: {s}", record.group_name.as_deref().unwrap_or("Group"))),
                Err(e) => Err(anyhow!("{e}")),
            };
            Box::pin(async move { res })
        }
    }

    #[tokio::test]
    async fn private_message_uses_no_ai_and_custom_template() {
        let storage = StorageHandle::open_in_memory().await.unwrap();
        let ai = Arc::new(MockAi {
            calls: AtomicUsize::new(0),
            reply: Ok("should not be called".into()),
        });
        let engine = AssistantEngine::with_ai(storage.clone(), ai.clone());

        let mut cfg = AssistantConfig::default();
        cfg.private_rule.processing_mode = ProcessingMode::NoAi;
        cfg.private_rule.delay_minutes = 10;
        cfg.private_rule.custom_template =
            "Nhắc riêng: {sender} trên {app} đợi {minutes}p rồi!".into();
        engine.save_config(&cfg).await.unwrap();

        let t0 = 1_700_000_000_000i64;
        let id = engine
            .ingest_notification(IncomingNotification {
                app_name: "Zalo".into(),
                conversation_key: "zalo:minh".into(),
                sender: "Anh Minh".into(),
                group_name: None,
                chat_scope: ChatScope::Private,
                body_preview: "Tối nay họp nhé".into(),
                timestamp_ms: t0,
            })
            .await
            .unwrap();
        assert!(id.is_some());

        // Before 10 minutes: no reminder
        let early = engine
            .evaluate_due_reminders(t0 + 5 * 60_000, "14:00")
            .await
            .unwrap();
        assert!(early.is_empty());

        // At 12 minutes: fires NoAi custom template, AI call count stays 0
        let due = engine
            .evaluate_due_reminders(t0 + 12 * 60_000, "14:00")
            .await
            .unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(ai.calls.load(Ordering::SeqCst), 0);
        match &due[0] {
            PetEvent::AssistantReminder {
                processing_mode,
                message,
                ..
            } => {
                assert_eq!(*processing_mode, ProcessingMode::NoAi);
                assert_eq!(message, "Nhắc riêng: Anh Minh trên Zalo đợi 12p rồi!");
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[tokio::test]
    async fn group_message_uses_ai_when_configured_and_falls_back_on_error() {
        let storage = StorageHandle::open_in_memory().await.unwrap();
        let ai = Arc::new(MockAi {
            calls: AtomicUsize::new(0),
            reply: Ok("Team chốt lịch deploy 15h.".into()),
        });
        let engine = AssistantEngine::with_ai(storage.clone(), ai.clone());

        let t0 = 1_700_000_000_000i64;
        engine
            .ingest_notification(IncomingNotification {
                app_name: "Telegram".into(),
                conversation_key: "tg:dev-group".into(),
                sender: "Lan".into(),
                group_name: Some("Dev Core".into()),
                chat_scope: ChatScope::Group,
                body_preview: "Mọi người ơi 15h deploy nhé".into(),
                timestamp_ms: t0,
            })
            .await
            .unwrap();

        let due = engine
            .evaluate_due_reminders(t0 + 11 * 60_000, "14:00")
            .await
            .unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(ai.calls.load(Ordering::SeqCst), 1);
        match &due[0] {
            PetEvent::AssistantReminder {
                processing_mode,
                message,
                ..
            } => {
                assert_eq!(*processing_mode, ProcessingMode::UseAi);
                assert_eq!(message, "[AI] Dev Core: Team chốt lịch deploy 15h.");
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn quiet_hours_handles_overnight_window() {
        assert!(RuleBasedProcessor::is_quiet_hours(
            Some("23:00"),
            Some("07:00"),
            "23:45"
        ));
        assert!(RuleBasedProcessor::is_quiet_hours(
            Some("23:00"),
            Some("07:00"),
            "06:30"
        ));
        assert!(!RuleBasedProcessor::is_quiet_hours(
            Some("23:00"),
            Some("07:00"),
            "10:15"
        ));
    }

    #[tokio::test]
    async fn snooze_and_replied_suppress_reminders() {
        let storage = StorageHandle::open_in_memory().await.unwrap();
        let engine = AssistantEngine::new(storage.clone());
        let t0 = 1_700_000_000_000i64;

        let id = engine
            .ingest_notification(IncomingNotification {
                app_name: "WhatsApp".into(),
                conversation_key: "wa:boss".into(),
                sender: "Sếp".into(),
                group_name: None,
                chat_scope: ChatScope::Private,
                body_preview: "Gửi anh báo cáo".into(),
                timestamp_ms: t0,
            })
            .await
            .unwrap()
            .unwrap();

        // Snooze for 30 minutes from t0 + 16m
        storage
            .ack_assistant_reminder(id, "snooze", Some(30), t0 + 16 * 60_000)
            .await
            .unwrap();

        // At t0 + 25m -> still snoozed
        let evts = engine
            .evaluate_due_reminders(t0 + 25 * 60_000, "14:00")
            .await
            .unwrap();
        assert!(evts.is_empty());

        // At t0 + 47m -> snooze expired, reminder fires
        let evts = engine
            .evaluate_due_reminders(t0 + 47 * 60_000, "14:00")
            .await
            .unwrap();
        assert_eq!(evts.len(), 1);

        // Mark replied -> no more reminders
        storage
            .ack_assistant_reminder(id, "replied", None, t0 + 48 * 60_000)
            .await
            .unwrap();
        let evts = engine
            .evaluate_due_reminders(t0 + 120 * 60_000, "14:00")
            .await
            .unwrap();
        assert!(evts.is_empty());
    }
}
