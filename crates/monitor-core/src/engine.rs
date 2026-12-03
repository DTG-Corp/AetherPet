//! Core stream correlation engine: reassembles `RawTlsChunk`s into LLM events and DB records.

use crate::compression::decompress_payload;
use crate::http_parser::{
    try_parse_http1_request, try_parse_http1_response, ChunkedDecoder, Http2FrameSniffer,
};
use crate::pricing::{PricingTable, TokenCounter};
use crate::sse::{
    extract_request_info, parse_non_streaming_response, parse_sse_frame, truncate_preview,
    SseParser,
};
use crate::storage::StorageHandle;
use monitor_common::{
    AlertReason, Direction, LlmCallRecord, LlmProvider, PetEvent, RawTlsChunk,
};
use std::collections::{HashMap, VecDeque};
use tokio::sync::broadcast;

const LOOP_WINDOW_NS: u64 = 60 * 1_000_000_000;
const LOOP_THRESHOLD_CALLS: usize = 10;

/// Configuration for anomaly/cost alerting.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub max_session_cost_usd: f64,
    pub loop_threshold_per_min: usize,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            max_session_cost_usd: 5.0,
            loop_threshold_per_min: LOOP_THRESHOLD_CALLS,
        }
    }
}

struct ConnectionState {
    connection_id: u64,
    pid: u32,
    process_name: String,
    container_name: Option<String>,
    provider: LlmProvider,
    model: String,
    prompt_preview: String,
    prompt_text: String,
    request_buf: Vec<u8>,
    request_parsed: bool,
    response_buf: Vec<u8>,
    response_head_parsed: bool,
    status_code: u16,
    is_chunked: bool,
    is_sse: bool,
    content_encoding: Option<String>,
    chunked_decoder: ChunkedDecoder,
    sse_parser: SseParser,
    http2_req_sniffer: Option<Http2FrameSniffer>,
    http2_res_sniffer: Option<Http2FrameSniffer>,
    raw_response_body: Vec<u8>,
    response_text: String,
    prompt_tokens: Option<u32>,
    completion_tokens: Option<u32>,
    streamed_tokens: u32,
    start_ns: u64,
    first_token_ns: Option<u64>,
    completed: bool,
}

impl ConnectionState {
    fn new(chunk: &RawTlsChunk) -> Self {
        Self {
            connection_id: chunk.connection_id,
            pid: chunk.pid,
            process_name: chunk.process_name.clone(),
            container_name: chunk.container_name.clone(),
            provider: LlmProvider::Unknown("unknown".into()),
            model: "unknown".into(),
            prompt_preview: String::new(),
            prompt_text: String::new(),
            request_buf: Vec::new(),
            request_parsed: false,
            response_buf: Vec::new(),
            response_head_parsed: false,
            status_code: 0,
            is_chunked: false,
            is_sse: false,
            content_encoding: None,
            chunked_decoder: ChunkedDecoder::new(),
            sse_parser: SseParser::new(),
            http2_req_sniffer: None,
            http2_res_sniffer: None,
            raw_response_body: Vec::new(),
            response_text: String::new(),
            prompt_tokens: None,
            completion_tokens: None,
            streamed_tokens: 0,
            start_ns: chunk.timestamp_ns,
            first_token_ns: None,
            completed: false,
        }
    }
}

/// Stateful stream processor converting `RawTlsChunk`s into `PetEvent`s and persisted records.
pub struct MonitorEngine {
    connections: HashMap<u64, ConnectionState>,
    process_call_history: HashMap<String, VecDeque<u64>>,
    session_cost_usd: f64,
    session_prompt_tokens: u64,
    session_completion_tokens: u64,
    high_cost_alerted: bool,
    paused: bool,
    config: EngineConfig,
    pricing: PricingTable,
    token_counter: TokenCounter,
    event_tx: broadcast::Sender<PetEvent>,
    storage: Option<StorageHandle>,
}

