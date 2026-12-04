//! AetherPet background daemon: runs OS collector, streams events to `MonitorEngine`,
//! persists to SQLite, and serves real-time WebSocket + REST API to `pet-ui`.

mod antigravity_watcher;
mod browser_ax_watcher;
mod cursor_hook;
mod grok_bot_watcher;
mod notification_watcher;

include!(concat!(env!("OUT_DIR"), "/embedded_ui.rs"));

use anyhow::Result;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, Method, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::{Parser, Subcommand};
use collector_mitm::{
    ensure_local_root_ca, env_export_snippet, install_ca_to_trust_store, redirector,
    run_mitm_proxy, uninstall_ca, CaBundlePaths,
};
use futures::{SinkExt, StreamExt};
use monitor_common::{
    AssistantConfig, DaemonCommand, Direction, IncomingNotification, PetEvent, RawTlsChunk,
};
use monitor_core::{AssistantEngine, EngineConfig, MonitorEngine, StorageHandle};
use serde::Serialize;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc, Mutex};
use tracing::{error, info};

#[derive(Parser, Debug)]
#[command(name = "aetherpet-daemon", about = "AetherPet zero-config LLM observability daemon")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    #[arg(long, default_value = "auto")]
    mode: String,

    #[arg(long, default_value = "127.0.0.1:8443")]
    proxy_addr: SocketAddr,

    #[arg(long, default_value = "127.0.0.1:7878")]
    ws_addr: SocketAddr,

    #[arg(long)]
    db_path: Option<PathBuf>,

    #[arg(long, default_value_t = 5.0)]
    budget: f64,

    /// Automatically install Root CA (if missing) and toggle macOS System HTTPS Proxy on start/exit.
    #[arg(long, default_value_t = false)]
    auto_setup: bool,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run the background observability daemon (default).
    Run,
    /// Generate and install the unique local Root CA into the OS trust store.
    InstallCa,
    /// Remove the local Root CA from the OS trust store and disk.
    UninstallCa,
    /// Enable macOS System HTTPS Proxy (127.0.0.1:8443) on active interfaces.
    EnableSystemProxy,
    /// Disable macOS System HTTPS Proxy on active interfaces.
    DisableSystemProxy,
    /// Run daemon with simulated LLM traffic for UI testing.
    Simulate,
}

struct AppState {
    engine: Arc<Mutex<MonitorEngine>>,
    storage: StorageHandle,
    assistant: Arc<AssistantEngine>,
    watcher_status: Arc<Mutex<notification_watcher::WatcherStatus>>,
    browser_ax_status: Arc<Mutex<browser_ax_watcher::BrowserAxStatus>>,
    event_tx: broadcast::Sender<PetEvent>,
    collector_mode: String,
    ca_paths: CaBundlePaths,
    initial_lifetime_tokens: u64,
}

#[derive(serde::Deserialize)]
struct PeriodQuery {
    #[serde(default = "default_granularity")]
    granularity: String,
}

#[derive(serde::Deserialize)]
struct IngestPayload {
    process_name: String,
    provider: String,
    model: String,
    #[serde(default)]
    prompt_preview: String,
    #[serde(default)]
    response_preview: String,
    #[serde(default)]
    prompt_tokens: u32,
    #[serde(default)]
    completion_tokens: u32,
}

