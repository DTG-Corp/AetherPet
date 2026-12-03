//! Watches `~/Library/Application Support/Grok Bot/sand-client-persistence/*.blob`
//! (Base32-encoded `.transcript.replicas.<uuid>.blob` files) to capture Grok Bot turns
//! in real time when traffic goes through `api2.cursor.sh` instead of `api.x.ai`.

use monitor_common::LlmProvider;
use monitor_core::MonitorEngine;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use tokio::sync::Mutex;
use tracing::{debug, info};

const DEFAULT_GROK_MODEL: &str = "grok-3";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedGrokEntry {
    pub id: String,
    pub request_id: Option<String>,
    pub is_user: bool,
    pub text: String,
}

/// Decodes an uppercase/lowercase RFC 4648 Base32 string (with or without `=` padding).
pub fn decode_base32_key(encoded: &str) -> Option<String> {
    let mut bits: u32 = 0;
    let mut bit_count: u8 = 0;
    let mut out = Vec::with_capacity(encoded.len() * 5 / 8);

    for b in encoded.bytes() {
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a',
            b'2'..=b'7' => b - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | (val as u32);
        bit_count += 5;
        if bit_count >= 8 {
            bit_count -= 8;
            out.push(((bits >> bit_count) & 0xFF) as u8);
        }
    }

    String::from_utf8(out).ok()
}

/// Returns `true` if a `.blob` filename decodes to a Grok Bot transcript replica key.
pub fn is_transcript_replica_blob(path: &Path) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("blob") {
        return false;
    }
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    decode_base32_key(stem)
        .map(|k| k.contains(".transcript.replicas."))
        .unwrap_or(false)
}