impl MonitorEngine {
    pub fn new(
        config: EngineConfig,
        event_tx: broadcast::Sender<PetEvent>,
        storage: Option<StorageHandle>,
    ) -> Self {
        Self {
            connections: HashMap::new(),
            process_call_history: HashMap::new(),
            session_cost_usd: 0.0,
            session_prompt_tokens: 0,
            session_completion_tokens: 0,
            high_cost_alerted: false,
            paused: false,
            config,
            pricing: PricingTable::default(),
            token_counter: TokenCounter::new(),
            event_tx,
            storage,
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_budget(&mut self, max_session_cost_usd: f64) {
        self.config.max_session_cost_usd = max_session_cost_usd;
        self.high_cost_alerted = self.session_cost_usd >= max_session_cost_usd;
    }

    pub fn active_connection_count(&self) -> usize {
        self.connections.len()
    }

    pub fn session_cost_usd(&self) -> f64 {
        self.session_cost_usd
    }

    pub fn session_prompt_tokens(&self) -> u64 {
        self.session_prompt_tokens
    }

    pub fn session_completion_tokens(&self) -> u64 {
        self.session_completion_tokens
    }

    /// Records a pre-parsed LLM call from a non-TLS source (e.g. Antigravity CLI transcript logs),
    /// emitting live `PetEvent`s, updating session totals, and persisting to SQLite.
    pub fn record_external_call(
        &mut self,
        process_name: String,
        provider: LlmProvider,
        model: String,
        prompt_preview: String,
        response_preview: String,
        prompt_tokens: u32,
        completion_tokens: u32,
    ) {
        if self.paused {
            return;
        }
        let now_ms = chrono::Utc::now().timestamp_millis();
        let conn_id = (now_ms as u64) ^ 0xA7E4_0000;

        let started = PetEvent::ConnectionStarted {
            connection_id: conn_id,
            pid: 0,
            process_name: process_name.clone(),
            container_name: None,
            provider: provider.clone(),
            model: model.clone(),
            timestamp_ms: now_ms,
        };
        let _ = self.event_tx.send(started);

        if completion_tokens > 0 {
            let chunk_evt = PetEvent::TokenChunkReceived {
                connection_id: conn_id,
                delta_tokens: completion_tokens,
                current_tps: (completion_tokens as f64).max(12.0),
                text_preview: Some(truncate_preview(&response_preview, 40)),
            };
            let _ = self.event_tx.send(chunk_evt);
        }

        let prompt_tokens = if prompt_tokens == 0 && !prompt_preview.is_empty() {
            self.token_counter.count(&model, &prompt_preview)
        } else {
            prompt_tokens
        };
        let completion_tokens = if completion_tokens == 0 && !response_preview.is_empty() {
            self.token_counter.count(&model, &response_preview)
        } else {
            completion_tokens
        };

        let cost_usd =
            self.pricing
                .estimate_cost_usd(&model, prompt_tokens, completion_tokens);
        self.session_cost_usd += cost_usd;
        self.session_prompt_tokens += prompt_tokens as u64;
        self.session_completion_tokens += completion_tokens as u64;

        let completed = PetEvent::RequestCompleted {
            connection_id: conn_id,
            prompt_tokens,
            completion_tokens,
            cost_usd,
            ttft_ms: 0,
            total_ms: 0,
        };
        let _ = self.event_tx.send(completed);

        if let Some(storage) = &self.storage {
            storage.record_call_nonblocking(LlmCallRecord {
                id: None,
                connection_id: conn_id,
                pid: 0,
                process_name,
                container_name: None,
                provider: provider.display_name().to_string(),
                model,
                prompt_preview: truncate_preview(&prompt_preview, 500),
                response_preview: truncate_preview(&response_preview, 500),
                prompt_tokens,
                completion_tokens,
                cost_usd,
                ttft_ms: 0,
                total_ms: 0,
                status_code: 200,
                created_at_ms: now_ms,
            });
        }
    }

    /// Processes a single `RawTlsChunk` and returns any `PetEvent`s generated synchronously.
    /// Events are also broadcast on `event_tx`.
    pub fn process_chunk(&mut self, chunk: RawTlsChunk) -> Vec<PetEvent> {
        if self.paused {
            return Vec::new();
        }

        let conn_id = chunk.connection_id;
        let direction = chunk.direction;
        let ts_ns = chunk.timestamp_ns;

        let is_new = !self.connections.contains_key(&conn_id);
        if is_new {
            self.connections
                .insert(conn_id, ConnectionState::new(&chunk));
        }

        let mut emitted = Vec::new();
        let mut should_finalize = false;
        let mut loop_alert_info: Option<(String, usize)> = None;

        {
            let state = self.connections.get_mut(&conn_id).expect("inserted above");
            match direction {
                Direction::OutboundRequest => {
                    if state.http2_req_sniffer.is_none()
                        && Http2FrameSniffer::looks_like_http2(&chunk.payload)
                    {
                        state.http2_req_sniffer = Some(Http2FrameSniffer::new());
                        state.http2_res_sniffer = Some(Http2FrameSniffer::new());
                    }

                    if let Some(sniffer) = state.http2_req_sniffer.as_mut() {
                        for frame in sniffer.push(&chunk.payload) {
                            if !frame.payload.is_empty() && !state.request_parsed {
                                let info = extract_request_info(
                                    &state.provider,
                                    "/",
                                    &frame.payload,
                                );
                                state.model = info.model;
                                state.prompt_preview = info.prompt_preview;
                                state.prompt_text = info.prompt_text_for_counting;
                                state.request_parsed = true;
                            }
                        }
                    } else {
                        state.request_buf.extend_from_slice(&chunk.payload);
                        if !state.request_parsed {
                            if let Some(req) = try_parse_http1_request(&state.request_buf) {
                                let host = req.host.as_deref().unwrap_or("unknown");
                                let provider = LlmProvider::from_host(host);
                                let body_bytes = decompress_payload(
                                    req.headers.get("content-encoding").map(|s| s.as_str()),
                                    &req.body,
                                )
                                .unwrap_or(req.body);
                                let info = extract_request_info(&provider, &req.path, &body_bytes);

                                state.provider = provider.clone();
                                state.model = info.model.clone();
                                state.prompt_preview = info.prompt_preview;
                                state.prompt_text = info.prompt_text_for_counting;
                                state.request_parsed = true;

                                emitted.push(PetEvent::ConnectionStarted {
                                    connection_id: conn_id,
                                    pid: state.pid,
                                    process_name: state.process_name.clone(),
                                    container_name: state.container_name.clone(),
                                    provider,
                                    model: info.model,
                                    timestamp_ms: chrono::Utc::now().timestamp_millis(),
                                });

                                loop_alert_info = Some((state.process_name.clone(), 0));
                            }
                        } else if let Some(req) = try_parse_http1_request(&state.request_buf) {
                            // Re-extract body if the initial chunk only contained headers.
                            if state.prompt_text.is_empty() && !req.body.is_empty() {
                                let body_bytes = decompress_payload(
                                    req.headers.get("content-encoding").map(|s| s.as_str()),
                                    &req.body,
                                )
                                .unwrap_or(req.body);
                                let info = extract_request_info(
                                    &state.provider,
                                    &req.path,
                                    &body_bytes,
                                );
                                if info.model != "unknown" {
                                    state.model = info.model;
                                }
                                state.prompt_preview = info.prompt_preview;
                                state.prompt_text = info.prompt_text_for_counting;
                            }
                        }
                    }
                }
                Direction::InboundResponse => {
                    if let Some(sniffer) = state.http2_res_sniffer.as_mut() {
                        for frame in sniffer.push(&chunk.payload) {
                            if !frame.payload.is_empty() {
                                let frames = state.sse_parser.push_bytes(&frame.payload);
                                Self::apply_sse_frames(
                                    state,
                                    frames,
                                    ts_ns,
                                    &self.token_counter,
                                    &mut emitted,
                                );
                            }
                            if frame.end_stream {
                                should_finalize = true;
                            }
                        }
                    } else if !state.response_head_parsed {
                        state.response_buf.extend_from_slice(&chunk.payload);
                        if let Some(res) = try_parse_http1_response(&state.response_buf) {
                            state.response_head_parsed = true;
                            state.status_code = res.status_code;
                            state.is_chunked = res.is_chunked;
                            state.is_sse = res.is_sse;
                            state.content_encoding = res.content_encoding;

                            if res.status_code == 429 {
                                emitted.push(PetEvent::AlertTriggered {
                                    reason: AlertReason::RateLimit,
                                    message: format!(
                                        "{} hit HTTP 429 rate limit on {}",
                                        state.process_name,
                                        state.provider.display_name()
                                    ),
                                });
                            }

                            let initial_body = if state.is_chunked {
                                state.chunked_decoder.push(&res.body_remainder)
                            } else {
                                res.body_remainder
                            };

                            if !initial_body.is_empty() {
                                Self::consume_response_body(
                                    state,
                                    &initial_body,
                                    ts_ns,
                                    &self.token_counter,
                                    &mut emitted,
                                );
                            }

                            if (state.is_chunked && state.chunked_decoder.is_finished())
                                || state.completed
                            {
                                should_finalize = true;
                            }
                        }
                    } else {
                        let decoded = if state.is_chunked {
                            state.chunked_decoder.push(&chunk.payload)
                        } else {
                            chunk.payload
                        };

                        if !decoded.is_empty() {
                            Self::consume_response_body(
                                state,
                                &decoded,
                                ts_ns,
                                &self.token_counter,
                                &mut emitted,
                            );
                        }

                        if (state.is_chunked && state.chunked_decoder.is_finished())
                            || state.completed
                        {
                            should_finalize = true;
                        }
                    }
                }
            }
        }

        if let Some((proc_name, _)) = loop_alert_info {
            let count = self.record_process_call(&proc_name, ts_ns);
            if count > self.config.loop_threshold_per_min {
                emitted.push(PetEvent::AlertTriggered {
                    reason: AlertReason::LoopDetected,
                    message: format!(
                        "Loop detected: {} made {} LLM calls in the last 60s",
                        proc_name, count
                    ),
                });
            }
        }

        if should_finalize {
            self.finalize_connection_into(conn_id, ts_ns, &mut emitted);
        }

        for evt in &emitted {
            let _ = self.event_tx.send(evt.clone());
        }

        emitted
    }

    /// Explicitly finalizes an open connection (e.g., on TCP EOF or non-chunked response end).
    pub fn finish_connection(&mut self, connection_id: u64, end_ns: u64) -> Vec<PetEvent> {
        let mut emitted = Vec::new();
        self.finalize_connection_into(connection_id, end_ns, &mut emitted);
        for evt in &emitted {
            let _ = self.event_tx.send(evt.clone());
        }
        emitted
    }

    fn consume_response_body(
        state: &mut ConnectionState,
        bytes: &[u8],
        ts_ns: u64,
        token_counter: &TokenCounter,
        emitted: &mut Vec<PetEvent>,
    ) {
        if state.is_sse {
            let decompressed = if state.content_encoding.is_some() {
                decompress_payload(state.content_encoding.as_deref(), bytes)
                    .unwrap_or_else(|_| bytes.to_vec())
            } else {
                bytes.to_vec()
            };
            let frames = state.sse_parser.push_bytes(&decompressed);
            Self::apply_sse_frames(state, frames, ts_ns, token_counter, emitted);
        } else {
            state.raw_response_body.extend_from_slice(bytes);
        }
    }

    fn apply_sse_frames(
        state: &mut ConnectionState,
        frames: Vec<crate::sse::SseFrame>,
        ts_ns: u64,
        token_counter: &TokenCounter,
        emitted: &mut Vec<PetEvent>,
    ) {
        for frame in frames {
            let delta = parse_sse_frame(&state.provider, &frame);
            if let Some(m) = delta.model {
                if !m.is_empty() {
                    state.model = m;
                }
            }
            if let Some(pt) = delta.prompt_tokens {
                state.prompt_tokens = Some(pt);
            }
            if let Some(ct) = delta.completion_tokens {
                state.completion_tokens = Some(ct);
            }
            if !delta.text_delta.is_empty() {
                if state.first_token_ns.is_none() {
                    state.first_token_ns = Some(ts_ns);
                }
                state.response_text.push_str(&delta.text_delta);
                let dt = token_counter
                    .count(&state.model, &delta.text_delta)
                    .max(1);
                state.streamed_tokens += dt;

                let elapsed_s = ts_ns
                    .saturating_sub(state.first_token_ns.unwrap_or(state.start_ns))
                    as f64
                    / 1_000_000_000.0;
                let current_tps = if elapsed_s > 0.001 {
                    state.streamed_tokens as f64 / elapsed_s
                } else {
                    state.streamed_tokens as f64 * 100.0
                };

                emitted.push(PetEvent::TokenChunkReceived {
                    connection_id: state.connection_id,
                    delta_tokens: dt,
                    current_tps,
                    text_preview: Some(delta.text_delta),
                });
            }
            if delta.is_done {
                state.completed = true;
            }
        }
    }

    fn finalize_connection_into(
        &mut self,
        connection_id: u64,
        end_ns: u64,
        emitted: &mut Vec<PetEvent>,
    ) {
        let Some(mut state) = self.connections.remove(&connection_id) else {
            return;
        };

        if state.is_sse {
            let trailing = state.sse_parser.finish();
            Self::apply_sse_frames(
                &mut state,
                trailing,
                end_ns,
                &self.token_counter,
                emitted,
            );
        } else if !state.raw_response_body.is_empty() {
            let decompressed = decompress_payload(
                state.content_encoding.as_deref(),
                &state.raw_response_body,
            )
            .unwrap_or_else(|_| std::mem::take(&mut state.raw_response_body));
            let parsed = parse_non_streaming_response(&state.provider, &decompressed);
            if let Some(m) = parsed.model {
                state.model = m;
            }
            if let Some(pt) = parsed.prompt_tokens {
                state.prompt_tokens = Some(pt);
            }
            if let Some(ct) = parsed.completion_tokens {
                state.completion_tokens = Some(ct);
            }
            if !parsed.text_delta.is_empty() {
                state.first_token_ns.get_or_insert(end_ns);
                state.response_text = parsed.text_delta;
            }
        }

        let prompt_tokens = state
            .prompt_tokens
            .unwrap_or_else(|| self.token_counter.count(&state.model, &state.prompt_text));
        let completion_tokens = state.completion_tokens.unwrap_or_else(|| {
            if state.streamed_tokens > 0 {
                state.streamed_tokens
            } else {
                self.token_counter.count(&state.model, &state.response_text)
            }
        });

        let cost_usd =
            self.pricing
                .estimate_cost_usd(&state.model, prompt_tokens, completion_tokens);
        self.session_cost_usd += cost_usd;
        self.session_prompt_tokens += prompt_tokens as u64;
        self.session_completion_tokens += completion_tokens as u64;

        let total_ms = end_ns.saturating_sub(state.start_ns) / 1_000_000;
        let ttft_ms = state
            .first_token_ns
            .map(|t| t.saturating_sub(state.start_ns) / 1_000_000)
            .unwrap_or(total_ms);

        emitted.push(PetEvent::RequestCompleted {
            connection_id,
            prompt_tokens,
            completion_tokens,
            cost_usd,
            ttft_ms,
            total_ms,
        });

        if !self.high_cost_alerted && self.session_cost_usd >= self.config.max_session_cost_usd {
            self.high_cost_alerted = true;
            emitted.push(PetEvent::AlertTriggered {
                reason: AlertReason::HighCost,
                message: format!(
                    "Session cost ${:.4} exceeded budget ${:.2}",
                    self.session_cost_usd, self.config.max_session_cost_usd
                ),
            });
        }

        if let Some(storage) = &self.storage {
            let record = LlmCallRecord {
                id: None,
                connection_id,
                pid: state.pid,
                process_name: state.process_name,
                container_name: state.container_name,
                provider: state.provider.display_name().to_string(),
                model: state.model,
                prompt_preview: state.prompt_preview,
                response_preview: truncate_preview(&state.response_text, 500),
                prompt_tokens,
                completion_tokens,
                cost_usd,
                ttft_ms,
                total_ms,
                status_code: state.status_code,
                created_at_ms: chrono::Utc::now().timestamp_millis(),
            };
            storage.record_call_nonblocking(record);
        }
    }

    fn record_process_call(&mut self, process_name: &str, ts_ns: u64) -> usize {
        let queue = self
            .process_call_history
            .entry(process_name.to_string())
            .or_default();
        queue.push_back(ts_ns);
        let cutoff = ts_ns.saturating_sub(LOOP_WINDOW_NS);
        while let Some(&front) = queue.front() {
            if front < cutoff {
                queue.pop_front();
            } else {
                break;
            }
        }
        queue.len()
    }
}