fn default_granularity() -> String {
    "day".to_string()
}
#[derive(Serialize)]
struct StatusResponse {
    paused: bool,
    collector_mode: String,
    active_connections: usize,
    session_cost_usd: f64,
    session_prompt_tokens: u64,
    session_completion_tokens: u64,
    lifetime_tokens: u64,
    ca_env_snippet: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,hyper=warn,rustls=warn".into()),
        )
        .init();

    let cli = Cli::parse();
    let ca_paths = CaBundlePaths::new(CaBundlePaths::default_dir());

    match cli.command {
        Some(Commands::InstallCa) => {
            ensure_local_root_ca(&ca_paths)?;
            install_ca_to_trust_store(&ca_paths.cert_pem)?;
            println!("Local Root CA installed successfully.");
            println!("\nFor Python / Node.js agents, export:\n{}", env_export_snippet(&ca_paths.cert_pem));
            return Ok(());
        }
        Some(Commands::UninstallCa) => {
            uninstall_ca(&ca_paths)?;
            println!("Local Root CA removed cleanly.");
            return Ok(());
        }
        Some(Commands::EnableSystemProxy) => {
            let svcs = redirector::set_macos_system_proxy(true, cli.proxy_addr.port())?;
            println!("Enabled System HTTPS Proxy ({}) on: {}", cli.proxy_addr, svcs.join(", "));
            return Ok(());
        }
        Some(Commands::DisableSystemProxy) => {
            let svcs = redirector::set_macos_system_proxy(false, cli.proxy_addr.port())?;
            println!("Disabled System HTTPS Proxy on: {}", svcs.join(", "));
            return Ok(());
        }
        _ => {}
    }

    let simulate_mode = matches!(cli.command, Some(Commands::Simulate)) || cli.mode == "sim";
    let collector_mode = if simulate_mode {
        "simulate".to_string()
    } else if cli.mode == "auto" {
        if cfg!(target_os = "linux") {
            "ebpf".to_string()
        } else {
            "mitm".to_string()
        }
    } else {
        cli.mode.clone()
    };

    let db_path = cli.db_path.unwrap_or_else(|| {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".aetherpet")
            .join("aetherpet.db")
    });
    let storage = StorageHandle::open(&db_path).await?;
    let initial_lifetime_tokens = storage.total_tokens().await.unwrap_or(0);
    let (event_tx, _) = broadcast::channel::<PetEvent>(512);
    let engine = MonitorEngine::new(
        EngineConfig {
            max_session_cost_usd: cli.budget,
            loop_threshold_per_min: 10,
        },
        event_tx.clone(),
        Some(storage.clone()),
    );

    let assistant = Arc::new(AssistantEngine::new(storage.clone()));
    let watcher_status = Arc::new(Mutex::new(notification_watcher::WatcherStatus::default()));
    let browser_ax_status = Arc::new(Mutex::new(browser_ax_watcher::BrowserAxStatus::default()));

    let state = Arc::new(AppState {
        engine: Arc::new(Mutex::new(engine)),
        storage,
        assistant: assistant.clone(),
        watcher_status: watcher_status.clone(),
        browser_ax_status: browser_ax_status.clone(),
        event_tx: event_tx.clone(),
        collector_mode: collector_mode.clone(),
        ca_paths: ca_paths.clone(),
        initial_lifetime_tokens,
    });

    notification_watcher::spawn_assistant_tasks(
        assistant.clone(),
        event_tx.clone(),
        watcher_status,
    );
    browser_ax_watcher::spawn_browser_ax_watcher(assistant, browser_ax_status);

    let (chunk_tx, mut chunk_rx) = mpsc::channel::<RawTlsChunk>(2048);

    // Core engine ingestion loop
    let engine_state = state.clone();
    tokio::spawn(async move {
        while let Some(chunk) = chunk_rx.recv().await {
            let mut eng = engine_state.engine.lock().await;
            eng.process_chunk(chunk);
        }
    });

    // Antigravity CLI transcript watcher (captures exact input/output tokens from `agy`)
    if collector_mode != "simulate" {
        antigravity_watcher::spawn_antigravity_watcher(state.engine.clone());
        grok_bot_watcher::spawn_grok_bot_watcher(state.engine.clone());
    }

    // Bind IPC/WebSocket listener before modifying OS proxy settings so a port
    // conflict fails fast without leaving the system proxy enabled.
    let listener = tokio::net::TcpListener::bind(cli.ws_addr).await?;
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);
    let mut proxy_guard = SystemProxyGuard::new(cli.proxy_addr.port());

    // Launch selected collector
    match collector_mode.as_str() {
        "simulate" => {
            let sim_tx = chunk_tx.clone();
            tokio::spawn(async move {
                run_simulator(sim_tx).await;
            });
        }
        "ebpf" => {
            let ebpf_tx = chunk_tx.clone();
            tokio::spawn(async move {
                if let Err(err) = collector_linux_ebpf::run_ebpf_collector(ebpf_tx).await {
                    error!(error = %err, "eBPF collector exited");
                }
            });
        }
        _ => {
            if cli.auto_setup {
                if let Err(err) = ensure_local_root_ca(&ca_paths) {
                    error!(error = %err, "auto-setup failed generating CA");
                } else if !collector_mitm::ca::is_ca_installed() {
                    if let Err(err) = install_ca_to_trust_store(&ca_paths.cert_pem) {
                        error!(error = %err, "auto-setup failed installing CA");
                    }
                }
                proxy_guard.enable();
                if let Err(err) = cursor_hook::ensure_cursor_hook_installed() {
                    error!(error = %err, "auto-setup failed installing Cursor hook");
                }
            }
            let mitm_tx = chunk_tx.clone();
            let proxy_addr = cli.proxy_addr;
            let ca = ca_paths.clone();
            let mitm_shutdown_tx = shutdown_tx.clone();
            tokio::spawn(async move {
                match run_mitm_proxy(proxy_addr, &ca, mitm_tx).await {
                    Ok(()) => info!("MITM proxy stopped; shutting down daemon"),
                    Err(err) => error!(error = %err, "MITM proxy exited; shutting down daemon"),
                }
                let _ = mitm_shutdown_tx.send(true);
            });
        }
    }

    let app = Router::new()
        .route("/ws", get(ws_handler))
        .route("/api/status", get(get_status))
        .route("/api/calls", get(get_calls))
        .route("/api/stats/processes", get(get_process_stats))
        .route("/api/stats/providers", get(get_provider_stats))
        .route("/api/stats/periods", get(get_period_stats))
        .route("/api/command", post(post_command))
        .route("/api/ingest", post(post_ingest))
        .route(
            "/api/assistant/config",
            get(get_assistant_config).post(post_assistant_config),
        )
        .route("/api/assistant/status", get(get_assistant_status))
        .route("/api/assistant/reminders", get(get_assistant_reminders))
        .route("/api/assistant/ingest", post(post_assistant_ingest))
        .route("/api/assistant/test", post(post_assistant_test))
        .route("/api/assistant/reminders/:id/ack", post(post_assistant_ack))
        .fallback(serve_embedded_ui)
        .layer(middleware::from_fn(cors_middleware))
        .with_state(state);

    info!(addr = %cli.ws_addr, mode = %collector_mode, "AetherPet IPC/WebSocket server listening");

    let serve_result = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = wait_for_shutdown_signal() => {}
                _ = shutdown_rx.changed() => {}
            }
        })
        .await;

    proxy_guard.disable();
    serve_result?;
    Ok(())
}

