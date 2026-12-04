//! Shared data models, IPC event contracts, and eBPF ABI structs for AetherPet.

use serde::{Deserialize, Serialize};

/// Target LLM provider domains for selective interception and provider identification.
pub const TARGET_LLM_DOMAINS: &[&str] = &[
    "api.openai.com",
    "api.anthropic.com",
    "generativelanguage.googleapis.com",
    "api.x.ai",
    "api.groq.com",
    "openrouter.ai",
    "api.together.xyz",
    "api.mistral.ai",
    "api.deepseek.com",
    "api.fireworks.ai",
    "api.perplexity.ai",
    "localhost",
    "127.0.0.1",
];

/// Direction of captured TLS or HTTP traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Direction {
    OutboundRequest = 0,
    InboundResponse = 1,
}

/// Raw decrypted TLS or HTTP payload chunk emitted by OS-specific collectors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawTlsChunk {
    pub pid: u32,
    pub process_name: String,
    pub container_name: Option<String>,
    /// Unique connection identifier (typically `(pid as u64) << 32 | ssl_ptr_or_port`).
    pub connection_id: u64,
    pub direction: Direction,
    pub timestamp_ns: u64,
    pub payload: Vec<u8>,
}

impl RawTlsChunk {
    /// Builds a deterministic connection ID from a process ID and a 32-bit socket/pointer tag.
    #[inline]
    pub fn make_connection_id(pid: u32, tag: u64) -> u64 {
        ((pid as u64) << 32) | (tag & 0xFFFF_FFFF)
    }
}

/// Maximum payload bytes per single eBPF RingBuf event (16 KiB).
pub const EBPF_MAX_CHUNK_BYTES: usize = 16 * 1024;

/// Fixed-size C-ABI header written into the Linux eBPF RingBuf before payload bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct EbpfTlsEventHeader {
    pub pid: u32,
    pub tgid: u32,
    pub direction: u8,
    pub _pad: [u8; 3],
    pub payload_len: u32,
    pub ssl_ptr: u64,
    pub cgroup_id: u64,
    pub timestamp_ns: u64,
}

/// Supported LLM API providers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmProvider {
    OpenAi,
    Anthropic,
    GoogleGemini,
    XaiGrok,
    Groq,
    OpenRouter,
    DeepSeek,
    Ollama,
    Unknown(String),
}

impl LlmProvider {
    /// Infers the LLM provider from an HTTP `Host` header or URL host.
    pub fn from_host(host: &str) -> Self {
        let host_lower = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
        match host_lower.as_str() {
            "api.openai.com" => Self::OpenAi,
            "api.anthropic.com" => Self::Anthropic,
            "generativelanguage.googleapis.com" => Self::GoogleGemini,
            "api.x.ai" => Self::XaiGrok,
            "api.groq.com" => Self::Groq,
            "openrouter.ai" => Self::OpenRouter,
            "api.deepseek.com" => Self::DeepSeek,
            "localhost" | "127.0.0.1" => Self::Ollama,
            other => Self::Unknown(other.to_string()),
        }
    }

    /// Returns a human-readable provider label for the UI.
    pub fn display_name(&self) -> &str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::GoogleGemini => "Gemini",
            Self::XaiGrok => "xAI Grok",
            Self::Groq => "Groq",
            Self::OpenRouter => "OpenRouter",
            Self::DeepSeek => "DeepSeek",
            Self::Ollama => "Ollama",
            Self::Unknown(name) => name.as_str(),
        }
    }
}

/// Reason an observability or safety alert was triggered.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertReason {
    HighCost,
    LoopDetected,
    RateLimit,
}