/// Extracts a human-readable text payload from a `Grok Bot` transcript `entries[]` item.
pub fn parse_grok_entry(entry: &Value) -> Option<ParsedGrokEntry> {
    let id = entry.get("id").and_then(|v| v.as_str())?.to_string();
    let kind = entry.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let request_id = entry
        .get("requestId")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    if kind == "message" {
        let role = entry.get("role").and_then(|v| v.as_str()).unwrap_or("");
        if role != "user" {
            return None;
        }
        let text = entry
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if text.is_empty() {
            return None;
        }
        return Some(ParsedGrokEntry {
            id,
            request_id,
            is_user: true,
            text,
        });
    }

    if kind == "send-message" {
        let msg = entry.get("message")?;
        let msg_type = msg.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let text = match msg_type {
            "text" => msg
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            "widget" => {
                let title = msg
                    .get("widget")
                    .and_then(|w| w.get("title").or_else(|| w.get("kind")))
                    .and_then(|v| v.as_str())
                    .unwrap_or("widget");
                format!("[Grok widget: {title}]")
            }
            "attachment" => {
                let name = msg
                    .get("file_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("attachment");
                format!("[Grok attachment: {name}]")
            }
            "connector" => {
                let server = msg
                    .get("serverId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("connector");
                format!("[Grok connector: {server}]")
            }
            _ => String::new(),
        };
        if text.is_empty() {
            return None;
        }
        return Some(ParsedGrokEntry {
            id,
            request_id,
            is_user: false,
            text,
        });
    }

    None
}

/// Parses a full `.transcript.replicas.*.blob` JSON document into ordered entries.
pub fn parse_transcript_blob(raw: &str) -> Vec<ParsedGrokEntry> {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(entries) = val
        .get("value")
        .and_then(|v| v.get("entries"))
        .and_then(|e| e.as_array())
    else {
        return Vec::new();
    };
    entries.iter().filter_map(parse_grok_entry).collect()
}

fn grok_bot_persistence_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        dirs::home_dir().map(|h| {
            h.join("Library")
                .join("Application Support")
                .join("Grok Bot")
                .join("sand-client-persistence")
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        dirs::config_dir().map(|c| c.join("Grok Bot").join("sand-client-persistence"))
    }
}

/// Spawns a background task that polls `Grok Bot` transcript replica `.blob` files
/// and records new bot turns into `MonitorEngine`.
pub fn spawn_grok_bot_watcher(engine: Arc<Mutex<MonitorEngine>>) {
    let Some(persistence_dir) = grok_bot_persistence_dir() else {
        return;
    };
    info!(dir = %persistence_dir.display(), "Grok Bot persistence watcher enabled");

    tokio::spawn(async move {
        let mut last_mtimes: HashMap<PathBuf, SystemTime> = HashMap::new();
        let mut seen_ids: HashMap<PathBuf, HashSet<String>> = HashMap::new();
        let mut prompts_by_req: HashMap<String, String> = HashMap::new();
        let mut last_prompt_by_file: HashMap<PathBuf, String> = HashMap::new();
        let mut initialized = false;

        loop {
            if persistence_dir.exists() {
                if let Ok(dir_entries) = std::fs::read_dir(&persistence_dir) {
                    for dir_entry in dir_entries.flatten() {
                        let path = dir_entry.path();
                        if !path.is_file() || !is_transcript_replica_blob(&path) {
                            continue;
                        }

                        let Ok(meta) = std::fs::metadata(&path) else {
                            continue;
                        };
                        let Ok(mtime) = meta.modified() else {
                            continue;
                        };

                        if last_mtimes.get(&path) == Some(&mtime) {
                            continue;
                        }
                        last_mtimes.insert(path.clone(), mtime);

                        let Ok(raw) = std::fs::read_to_string(&path) else {
                            continue;
                        };
                        let parsed = parse_transcript_blob(&raw);
                        let seen = seen_ids.entry(path.clone()).or_default();

                        if !initialized {
                            for item in parsed {
                                if item.is_user {
                                    if let Some(req_id) = &item.request_id {
                                        prompts_by_req.insert(req_id.clone(), item.text.clone());
                                    }
                                    last_prompt_by_file.insert(path.clone(), item.text);
                                }
                                seen.insert(item.id);
                            }
                            continue;
                        }

                        for item in parsed {
                            if !seen.insert(item.id) {
                                continue;
                            }
                            if item.is_user {
                                if let Some(req_id) = &item.request_id {
                                    prompts_by_req.insert(req_id.clone(), item.text.clone());
                                }
                                last_prompt_by_file.insert(path.clone(), item.text);
                            } else {
                                let prompt = item
                                    .request_id
                                    .as_ref()
                                    .and_then(|rid| prompts_by_req.get(rid))
                                    .or_else(|| last_prompt_by_file.get(&path))
                                    .cloned()
                                    .unwrap_or_default();

                                debug!(
                                    file = %path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                                    chars = item.text.len(),
                                    "Captured Grok Bot turn"
                                );
                                let mut eng = engine.lock().await;
                                eng.record_external_call(
                                    "Grok Bot".to_string(),
                                    LlmProvider::XaiGrok,
                                    DEFAULT_GROK_MODEL.to_string(),
                                    prompt,
                                    item.text,
                                    0,
                                    0,
                                );
                            }
                        }
                    }
                }
            }
            initialized = true;
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_grok_bot_transcript_blob_filename() {
        let stem = "onqw4zbomnwgszlooqxhg3djmnss4yldmnxxk3tufzqxk5digastoq3vonsxexzqgffvcnkcieydmrkkjnkdassdkrgvqwssjjitcssofz2heyloonrxe2lqoqxhezlqnruwgyltfy2tsmdcgjsdeyznmu4wezrngq2temrnme2gcojngntgezjtgrrggnbxgrra";
        let decoded = decode_base32_key(stem).unwrap();
        assert!(decoded.contains(".transcript.replicas."));
        assert!(is_transcript_replica_blob(Path::new(&format!("{stem}.blob"))));
        assert!(!is_transcript_replica_blob(Path::new(
            "onqw4zbomnwgszlooqxhg3djmnss45ljfvwgc6lpov2a.blob"
        )));
    }

    #[test]
    fn parses_grok_bot_user_and_assistant_entries() {
        let raw = r#"{
            "schemaVersion": 1,
            "value": {
                "entries": [
                    {
                        "kind": "message",
                        "id": "t0u",
                        "role": "user",
                        "content": "Summarize BTC news today",
                        "requestId": "req-123"
                    },
                    {
                        "kind": "send-message",
                        "id": "t0s0",
                        "requestId": "req-123",
                        "message": {
                            "type": "text",
                            "content": "Here is today's summary..."
                        }
                    }
                ]
            }
        }"#;

        let parsed = parse_transcript_blob(raw);
        assert_eq!(parsed.len(), 2);
        assert!(parsed[0].is_user);
        assert_eq!(parsed[0].text, "Summarize BTC news today");
        assert!(!parsed[1].is_user);
        assert_eq!(parsed[1].request_id.as_deref(), Some("req-123"));
        assert_eq!(parsed[1].text, "Here is today's summary...");
    }
}
