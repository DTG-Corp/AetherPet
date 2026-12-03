//! Watches `~/.gemini/antigravity-cli/brain/*/.system_generated/logs/transcript.jsonl`
//! to capture exact token usage from Antigravity CLI (`agy`) turns in real time.

use monitor_common::LlmProvider;
use monitor_core::MonitorEngine;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{debug, info};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTranscriptTurn {
    pub model: String,
    pub input_tokens: u32,
    pub cache_read_tokens: u32,
    pub output_tokens: u32,
    pub response_preview: String,
}

/// Parses a single JSONL line from Antigravity CLI's `transcript.jsonl`.
pub fn parse_transcript_line(line: &str) -> Option<(Option<String>, Option<ParsedTranscriptTurn>)> {
    let val: Value = serde_json::from_str(line).ok()?;
    let step_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");

    if step_type == "USER_INPUT" {
        let content = val
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        return Some((Some(content), None));
    }

    if step_type == "PLANNER_RESPONSE" {
        let input_tokens = val.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let cache_read_tokens = val
            .get("cache_read_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        let output_tokens = val
            .get("output_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;

        if input_tokens == 0 && output_tokens == 0 {
            return None;
        }

        let model = val
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or("gemini")
            .to_string();

        let response_preview = val
            .get("response")
            .and_then(|v| v.as_str())
            .or_else(|| val.get("thinking").and_then(|v| v.as_str()))
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                let tools = val
                    .get("tool_calls")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|t| t.get("name").and_then(|n| n.as_str()))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                if tools.is_empty() {
                    "Antigravity response".to_string()
                } else {
                    format!("Tools: {tools}")
                }
            });

        return Some((
            None,
            Some(ParsedTranscriptTurn {
                model,
                input_tokens,
                cache_read_tokens,
                output_tokens,
                response_preview,
            }),
        ));
    }

    None
}

/// Spawns a background task that tails all Antigravity CLI `transcript.jsonl` files.
pub fn spawn_antigravity_watcher(engine: Arc<Mutex<MonitorEngine>>) {
    let Some(home) = dirs::home_dir() else {
        return;
    };
    let brain_dir = home.join(".gemini").join("antigravity-cli").join("brain");
    info!(dir = %brain_dir.display(), "Antigravity CLI transcript watcher enabled");

    tokio::spawn(async move {
        let mut offsets: HashMap<PathBuf, u64> = HashMap::new();
        let mut last_prompts: HashMap<PathBuf, String> = HashMap::new();
        let mut initialized = false;

        loop {
            if brain_dir.exists() {
                if let Ok(entries) = std::fs::read_dir(&brain_dir) {
                    for entry in entries.flatten() {
                        let log_path = entry
                            .path()
                            .join(".system_generated")
                            .join("logs")
                            .join("transcript.jsonl");
                        if !log_path.is_file() {
                            continue;
                        }

                        let file_len = std::fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);
                        if !offsets.contains_key(&log_path) {
                            // On initial startup, start tailing from the end of existing transcripts
                            // so historical sessions aren't replayed. New conversations start at 0.
                            let start_pos = if !initialized { file_len } else { 0 };
                            offsets.insert(log_path.clone(), start_pos);
                            if start_pos == file_len {
                                continue;
                            }
                        }

                        let prev_offset = *offsets.get(&log_path).unwrap_or(&0);
                        if file_len <= prev_offset {
                            if file_len < prev_offset {
                                offsets.insert(log_path.clone(), 0);
                            }
                            continue;
                        }

                        if let Ok(mut file) = std::fs::File::open(&log_path) {
                            if file.seek(SeekFrom::Start(prev_offset)).is_ok() {
                                let mut reader = BufReader::new(file);
                                let mut line = String::new();
                                let mut cur_offset = prev_offset;
                                while let Ok(n) = reader.read_line(&mut line) {
                                    if n == 0 {
                                        break;
                                    }
                                    cur_offset += n as u64;
                                    if let Some((prompt_opt, turn_opt)) =
                                        parse_transcript_line(line.trim())
                                    {
                                        if let Some(p) = prompt_opt {
                                            last_prompts.insert(log_path.clone(), p);
                                        }
                                        if let Some(turn) = turn_opt {
                                            let prompt_preview = last_prompts
                                                .get(&log_path)
                                                .cloned()
                                                .unwrap_or_default();
                                            let total_in =
                                                turn.input_tokens + turn.cache_read_tokens;
                                            debug!(
                                                model = %turn.model,
                                                in_tok = total_in,
                                                out_tok = turn.output_tokens,
                                                "Captured Antigravity CLI turn"
                                            );
                                            let mut eng = engine.lock().await;
                                            eng.record_external_call(
                                                "antigravity-cli".to_string(),
                                                LlmProvider::GoogleGemini,
                                                turn.model,
                                                prompt_preview,
                                                turn.response_preview,
                                                total_in,
                                                turn.output_tokens,
                                            );
                                        }
                                    }
                                    line.clear();
                                }
                                offsets.insert(log_path, cur_offset);
                            }
                        }
                    }
                }
            }
            initialized = true;
            tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_antigravity_planner_response_tokens() {
        let line = r#"{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-03T07:45:51Z","model":"gemini-4-hydrogen-medium","input_tokens":22931,"cache_read_tokens":1200,"output_tokens":153,"tool_calls":[{"name":"read_file"}]}"#;
        let (prompt, turn) = parse_transcript_line(line).unwrap();
        assert!(prompt.is_none());
        let t = turn.unwrap();
        assert_eq!(t.model, "gemini-4-hydrogen-medium");
        assert_eq!(t.input_tokens, 22931);
        assert_eq!(t.cache_read_tokens, 1200);
        assert_eq!(t.output_tokens, 153);
        assert_eq!(t.response_preview, "Tools: read_file");
    }
}