/// Real-time events streamed from `monitor-daemon` to `pet-ui` over local IPC / WebSocket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PetEvent {
    ConnectionStarted {
        connection_id: u64,
        pid: u32,
        process_name: String,
        container_name: Option<String>,
        provider: LlmProvider,
        model: String,
        timestamp_ms: i64,
    },
    TokenChunkReceived {
        connection_id: u64,
        delta_tokens: u32,
        current_tps: f64,
        text_preview: Option<String>,
    },
    RequestCompleted {
        connection_id: u64,
        prompt_tokens: u32,
        completion_tokens: u32,
        cost_usd: f64,
        ttft_ms: u64,
        total_ms: u64,
    },
    AlertTriggered {
        reason: AlertReason,
        message: String,
    },
    StatusChanged {
        paused: bool,
        collector_mode: String,
        active_connections: usize,
    },
    AssistantReminder {
        reminder_id: i64,
        app_name: String,
        chat_scope: ChatScope,
        processing_mode: ProcessingMode,
        sender: String,
        group_name: Option<String>,
        message: String,
        unreplied_minutes: u64,
        timestamp_ms: i64,
    },
    AssistantReminderAcked {
        reminder_id: i64,
        action: String,
    },
}

/// Scope of an incoming message or notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatScope {
    Private,
    Group,
}

/// Processing strategy selected by the user: strictly local rules (no AI) or AI-assisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessingMode {
    NoAi,
    UseAi,
}

/// Per-scope rule configuration for reminder timing, templates, and conditions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScopeRuleConfig {
    pub enabled: bool,
    pub processing_mode: ProcessingMode,
    /// Minutes to wait after an incoming message before triggering a reminder.
    pub delay_minutes: u32,
    /// Minimum minutes between repeated reminders for the same conversation (0 = remind once).
    pub repeat_interval_minutes: u32,
    /// Custom template used in `NoAi` mode (or as fallback if AI is disabled/unavailable).
    /// Supported placeholders: `{sender}`, `{app}`, `{minutes}`, `{preview}`, `{group}`.
    pub custom_template: String,
    /// Optional keyword filter (case-insensitive). If non-empty, only matching messages trigger.
    pub required_keywords: Vec<String>,
    /// Senders or group names to ignore (case-insensitive substring match).
    pub ignored_senders: Vec<String>,
}

/// Optional AI configuration used only when a scope has `ProcessingMode::UseAi`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssistantAiConfig {
    /// OpenAI-compatible or Ollama `/api/chat` or `/v1/chat/completions` base URL.
    pub endpoint_url: String,
    pub model: String,
    #[serde(default)]
    pub api_key: String,
    /// System prompt instructing how AI should summarize or triage group/topic messages.
    pub system_prompt: String,
}

/// Full user-configurable assistant & notification watcher policy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssistantConfig {
    pub enabled: bool,
    /// Enables the legal OS Notification Center watcher (e.g. macOS Notification Center).
    pub notification_watcher_enabled: bool,
    /// List of app names / bundle identifiers to monitor (e.g., Zalo, Telegram, WhatsApp).
    pub watched_apps: Vec<String>,
    /// Rule for 1-on-1 / private messages (defaults to `NoAi` for maximum privacy).
    pub private_rule: ScopeRuleConfig,
    /// Rule for group chats / channels (defaults to `UseAi` for summarizing noisy threads).
    pub group_rule: ScopeRuleConfig,
    /// Optional quiet hours in `HH:MM` 24h local time.
    pub quiet_hours_start: Option<String>,
    pub quiet_hours_end: Option<String>,
    pub ai: AssistantAiConfig,
}

impl Default for AssistantConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            notification_watcher_enabled: true,
            watched_apps: vec![
                "Zalo".to_string(),
                "Telegram".to_string(),
                "WhatsApp".to_string(),
                "Slack".to_string(),
                "Messenger".to_string(),
                "Google Chrome".to_string(),
                "Microsoft Edge".to_string(),
                "Safari".to_string(),
                "Arc".to_string(),
                "Microsoft Outlook".to_string(),
            ],
            private_rule: ScopeRuleConfig {
                enabled: true,
                processing_mode: ProcessingMode::NoAi,
                delay_minutes: 15,
                repeat_interval_minutes: 30,
                custom_template: "Private message from {sender} ({app}) has been waiting {minutes}m for a reply!".to_string(),
                required_keywords: Vec::new(),
                ignored_senders: Vec::new(),
            },
            group_rule: ScopeRuleConfig {
                enabled: true,
                processing_mode: ProcessingMode::UseAi,
                delay_minutes: 10,
                repeat_interval_minutes: 60,
                custom_template: "Group {group} ({app}) has an unread message from {sender} ({minutes}m): {preview}".to_string(),
                required_keywords: Vec::new(),
                ignored_senders: Vec::new(),
            },
            quiet_hours_start: Some("23:00".to_string()),
            quiet_hours_end: Some("07:00".to_string()),
            ai: AssistantAiConfig {
                endpoint_url: "http://127.0.0.1:11434/v1/chat/completions".to_string(),
                model: "qwen2.5:7b".to_string(),
                api_key: String::new(),
                system_prompt: "Summarize the key point from this group chat message in 1-2 concise English sentences for a desktop reminder bubble:".to_string(),
            },
        }
    }
}