/// RAII guard that disables the macOS System HTTPS Proxy when dropped or explicitly disabled.
struct SystemProxyGuard {
    port: u16,
    active: bool,
}

impl SystemProxyGuard {
    fn new(port: u16) -> Self {
        Self { port, active: false }
    }

    fn enable(&mut self) {
        match redirector::set_macos_system_proxy(true, self.port) {
            Ok(svcs) => {
                self.active = true;
                info!(services = ?svcs, "Auto-enabled macOS System HTTPS Proxy");
            }
            Err(err) => error!(error = %err, "auto-setup failed enabling system proxy"),
        }
    }

    fn disable(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        info!("Shutting down: disabling macOS System HTTPS Proxy");
        if let Err(err) = redirector::set_macos_system_proxy(false, self.port) {
            error!(error = %err, "failed disabling macOS System HTTPS Proxy");
        }
    }
}

impl Drop for SystemProxyGuard {
    fn drop(&mut self) {
        self.disable();
    }
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        let mut sighup = signal(SignalKind::hangup()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
            _ = async {
                if let Some(ref mut s) = sighup {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

async fn serve_embedded_ui(uri: axum::http::Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    if raw_path == "ws" || raw_path.starts_with("api/") {
        return StatusCode::NOT_FOUND.into_response();
    }

    let lookup = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };

    if let Some((mime, bytes)) = get_embedded_asset(lookup) {
        return (StatusCode::OK, [(header::CONTENT_TYPE, mime)], bytes).into_response();
    }

    if !lookup.contains('.') {
        if let Some((mime, bytes)) = get_embedded_asset("index.html") {
            return (StatusCode::OK, [(header::CONTENT_TYPE, mime)], bytes).into_response();
        }
    }

    (
        StatusCode::NOT_FOUND,
        "AetherPet Web UI assets not embedded. Build crates/pet-ui first.",
    )
        .into_response()
}

async fn cors_middleware(req: Request<axum::body::Body>, next: Next) -> Response {
    if req.method() == Method::OPTIONS {
        return (
            StatusCode::NO_CONTENT,
            [
                (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
                (header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST, OPTIONS"),
                (header::ACCESS_CONTROL_ALLOW_HEADERS, "Content-Type"),
            ],
        )
            .into_response();
    }
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        header::HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        header::HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        header::HeaderValue::from_static("Content-Type"),
    );
    res
}

async fn get_status(State(state): State<Arc<AppState>>) -> Json<StatusResponse> {
    let eng = state.engine.lock().await;
    let lifetime_tokens = state.initial_lifetime_tokens
        + eng.session_prompt_tokens()
        + eng.session_completion_tokens();
    Json(StatusResponse {
        paused: eng.is_paused(),
        collector_mode: state.collector_mode.clone(),
        active_connections: eng.active_connection_count(),
        session_cost_usd: eng.session_cost_usd(),
        session_prompt_tokens: eng.session_prompt_tokens(),
        session_completion_tokens: eng.session_completion_tokens(),
        lifetime_tokens,
        ca_env_snippet: env_export_snippet(&state.ca_paths.cert_pem),
    })
}

async fn get_calls(State(state): State<Arc<AppState>>) -> Json<Vec<monitor_common::LlmCallRecord>> {
    let calls = state.storage.recent_calls(100).await.unwrap_or_default();
    Json(calls)
}

async fn get_process_stats(
    State(state): State<Arc<AppState>>,
) -> Json<Vec<monitor_common::ProcessCostSummary>> {
    let stats = state.storage.cost_by_process().await.unwrap_or_default();
    Json(stats)
}

async fn get_provider_stats(
    State(state): State<Arc<AppState>>,
) -> Json<Vec<monitor_common::ProviderCostSummary>> {
    let stats = state.storage.cost_by_provider().await.unwrap_or_default();
    Json(stats)
}

async fn get_period_stats(
    State(state): State<Arc<AppState>>,
    Query(q): Query<PeriodQuery>,
) -> Json<Vec<monitor_common::PeriodCostSummary>> {
    let stats = state
        .storage
        .cost_by_period(&q.granularity)
        .await
        .unwrap_or_default();
    Json(stats)
}

async fn post_command(
    State(state): State<Arc<AppState>>,
    Json(cmd): Json<DaemonCommand>,
) -> Json<StatusResponse> {
    apply_command(&state, cmd).await;
    get_status(State(state)).await
}

async fn post_ingest(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<IngestPayload>,
) -> StatusCode {
    let mut eng = state.engine.lock().await;
    eng.record_external_call(
        payload.process_name,
        monitor_common::LlmProvider::Unknown(payload.provider),
        payload.model,
        payload.prompt_preview,
        payload.response_preview,
        payload.prompt_tokens,
        payload.completion_tokens,
    );
    StatusCode::ACCEPTED
}

#[derive(serde::Deserialize)]
struct AckReminderPayload {
    action: String,
    #[serde(default)]
    snooze_minutes: Option<u32>,
}

async fn get_assistant_config(State(state): State<Arc<AppState>>) -> Json<AssistantConfig> {
    let cfg = state.assistant.get_config().await.unwrap_or_default();
    Json(cfg)
}

async fn post_assistant_config(
    State(state): State<Arc<AppState>>,
    Json(cfg): Json<AssistantConfig>,
) -> Result<Json<AssistantConfig>, StatusCode> {
    state
        .assistant
        .save_config(&cfg)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(cfg))
}

#[derive(Serialize)]
struct AssistantCombinedStatus {
    #[serde(flatten)]
    notification: notification_watcher::WatcherStatus,
    browser_ax: browser_ax_watcher::BrowserAxStatus,
}

async fn get_assistant_status(
    State(state): State<Arc<AppState>>,
) -> Json<AssistantCombinedStatus> {
    let notification = state.watcher_status.lock().await.clone();
    let browser_ax = state.browser_ax_status.lock().await.clone();
    Json(AssistantCombinedStatus {
        notification,
        browser_ax,
    })
}

async fn get_assistant_reminders(
    State(state): State<Arc<AppState>>,
) -> Json<Vec<monitor_common::AssistantReminderRecord>> {
    let list = state
        .storage
        .list_assistant_reminders(100)
        .await
        .unwrap_or_default();
    Json(list)
}

async fn post_assistant_ingest(
    State(state): State<Arc<AppState>>,
    Json(mut notif): Json<IncomingNotification>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    if notif.timestamp_ms <= 0 {
        notif.timestamp_ms = chrono::Utc::now().timestamp_millis();
    }
    let id = state
        .assistant
        .ingest_notification(notif)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(serde_json::json!({ "accepted": id.is_some(), "id": id })))
}

async fn post_assistant_test(
    State(state): State<Arc<AppState>>,
    Json(mut notif): Json<IncomingNotification>,
) -> Result<Json<PetEvent>, StatusCode> {
    if notif.timestamp_ms <= 0 {
        notif.timestamp_ms = chrono::Utc::now().timestamp_millis() - 16 * 60_000;
    }
    let evt = state
        .assistant
        .trigger_immediate_test(notif)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = state.event_tx.send(evt.clone());
    Ok(Json(evt))
}

async fn post_assistant_ack(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    Json(payload): Json<AckReminderPayload>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let updated = state
        .storage
        .ack_assistant_reminder(id, &payload.action, payload.snooze_minutes, now_ms)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if updated {
        let _ = state.event_tx.send(PetEvent::AssistantReminderAcked {
            reminder_id: id,
            action: payload.action,
        });
    }
    Ok(Json(serde_json::json!({ "updated": updated })))
}

async fn apply_command(state: &Arc<AppState>, cmd: DaemonCommand) {
    let mut eng = state.engine.lock().await;
    match cmd {
        DaemonCommand::Pause => eng.set_paused(true),
        DaemonCommand::Resume => eng.set_paused(false),
        DaemonCommand::SetBudget { max_session_usd } => eng.set_budget(max_session_usd),
        DaemonCommand::CleanupCa => {
            if let Err(err) = uninstall_ca(&state.ca_paths) {
                error!(error = %err, "failed to clean up CA");
            }
        }
    }
    let _ = state.event_tx.send(PetEvent::StatusChanged {
        paused: eng.is_paused(),
        collector_mode: state.collector_mode.clone(),
        active_connections: eng.active_connection_count(),
    });
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws_client(socket, state))
}

async fn handle_ws_client(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.event_tx.subscribe();

    // Send initial status snapshot
    {
        let eng = state.engine.lock().await;
        let init = PetEvent::StatusChanged {
            paused: eng.is_paused(),
            collector_mode: state.collector_mode.clone(),
            active_connections: eng.active_connection_count(),
        };
        if let Ok(txt) = serde_json::to_string(&init) {
            let _ = sender.send(Message::Text(txt)).await;
        }
    }

    let send_task = tokio::spawn(async move {
        while let Ok(evt) = rx.recv().await {
            if let Ok(txt) = serde_json::to_string(&evt) {
                if sender.send(Message::Text(txt)).await.is_err() {
                    break;
                }
            }
        }
    });

    let cmd_state = state.clone();
    let recv_task = tokio::spawn(async move {
        while let Some(Ok(Message::Text(txt))) = receiver.next().await {
            if let Ok(cmd) = serde_json::from_str::<DaemonCommand>(&txt) {
                apply_command(&cmd_state, cmd).await;
            }
        }
    });

    tokio::select! {
        _ = send_task => {},
        _ = recv_task => {},
    }
}

async fn run_simulator(tx: mpsc::Sender<RawTlsChunk>) {
    let mut seq = 1u64;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(6)).await;
        let conn_id = RawTlsChunk::make_connection_id(8800, seq);
        seq += 1;

