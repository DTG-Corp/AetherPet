//! Async SQLite storage in WAL mode with a non-blocking `mpsc` background writer.

use anyhow::Result;
use monitor_common::{
    AssistantConfig, AssistantReminderRecord, ChatScope, IncomingNotification, LlmCallRecord,
    PeriodCostSummary, ProcessCostSummary, ProcessingMode, ProviderCostSummary,
};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::path::Path;
use std::str::FromStr;
use tokio::sync::mpsc;
use tracing::error;

#[derive(Clone)]
pub struct StorageHandle {
    pool: SqlitePool,
    writer_tx: mpsc::Sender<LlmCallRecord>,
}

impl StorageHandle {
    /// Opens or creates the SQLite database at `db_path`, enables WAL mode, creates tables,
    /// and spawns a background writer task.
    pub async fn open(db_path: impl AsRef<Path>) -> Result<Self> {
        if let Some(parent) = db_path.as_ref().parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await?;
            }
        }

        let path_str = db_path.as_ref().to_string_lossy();
        let opts = SqliteConnectOptions::from_str(&format!("sqlite://{path_str}"))?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal);

        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await?;

        Self::init_schema(&pool).await?;
        Self::seed_initial_assistant_data(&pool).await?;
        Ok(Self::spawn_with_pool(pool))
    }

    /// Creates an in-memory SQLite database (useful for tests).
    pub async fn open_in_memory() -> Result<Self> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await?;

        Self::init_schema(&pool).await?;
        Ok(Self::spawn_with_pool(pool))
    }

    /// Seeds starter assistant configuration and example tracked conversations on first run.
    async fn seed_initial_assistant_data(pool: &SqlitePool) -> Result<()> {
        let cfg_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM assistant_config")
            .fetch_one(pool)
            .await
            .unwrap_or(0);
        if cfg_count == 0 {
            let default_cfg = AssistantConfig::default();
            let json = serde_json::to_string(&default_cfg)?;
            let now_ms = chrono::Utc::now().timestamp_millis();
            sqlx::query(
                "INSERT INTO assistant_config (key, config_json, updated_at_ms) VALUES ('default', ?, ?)",
            )
            .bind(json)
            .bind(now_ms)
            .execute(pool)
            .await?;
        }

        let rem_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM assistant_reminders")
            .fetch_one(pool)
            .await
            .unwrap_or(0);
        if rem_count == 0 {
            let now_ms = chrono::Utc::now().timestamp_millis();
            let samples = [
                (
                    "Zalo",
                    "seed:zalo:private:alex",
                    "Alex",
                    None::<&str>,
                    "private",
                    "no_ai",
                    "Let's sync at 3 PM today to finalize the plan!",
                    "Private message from Alex (Zalo) has been waiting 15m for a reply!",
                    now_ms - 25 * 60_000,
                    "replied",
                ),
                (
                    "Telegram",
                    "seed:telegram:group:dev-core",
                    "Sam",
                    Some("Dev Core"),
                    "group",
                    "use_ai",
                    "Team, we are deploying v0.2 at 4 PM today, please double-check env vars.",
                    "[AI] Dev Core: Team scheduled v0.2 deployment for 4 PM; check env vars.",
                    now_ms - 45 * 60_000,
                    "dismissed",
                ),
            ];
            for (app, key, sender, group, scope, mode, preview, rendered, ts, status) in samples {
                sqlx::query(
                    r#"
                    INSERT INTO assistant_reminders (
                        app_name, conversation_key, sender, group_name, chat_scope, processing_mode,
                        last_preview, last_rendered_message, first_unread_at_ms, last_incoming_at_ms,
                        status, reminder_count
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)
                    "#,
                )
                .bind(app)
                .bind(key)
                .bind(sender)
                .bind(group)
                .bind(scope)
                .bind(mode)
                .bind(preview)
                .bind(rendered)
                .bind(ts)
                .bind(ts)
                .bind(status)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    async fn init_schema(pool: &SqlitePool) -> Result<()> {
        sqlx::query(
            r#"
            CREATE TABLE IF NOT EXISTS llm_calls (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                connection_id INTEGER NOT NULL,
                pid INTEGER NOT NULL,
                process_name TEXT NOT NULL,
                container_name TEXT,
                provider TEXT NOT NULL,
                model TEXT NOT NULL,
                prompt_preview TEXT NOT NULL,
                response_preview TEXT NOT NULL,
                prompt_tokens INTEGER NOT NULL,
                completion_tokens INTEGER NOT NULL,
                cost_usd REAL NOT NULL,
                ttft_ms INTEGER NOT NULL,
                total_ms INTEGER NOT NULL,
                status_code INTEGER NOT NULL,
                created_at_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_llm_calls_created_at ON llm_calls(created_at_ms DESC);
            CREATE INDEX IF NOT EXISTS idx_llm_calls_process ON llm_calls(process_name);

            CREATE TABLE IF NOT EXISTS assistant_config (
                key TEXT PRIMARY KEY,
                config_json TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS assistant_reminders (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                app_name TEXT NOT NULL,
                conversation_key TEXT NOT NULL UNIQUE,
                sender TEXT NOT NULL,
                group_name TEXT,
                chat_scope TEXT NOT NULL,
                processing_mode TEXT NOT NULL,
                last_preview TEXT NOT NULL,
                last_rendered_message TEXT,
                first_unread_at_ms INTEGER NOT NULL,
                last_incoming_at_ms INTEGER NOT NULL,
                last_reminded_at_ms INTEGER,
                snoozed_until_ms INTEGER,
                status TEXT NOT NULL DEFAULT 'pending',
                reminder_count INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_assistant_reminders_status
                ON assistant_reminders(status, last_incoming_at_ms DESC);
            "#,
        )
        .execute(pool)
        .await?;
        Ok(())
    }

    fn spawn_with_pool(pool: SqlitePool) -> Self {
        let (writer_tx, mut writer_rx) = mpsc::channel::<LlmCallRecord>(1024);
        let bg_pool = pool.clone();

        tokio::spawn(async move {
            while let Some(rec) = writer_rx.recv().await {
                if let Err(err) = insert_record(&bg_pool, &rec).await {
                    error!(error = %err, "failed to persist LLM call record");
                }
            }
        });

        Self { pool, writer_tx }
    }

    /// Enqueues a completed call record for background persistence without blocking.
    pub fn record_call_nonblocking(&self, record: LlmCallRecord) {
        if let Err(err) = self.writer_tx.try_send(record) {
            error!(error = %err, "dropping LLM call record: writer queue full or closed");
        }
    }

    /// Inserts a record immediately (used in tests or synchronous flushes).
    pub async fn insert_now(&self, record: &LlmCallRecord) -> Result<()> {
        insert_record(&self.pool, record).await
    }

    /// Returns the most recent `limit` LLM calls, newest first.
    pub async fn recent_calls(&self, limit: i64) -> Result<Vec<LlmCallRecord>> {
        let rows = sqlx::query(
            r#"
            SELECT id, connection_id, pid, process_name, container_name, provider, model,
                   prompt_preview, response_preview, prompt_tokens, completion_tokens,
                   cost_usd, ttft_ms, total_ms, status_code, created_at_ms
            FROM llm_calls
            ORDER BY created_at_ms DESC, id DESC
            LIMIT ?
            "#,
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| LlmCallRecord {
                id: Some(r.get::<i64, _>("id")),
                connection_id: r.get::<i64, _>("connection_id") as u64,
                pid: r.get::<i64, _>("pid") as u32,
                process_name: r.get("process_name"),
                container_name: r.get("container_name"),
                provider: r.get("provider"),
                model: r.get("model"),
                prompt_preview: r.get("prompt_preview"),
                response_preview: r.get("response_preview"),
                prompt_tokens: r.get::<i64, _>("prompt_tokens") as u32,
                completion_tokens: r.get::<i64, _>("completion_tokens") as u32,
                cost_usd: r.get("cost_usd"),
                ttft_ms: r.get::<i64, _>("ttft_ms") as u64,
                total_ms: r.get::<i64, _>("total_ms") as u64,
                status_code: r.get::<i64, _>("status_code") as u16,
                created_at_ms: r.get("created_at_ms"),
            })
            .collect())
    }

    /// Aggregates request count, tokens, and USD cost per process name.
    pub async fn cost_by_process(&self) -> Result<Vec<ProcessCostSummary>> {
        let rows = sqlx::query(
            r#"
            SELECT process_name,
                   COUNT(*) AS request_count,
                   COALESCE(SUM(prompt_tokens), 0) AS total_prompt_tokens,
                   COALESCE(SUM(completion_tokens), 0) AS total_completion_tokens,
                   COALESCE(SUM(cost_usd), 0.0) AS total_cost_usd
            FROM llm_calls
            GROUP BY process_name
            ORDER BY total_cost_usd DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| ProcessCostSummary {
                process_name: r.get("process_name"),
                request_count: r.get::<i64, _>("request_count") as u64,
                total_prompt_tokens: r.get::<i64, _>("total_prompt_tokens") as u64,
                total_completion_tokens: r.get::<i64, _>("total_completion_tokens") as u64,
                total_cost_usd: r.get("total_cost_usd"),
            })
            .collect())
    }

    /// Aggregates request count, tokens, and USD cost per LLM provider.
    pub async fn cost_by_provider(&self) -> Result<Vec<ProviderCostSummary>> {
        let rows = sqlx::query(
            r#"
            SELECT provider,
                   COUNT(*) AS request_count,
                   COALESCE(SUM(prompt_tokens), 0) AS total_prompt_tokens,
                   COALESCE(SUM(completion_tokens), 0) AS total_completion_tokens,
                   COALESCE(SUM(cost_usd), 0.0) AS total_cost_usd
            FROM llm_calls
            GROUP BY provider
            ORDER BY (total_prompt_tokens + total_completion_tokens) DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| ProviderCostSummary {
                provider: r.get("provider"),
                request_count: r.get::<i64, _>("request_count") as u64,
                total_prompt_tokens: r.get::<i64, _>("total_prompt_tokens") as u64,
                total_completion_tokens: r.get::<i64, _>("total_completion_tokens") as u64,
                total_cost_usd: r.get("total_cost_usd"),
            })
            .collect())
    }

    /// Returns the cumulative total tokens (prompt + completion) across all persisted calls.
    pub async fn total_tokens(&self) -> Result<u64> {
        let row = sqlx::query(
            "SELECT COALESCE(SUM(prompt_tokens + completion_tokens), 0) AS total_tokens FROM llm_calls",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row.get::<i64, _>("total_tokens") as u64)
    }

    /// Aggregates request count, tokens, and USD cost by time period (`day`, `week`, `month`).
    pub async fn cost_by_period(&self, granularity: &str) -> Result<Vec<PeriodCostSummary>> {
        let fmt = match granularity {
            "month" => "%Y-%m",
            "week" => "%Y-W%W",
            _ => "%Y-%m-%d",
        };
        let query = format!(
            r#"
            SELECT strftime('{fmt}', created_at_ms / 1000, 'unixepoch', 'localtime') AS period,
                   COUNT(*) AS request_count,
                   COALESCE(SUM(prompt_tokens), 0) AS total_prompt_tokens,
                   COALESCE(SUM(completion_tokens), 0) AS total_completion_tokens,
                   COALESCE(SUM(cost_usd), 0.0) AS total_cost_usd
            FROM llm_calls
            GROUP BY period
            ORDER BY period DESC
            LIMIT 30
            "#
        );
        let rows = sqlx::query(&query).fetch_all(&self.pool).await?;

        Ok(rows
            .into_iter()
            .map(|r| PeriodCostSummary {
                period: r.get::<Option<String>, _>("period").unwrap_or_default(),
                request_count: r.get::<i64, _>("request_count") as u64,
                total_prompt_tokens: r.get::<i64, _>("total_prompt_tokens") as u64,
                total_completion_tokens: r.get::<i64, _>("total_completion_tokens") as u64,
                total_cost_usd: r.get("total_cost_usd"),
            })
            .collect())
    }

    /// Loads persisted assistant policy config or returns defaults.
    pub async fn load_assistant_config(&self) -> Result<AssistantConfig> {
        let row = sqlx::query("SELECT config_json FROM assistant_config WHERE key = 'default'")
            .fetch_optional(&self.pool)
            .await?;

        if let Some(r) = row {
            let json: String = r.get("config_json");
            if let Ok(cfg) = serde_json::from_str::<AssistantConfig>(&json) {
                return Ok(cfg);
            }
        }
        Ok(AssistantConfig::default())
    }

    /// Saves assistant policy config to SQLite.
    pub async fn save_assistant_config(&self, cfg: &AssistantConfig) -> Result<()> {
        let json = serde_json::to_string(cfg)?;
        let now_ms = chrono::Utc::now().timestamp_millis();
        sqlx::query(
            r#"
            INSERT INTO assistant_config (key, config_json, updated_at_ms)
            VALUES ('default', ?, ?)
            ON CONFLICT(key) DO UPDATE SET
                config_json = excluded.config_json,
                updated_at_ms = excluded.updated_at_ms
            "#,
        )
        .bind(json)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Upserts an incoming notification into `assistant_reminders`, resetting `pending` state
    /// when a new message arrives for an already-tracked conversation.
    pub async fn upsert_incoming_notification(
        &self,
        notif: &IncomingNotification,
        mode: ProcessingMode,
    ) -> Result<i64> {
        let scope_str = scope_to_str(notif.chat_scope);
        let mode_str = mode_to_str(mode);

        let row = sqlx::query(
            r#"
            INSERT INTO assistant_reminders (
                app_name, conversation_key, sender, group_name, chat_scope, processing_mode,
                last_preview, first_unread_at_ms, last_incoming_at_ms, status, reminder_count
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', 0)
            ON CONFLICT(conversation_key) DO UPDATE SET
                app_name = excluded.app_name,
                sender = excluded.sender,
                group_name = COALESCE(excluded.group_name, assistant_reminders.group_name),
                chat_scope = excluded.chat_scope,
                processing_mode = excluded.processing_mode,
                last_preview = excluded.last_preview,
                first_unread_at_ms = CASE
                    WHEN assistant_reminders.status IN ('replied', 'dismissed') THEN excluded.last_incoming_at_ms
                    ELSE assistant_reminders.first_unread_at_ms
                END,
                last_incoming_at_ms = excluded.last_incoming_at_ms,
                snoozed_until_ms = CASE
                    WHEN assistant_reminders.status IN ('replied', 'dismissed') THEN NULL
                    ELSE assistant_reminders.snoozed_until_ms
                END,
                status = CASE
                    WHEN assistant_reminders.status IN ('replied', 'dismissed') THEN 'pending'
                    ELSE assistant_reminders.status
                END
            RETURNING id
            "#,
        )
        .bind(&notif.app_name)
        .bind(&notif.conversation_key)
        .bind(&notif.sender)
        .bind(&notif.group_name)
        .bind(scope_str)
        .bind(mode_str)
        .bind(&notif.body_preview)
        .bind(notif.timestamp_ms)
        .bind(notif.timestamp_ms)
        .fetch_one(&self.pool)
        .await?;

        Ok(row.get("id"))
    }

    /// Lists recent tracked assistant reminders/conversations for the Dashboard.
    pub async fn list_assistant_reminders(
        &self,
        limit: i64,
    ) -> Result<Vec<AssistantReminderRecord>> {
        let rows = sqlx::query(
            r#"
            SELECT id, app_name, conversation_key, sender, group_name, chat_scope,
                   processing_mode, last_preview, last_rendered_message,
                   first_unread_at_ms, last_incoming_at_ms, last_reminded_at_ms,
                   snoozed_until_ms, status, reminder_count
            FROM assistant_reminders
            ORDER BY last_incoming_at_ms DESC
            LIMIT ?
            "#,
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.into_iter().map(row_to_reminder).collect())
    }

    /// Lists active (`pending` or `snoozed`) conversations for reminder evaluation.
    pub async fn list_pending_assistant_reminders(&self) -> Result<Vec<AssistantReminderRecord>> {
        let rows = sqlx::query(
            r#"
            SELECT id, app_name, conversation_key, sender, group_name, chat_scope,
                   processing_mode, last_preview, last_rendered_message,
                   first_unread_at_ms, last_incoming_at_ms, last_reminded_at_ms,
                   snoozed_until_ms, status, reminder_count
            FROM assistant_reminders
            WHERE status IN ('pending', 'snoozed')
            ORDER BY last_incoming_at_ms ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.into_iter().map(row_to_reminder).collect())
    }

    /// Records that a reminder bubble was emitted for a conversation.
    pub async fn mark_reminder_sent(
        &self,
        id: i64,
        now_ms: i64,
        rendered_message: &str,
        mode: ProcessingMode,
    ) -> Result<()> {
        sqlx::query(
            r#"
            UPDATE assistant_reminders
            SET last_reminded_at_ms = ?,
                last_rendered_message = ?,
                processing_mode = ?,
                status = 'pending',
                snoozed_until_ms = NULL,
                reminder_count = reminder_count + 1
            WHERE id = ?
            "#,
        )
        .bind(now_ms)
        .bind(rendered_message)
        .bind(mode_to_str(mode))
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Acknowledges a reminder (`replied`, `dismiss`, or `snooze`).
    pub async fn ack_assistant_reminder(
        &self,
        id: i64,
        action: &str,
        snooze_minutes: Option<u32>,
        now_ms: i64,
    ) -> Result<bool> {
        let res = match action {
            "snooze" => {
                let mins = snooze_minutes.unwrap_or(15).max(1) as i64;
                let until = now_ms + mins * 60_000;
                sqlx::query(
                    "UPDATE assistant_reminders SET status = 'snoozed', snoozed_until_ms = ? WHERE id = ?",
                )
                .bind(until)
                .bind(id)
                .execute(&self.pool)
                .await?
            }
            "replied" => {
                sqlx::query(
                    "UPDATE assistant_reminders SET status = 'replied', snoozed_until_ms = NULL WHERE id = ?",
                )
                .bind(id)
                .execute(&self.pool)
                .await?
            }
            _ => {
                sqlx::query(
                    "UPDATE assistant_reminders SET status = 'dismissed', snoozed_until_ms = NULL WHERE id = ?",
                )
                .bind(id)
                .execute(&self.pool)
                .await?
            }
        };
        Ok(res.rows_affected() > 0)
    }
}

fn scope_to_str(scope: ChatScope) -> &'static str {
    match scope {
        ChatScope::Private => "private",
        ChatScope::Group => "group",
    }
}

fn str_to_scope(s: &str) -> ChatScope {
    match s {
        "group" => ChatScope::Group,
        _ => ChatScope::Private,
    }
}

fn mode_to_str(mode: ProcessingMode) -> &'static str {
    match mode {
        ProcessingMode::NoAi => "no_ai",
        ProcessingMode::UseAi => "use_ai",
    }
}

fn str_to_mode(s: &str) -> ProcessingMode {
    match s {
        "use_ai" => ProcessingMode::UseAi,
        _ => ProcessingMode::NoAi,
    }
}

fn row_to_reminder(r: sqlx::sqlite::SqliteRow) -> AssistantReminderRecord {
    let scope_str: String = r.get("chat_scope");
    let mode_str: String = r.get("processing_mode");
    AssistantReminderRecord {
        id: r.get("id"),
        app_name: r.get("app_name"),
        conversation_key: r.get("conversation_key"),
        sender: r.get("sender"),
        group_name: r.get("group_name"),
        chat_scope: str_to_scope(&scope_str),
        processing_mode: str_to_mode(&mode_str),
        last_preview: r.get("last_preview"),
        last_rendered_message: r.get("last_rendered_message"),
        first_unread_at_ms: r.get("first_unread_at_ms"),
        last_incoming_at_ms: r.get("last_incoming_at_ms"),
        last_reminded_at_ms: r.get("last_reminded_at_ms"),
        snoozed_until_ms: r.get("snoozed_until_ms"),
        status: r.get("status"),
        reminder_count: r.get::<i64, _>("reminder_count") as u32,
    }
}

async fn insert_record(pool: &SqlitePool, rec: &LlmCallRecord) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO llm_calls (
            connection_id, pid, process_name, container_name, provider, model,
            prompt_preview, response_preview, prompt_tokens, completion_tokens,
            cost_usd, ttft_ms, total_ms, status_code, created_at_ms
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(rec.connection_id as i64)
    .bind(rec.pid as i64)
    .bind(&rec.process_name)
    .bind(&rec.container_name)
    .bind(&rec.provider)
    .bind(&rec.model)
    .bind(&rec.prompt_preview)
    .bind(&rec.response_preview)
    .bind(rec.prompt_tokens as i64)
    .bind(rec.completion_tokens as i64)
    .bind(rec.cost_usd)
    .bind(rec.ttft_ms as i64)
    .bind(rec.total_ms as i64)
    .bind(rec.status_code as i64)
    .bind(rec.created_at_ms)
    .execute(pool)
    .await?;
    Ok(())
}