/// Normalized incoming notification event from OS Notification Watcher or `/api/assistant/ingest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncomingNotification {
    pub app_name: String,
    pub conversation_key: String,
    pub sender: String,
    pub group_name: Option<String>,
    pub chat_scope: ChatScope,
    pub body_preview: String,
    pub timestamp_ms: i64,
}

/// Tracked conversation / reminder state persisted in SQLite and shown in Dashboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistantReminderRecord {
    pub id: i64,
    pub app_name: String,
    pub conversation_key: String,
    pub sender: String,
    pub group_name: Option<String>,
    pub chat_scope: ChatScope,
    pub processing_mode: ProcessingMode,
    pub last_preview: String,
    pub last_rendered_message: Option<String>,
    pub first_unread_at_ms: i64,
    pub last_incoming_at_ms: i64,
    pub last_reminded_at_ms: Option<i64>,
    pub snoozed_until_ms: Option<i64>,
    pub status: String,
    pub reminder_count: u32,
}

/// Commands sent from `pet-ui` (or CLI) to `monitor-daemon`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum DaemonCommand {
    Pause,
    Resume,
    SetBudget { max_session_usd: f64 },
    CleanupCa,
}

/// Persisted LLM call record for dashboard inspection and cost analytics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LlmCallRecord {
    pub id: Option<i64>,
    pub connection_id: u64,
    pub pid: u32,
    pub process_name: String,
    pub container_name: Option<String>,
    pub provider: String,
    pub model: String,
    pub prompt_preview: String,
    pub response_preview: String,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub cost_usd: f64,
    pub ttft_ms: u64,
    pub total_ms: u64,
    pub status_code: u16,
    pub created_at_ms: i64,
}

/// Aggregated cost and token usage grouped by process name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessCostSummary {
    pub process_name: String,
    pub request_count: u64,
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_cost_usd: f64,
}

/// Aggregated cost and token usage grouped by LLM provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderCostSummary {
    pub provider: String,
    pub request_count: u64,
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_cost_usd: f64,
}

/// Aggregated cost and token usage grouped by time period (`day`, `week`, `month`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeriodCostSummary {
    pub period: String,
    pub request_count: u64,
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_cost_usd: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_id_combines_pid_and_tag() {
        let id = RawTlsChunk::make_connection_id(1234, 0xABCD_EF01);
        assert_eq!(id >> 32, 1234);
        assert_eq!(id & 0xFFFF_FFFF, 0xABCD_EF01);
    }

    #[test]
    fn provider_from_host_resolves_known_domains() {
        assert_eq!(LlmProvider::from_host("api.openai.com:443"), LlmProvider::OpenAi);
        assert_eq!(LlmProvider::from_host("api.anthropic.com"), LlmProvider::Anthropic);
        assert_eq!(
            LlmProvider::from_host("generativelanguage.googleapis.com"),
            LlmProvider::GoogleGemini
        );
        assert_eq!(LlmProvider::from_host("api.groq.com"), LlmProvider::Groq);
        assert_eq!(LlmProvider::from_host("openrouter.ai"), LlmProvider::OpenRouter);
        assert_eq!(LlmProvider::from_host("127.0.0.1:11434"), LlmProvider::Ollama);
    }

    #[test]
    fn pet_event_serializes_with_type_tag() {
        let evt = PetEvent::TokenChunkReceived {
            connection_id: 42,
            delta_tokens: 5,
            current_tps: 38.5,
            text_preview: Some("Hello".into()),
        };
        let json = serde_json::to_string(&evt).unwrap();
        assert!(json.contains("\"type\":\"token_chunk_received\""));
        let decoded: PetEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, evt);
    }
}