        let now = || {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0)
        };

        let req = concat!(
            "POST /v1/chat/completions HTTP/1.1\r\n",
            "Host: api.openai.com\r\n",
            "Content-Type: application/json\r\n\r\n",
            r#"{"model":"gpt-4o-mini","stream":true,"messages":[{"role":"user","content":"Summarize system telemetry"}]}"#
        );
        let _ = tx
            .send(RawTlsChunk {
                pid: 8800,
                process_name: "aider-agent".into(),
                container_name: None,
                connection_id: conn_id,
                direction: Direction::OutboundRequest,
                timestamp_ns: now(),
                payload: req.as_bytes().to_vec(),
            })
            .await;

        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
        let _ = tx
            .send(RawTlsChunk {
                pid: 8800,
                process_name: "aider-agent".into(),
                container_name: None,
                connection_id: conn_id,
                direction: Direction::InboundResponse,
                timestamp_ns: now(),
                payload: head.as_bytes().to_vec(),
            })
            .await;

        for token in ["System ", "telemetry ", "looks ", "healthy ", "at 60fps."] {
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            let line = format!(
                "data: {{\"model\":\"gpt-4o-mini\",\"choices\":[{{\"delta\":{{\"content\":\"{token}\"}}}}]}}\n\n"
            );
            let _ = tx
                .send(RawTlsChunk {
                    pid: 8800,
                    process_name: "aider-agent".into(),
                    container_name: None,
                    connection_id: conn_id,
                    direction: Direction::InboundResponse,
                    timestamp_ns: now(),
                    payload: line.into_bytes(),
                })
                .await;
        }

        let done = "data: {\"model\":\"gpt-4o-mini\",\"choices\":[],\"usage\":{\"prompt_tokens\":24,\"completion_tokens\":5}}\n\ndata: [DONE]\n\n";
        let _ = tx
            .send(RawTlsChunk {
                pid: 8800,
                process_name: "aider-agent".into(),
                container_name: None,
                connection_id: conn_id,
                direction: Direction::InboundResponse,
                timestamp_ns: now(),
                payload: done.as_bytes().to_vec(),
            })
            .await;
    }
}
