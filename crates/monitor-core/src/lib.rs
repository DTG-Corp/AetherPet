//! Core HTTP/SSE/token/cost parsing and SQLite persistence engine for AetherPet.

pub mod assistant;
pub mod compression;
pub mod engine;
pub mod http_parser;
pub mod pricing;
pub mod sse;
pub mod storage;

pub use assistant::{AiSummarizer, AssistantEngine, RuleBasedProcessor};
pub use engine::{EngineConfig, MonitorEngine};
pub use pricing::{ModelPrice, PricingTable, TokenCounter};
pub use storage::StorageHandle;

#[cfg(test)]
mod tests {
    use super::*;
    use monitor_common::{AlertReason, Direction, LlmProvider, PetEvent, RawTlsChunk};
    use std::io::Write;
    use tokio::sync::broadcast;

    fn make_chunk(conn_id: u64, dir: Direction, ts_ms: u64, payload: &[u8]) -> RawTlsChunk {
        RawTlsChunk {
            pid: 4242,
            process_name: "python3".to_string(),
            container_name: None,
            connection_id: conn_id,
            direction: dir,
            timestamp_ns: ts_ms * 1_000_000,
            payload: payload.to_vec(),
        }
    }

    #[test]
    fn parses_openai_sse_stream_and_counts_tokens() {
        let (tx, _rx) = broadcast::channel(64);
        let mut engine = MonitorEngine::new(EngineConfig::default(), tx, None);
        let conn_id = RawTlsChunk::make_connection_id(4242, 1001);

        let req_raw = concat!(
            "POST /v1/chat/completions HTTP/1.1\r\n",
            "Host: api.openai.com\r\n",
            "Content-Type: application/json\r\n",
            "Content-Length: 92\r\n\r\n",
            r#"{"model":"gpt-4o-mini","stream":true,"messages":[{"role":"user","content":"Hello world!"}]}"#
        );

        let evts = engine.process_chunk(make_chunk(conn_id, Direction::OutboundRequest, 100, req_raw.as_bytes()));
        assert!(matches!(
            &evts[0],
            PetEvent::ConnectionStarted { provider: LlmProvider::OpenAi, model, .. } if model == "gpt-4o-mini"
        ));

        let res_head = concat!(
            "HTTP/1.1 200 OK\r\n",
            "Content-Type: text/event-stream\r\n",
            "Transfer-Encoding: chunked\r\n\r\n"
        );
        let sse_1 = "data: {\"model\":\"gpt-4o-mini\",\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n";
        let sse_2 = "data: {\"model\":\"gpt-4o-mini\",\"choices\":[{\"delta\":{\"content\":\" there!\"}}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":2}}\n\n";
        let sse_done = "data: [DONE]\n\n";

        let chunk1 = format!("{:x}\r\n{}\r\n", sse_1.len(), sse_1);
        let chunk2 = format!("{:x}\r\n{}\r\n{:x}\r\n{}\r\n0\r\n\r\n", sse_2.len(), sse_2, sse_done.len(), sse_done);

        let mut res_bytes = res_head.as_bytes().to_vec();
        res_bytes.extend_from_slice(chunk1.as_bytes());
        let evts1 = engine.process_chunk(make_chunk(conn_id, Direction::InboundResponse, 220, &res_bytes));
        assert!(evts1.iter().any(|e| matches!(
            e,
            PetEvent::TokenChunkReceived { text_preview: Some(t), .. } if t == "Hi"
        )));

        let evts2 = engine.process_chunk(make_chunk(conn_id, Direction::InboundResponse, 350, chunk2.as_bytes()));
        let completed = evts2
            .iter()
            .find_map(|e| match e {
                PetEvent::RequestCompleted {
                    prompt_tokens,
                    completion_tokens,
                    cost_usd,
                    ttft_ms,
                    total_ms,
                    ..
                } => Some((*prompt_tokens, *completion_tokens, *cost_usd, *ttft_ms, *total_ms)),
                _ => None,
            })
            .expect("expected RequestCompleted event");

        assert_eq!(completed.0, 10);
        assert_eq!(completed.1, 2);
        assert!(completed.2 > 0.0);
        assert_eq!(completed.3, 120);
        assert_eq!(completed.4, 250);
    }

    #[test]
    fn parses_anthropic_sse_stream_events() {
        let (tx, _rx) = broadcast::channel(64);
        let mut engine = MonitorEngine::new(EngineConfig::default(), tx, None);
        let conn_id = RawTlsChunk::make_connection_id(4242, 2002);

        let req_raw = concat!(
            "POST /v1/messages HTTP/1.1\r\n",
            "Host: api.anthropic.com\r\n",
            "Content-Type: application/json\r\n\r\n",
            r#"{"model":"claude-3-5-sonnet-20241022","stream":true,"messages":[{"role":"user","content":"Ping"}]}"#
        );
        engine.process_chunk(make_chunk(conn_id, Direction::OutboundRequest, 1000, req_raw.as_bytes()));

        let res_raw = concat!(
            "HTTP/1.1 200 OK\r\n",
            "Content-Type: text/event-stream\r\n\r\n",
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-3-5-sonnet-20241022\",\"usage\":{\"input_tokens\":14}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Pong!\"}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":3}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );

        let evts = engine.process_chunk(make_chunk(conn_id, Direction::InboundResponse, 1150, res_raw.as_bytes()));
        assert!(evts.iter().any(|e| matches!(
            e,
            PetEvent::TokenChunkReceived { text_preview: Some(t), .. } if t == "Pong!"
        )));
        assert!(evts.iter().any(|e| matches!(
            e,
            PetEvent::RequestCompleted { prompt_tokens: 14, completion_tokens: 3, .. }
        )));
    }

    #[test]
    fn decompresses_gzip_non_streaming_response() {
        let (tx, _rx) = broadcast::channel(64);
        let mut engine = MonitorEngine::new(EngineConfig::default(), tx, None);
        let conn_id = RawTlsChunk::make_connection_id(4242, 3003);

        let req_raw = concat!(
            "POST /v1/chat/completions HTTP/1.1\r\n",
            "Host: api.openai.com\r\n\r\n",
            r#"{"model":"gpt-4o","messages":[{"role":"user","content":"Hi"}]}"#
        );
        engine.process_chunk(make_chunk(conn_id, Direction::OutboundRequest, 10, req_raw.as_bytes()));

        let json_body = r#"{"model":"gpt-4o","choices":[{"message":{"content":"Compressed hello"}}],"usage":{"prompt_tokens":5,"completion_tokens":2}}"#;
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(json_body.as_bytes()).unwrap();
        let gz = encoder.finish().unwrap();

        let mut res_bytes = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Encoding: gzip\r\n\r\n".to_vec();
        res_bytes.extend_from_slice(&gz);

        engine.process_chunk(make_chunk(conn_id, Direction::InboundResponse, 50, &res_bytes));
        let evts = engine.finish_connection(conn_id, 60);
        assert!(evts.iter().any(|e| matches!(
            e,
            PetEvent::RequestCompleted { prompt_tokens: 5, completion_tokens: 2, .. }
        )));
    }

    #[test]
    fn triggers_loop_detection_alert_after_threshold() {
        let (tx, _rx) = broadcast::channel(64);
        let cfg = EngineConfig {
            max_session_cost_usd: 10.0,
            loop_threshold_per_min: 3,
        };
        let mut engine = MonitorEngine::new(cfg, tx, None);

        let mut saw_loop_alert = false;
        for i in 0..4u64 {
            let conn_id = RawTlsChunk::make_connection_id(4242, 5000 + i);
            let req = "POST /v1/chat/completions HTTP/1.1\r\nHost: api.openai.com\r\n\r\n{\"model\":\"gpt-4o-mini\",\"messages\":[]}";
            let evts = engine.process_chunk(make_chunk(conn_id, Direction::OutboundRequest, 100 + i * 10, req.as_bytes()));
            if evts.iter().any(|e| matches!(e, PetEvent::AlertTriggered { reason: AlertReason::LoopDetected, .. })) {
                saw_loop_alert = true;
            }
        }
        assert!(saw_loop_alert);
    }

    #[tokio::test]
    async fn sqlite_storage_persists_and_aggregates_calls() {
        let storage = StorageHandle::open_in_memory().await.unwrap();
        let rec = monitor_common::LlmCallRecord {
            id: None,
            connection_id: 99,
            pid: 100,
            process_name: "agent.py".into(),
            container_name: None,
            provider: "OpenAI".into(),
            model: "gpt-4o-mini".into(),
            prompt_preview: "hello".into(),
            response_preview: "world".into(),
            prompt_tokens: 10,
            completion_tokens: 20,
            cost_usd: 0.0015,
            ttft_ms: 80,
            total_ms: 200,
            status_code: 200,
            created_at_ms: 1700000000000,
        };

        storage.insert_now(&rec).await.unwrap();
        let recent = storage.recent_calls(10).await.unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].process_name, "agent.py");

        let summary = storage.cost_by_process().await.unwrap();
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].request_count, 1);

        let total = storage.total_tokens().await.unwrap();
        assert_eq!(total, 30);
    }
}
