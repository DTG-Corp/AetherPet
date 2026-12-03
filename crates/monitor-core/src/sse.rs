//! Real-time Server-Sent Events (SSE) parser and provider-specific payload extractors.

use monitor_common::LlmProvider;
use serde_json::Value;

/// Extracted metadata from an outbound LLM API JSON request body.
#[derive(Debug, Clone, Default)]
pub struct ExtractedRequestInfo {
    pub model: String,
    pub prompt_preview: String,
    pub prompt_text_for_counting: String,
    pub is_stream: bool,
}

/// Extracted delta or usage info from a single SSE event or non-streaming JSON response.
#[derive(Debug, Clone, Default)]
pub struct ExtractedResponseDelta {
    pub model: Option<String>,
    pub text_delta: String,
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: Option<u32>,
    pub is_done: bool,
}

/// Incremental SSE line parser that buffers partial lines across TCP/TLS chunks.
#[derive(Debug, Default)]
pub struct SseParser {
    line_buf: String,
    current_event: Option<String>,
    data_lines: Vec<String>,
}

/// A single parsed SSE frame (`event` + `data`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseFrame {
    pub event: Option<String>,
    pub data: String,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds UTF-8 bytes into the SSE buffer and emits any complete SSE frames.
    pub fn push_bytes(&mut self, bytes: &[u8]) -> Vec<SseFrame> {
        let text = String::from_utf8_lossy(bytes);
        self.line_buf.push_str(&text);
        let mut frames = Vec::new();

        while let Some(newline_idx) = self.line_buf.find('\n') {
            let mut line = self.line_buf[..newline_idx].to_string();
            self.line_buf.drain(..=newline_idx);
            if line.ends_with('\r') {
                line.pop();
            }

            if line.is_empty() {
                if !self.data_lines.is_empty() {
                    frames.push(SseFrame {
                        event: self.current_event.take(),
                        data: self.data_lines.join("\n"),
                    });
                    self.data_lines.clear();
                } else {
                    self.current_event = None;
                }
                continue;
            }

            if line.starts_with(':') {
                // SSE comment / keepalive.
                continue;
            }

            if let Some(rest) = line.strip_prefix("event:") {
                self.current_event = Some(rest.trim().to_string());
            } else if let Some(rest) = line.strip_prefix("data:") {
                self.data_lines.push(rest.trim_start().to_string());
            }
        }

        frames
    }

    /// Flushes any trailing buffered frame if the stream closed without a trailing blank line.
    pub fn finish(&mut self) -> Vec<SseFrame> {
        if !self.line_buf.is_empty() {
            let extra = std::mem::take(&mut self.line_buf);
            for line in extra.lines() {
                if let Some(rest) = line.strip_prefix("data:") {
                    self.data_lines.push(rest.trim_start().to_string());
                }
            }
        }
        if !self.data_lines.is_empty() {
            vec![SseFrame {
                event: self.current_event.take(),
                data: std::mem::take(&mut self.data_lines).join("\n"),
            }]
        } else {
            Vec::new()
        }
    }
}

/// Extracts model name and prompt text from an outbound LLM API request body.
pub fn extract_request_info(
    provider: &LlmProvider,
    path: &str,
    body: &[u8],
) -> ExtractedRequestInfo {
    let mut info = ExtractedRequestInfo {
        model: infer_model_from_path(provider, path).unwrap_or_else(|| "unknown".to_string()),
        ..Default::default()
    };

    let Ok(json) = serde_json::from_slice::<Value>(body) else {
        return info;
    };

    if let Some(m) = json.get("model").and_then(|v| v.as_str()) {
        info.model = m.to_string();
    }
    info.is_stream = json.get("stream").and_then(|v| v.as_bool()).unwrap_or(false)
        || path.contains("streamGenerateContent");

    let mut prompt_parts = Vec::new();
    // OpenAI / Anthropic / Groq / OpenRouter / Ollama `messages` array
    if let Some(messages) = json.get("messages").and_then(|v| v.as_array()) {
        for msg in messages {
            if let Some(content) = msg.get("content") {
                collect_text_from_value(content, &mut prompt_parts);
            }
        }
    }
    // Anthropic top-level `system`
    if let Some(sys) = json.get("system") {
        collect_text_from_value(sys, &mut prompt_parts);
    }
    // OpenAI Responses API `input` or legacy `prompt`
    if let Some(input) = json.get("input") {
        collect_text_from_value(input, &mut prompt_parts);
    }
    if let Some(prompt) = json.get("prompt") {
        collect_text_from_value(prompt, &mut prompt_parts);
    }
    // Gemini `contents`
    if let Some(contents) = json.get("contents").and_then(|v| v.as_array()) {
        for item in contents {
            if let Some(parts) = item.get("parts").and_then(|v| v.as_array()) {
                for p in parts {
                    if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                        prompt_parts.push(t.to_string());
                    }
                }
            }
        }
    }

    let full_prompt = prompt_parts.join("\n");
    info.prompt_preview = truncate_preview(&full_prompt, 500);
    info.prompt_text_for_counting = full_prompt;
    info
}

/// Parses a single SSE frame from an LLM provider into text delta & usage fields.
pub fn parse_sse_frame(provider: &LlmProvider, frame: &SseFrame) -> ExtractedResponseDelta {
    let data = frame.data.trim();
    if data == "[DONE]" {
        return ExtractedResponseDelta {
            is_done: true,
            ..Default::default()
        };
    }

    let Ok(json) = serde_json::from_str::<Value>(data) else {
        return ExtractedResponseDelta::default();
    };

    parse_provider_json_chunk(provider, frame.event.as_deref(), &json)
}

/// Parses a complete non-streaming JSON response body from an LLM provider.
pub fn parse_non_streaming_response(
    provider: &LlmProvider,
    body: &[u8],
) -> ExtractedResponseDelta {
    let Ok(json) = serde_json::from_slice::<Value>(body) else {
        return ExtractedResponseDelta::default();
    };
    let mut delta = parse_provider_json_chunk(provider, None, &json);
    delta.is_done = true;
    delta
}

fn parse_provider_json_chunk(
    provider: &LlmProvider,
    event_name: Option<&str>,
    json: &Value,
) -> ExtractedResponseDelta {
    let mut out = ExtractedResponseDelta::default();

    if let Some(m) = json.get("model").and_then(|v| v.as_str()) {
        out.model = Some(m.to_string());
    }

    match provider {
        LlmProvider::Anthropic => {
            // Anthropic SSE: message_start, content_block_delta, message_delta, message_stop
            if event_name == Some("message_stop")
                || json.get("type").and_then(|v| v.as_str()) == Some("message_stop")
            {
                out.is_done = true;
            }
            if let Some(msg) = json.get("message") {
                if let Some(m) = msg.get("model").and_then(|v| v.as_str()) {
                    out.model = Some(m.to_string());
                }
                if let Some(u) = msg.get("usage") {
                    out.prompt_tokens = u
                        .get("input_tokens")
                        .and_then(|v| v.as_u64())
                        .map(|n| n as u32);
                }
            }
            if let Some(delta) = json.get("delta") {
                if let Some(t) = delta.get("text").and_then(|v| v.as_str()) {
                    out.text_delta.push_str(t);
                }
            }
            if let Some(u) = json.get("usage") {
                if let Some(inp) = u.get("input_tokens").and_then(|v| v.as_u64()) {
                    out.prompt_tokens = Some(inp as u32);
                }
                if let Some(out_tok) = u.get("output_tokens").and_then(|v| v.as_u64()) {
                    out.completion_tokens = Some(out_tok as u32);
                }
            }
            // Non-streaming Anthropic response (`content: [{type: "text", text: "..."}]`)
            if let Some(content) = json.get("content").and_then(|v| v.as_array()) {
                for block in content {
                    if let Some(t) = block.get("text").and_then(|v| v.as_str()) {
                        out.text_delta.push_str(t);
                    }
                }
            }
        }
        LlmProvider::GoogleGemini => {
            if let Some(candidates) = json.get("candidates").and_then(|v| v.as_array()) {
                for cand in candidates {
                    if let Some(parts) = cand
                        .get("content")
                        .and_then(|c| c.get("parts"))
                        .and_then(|p| p.as_array())
                    {
                        for part in parts {
                            if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                                out.text_delta.push_str(t);
                            }
                        }
                    }
                }
            }
            if let Some(meta) = json.get("usageMetadata") {
                out.prompt_tokens = meta
                    .get("promptTokenCount")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as u32);
                out.completion_tokens = meta
                    .get("candidatesTokenCount")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as u32);
            }
        }
        _ => {
            // OpenAI, Groq, OpenRouter, Ollama, and OpenAI-compatible endpoints
            if let Some(choices) = json.get("choices").and_then(|v| v.as_array()) {
                for choice in choices {
                    if let Some(t) = choice
                        .get("delta")
                        .and_then(|d| d.get("content"))
                        .and_then(|v| v.as_str())
                    {
                        out.text_delta.push_str(t);
                    } else if let Some(t) = choice
                        .get("message")
                        .and_then(|m| m.get("content"))
                        .and_then(|v| v.as_str())
                    {
                        out.text_delta.push_str(t);
                    } else if let Some(t) = choice.get("text").and_then(|v| v.as_str()) {
                        out.text_delta.push_str(t);
                    }
                }
            }
            // Ollama native format
            if let Some(t) = json
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|v| v.as_str())
            {
                out.text_delta.push_str(t);
            } else if let Some(t) = json.get("response").and_then(|v| v.as_str()) {
                out.text_delta.push_str(t);
            }
            if json.get("done").and_then(|v| v.as_bool()) == Some(true) {
                out.is_done = true;
            }

            if let Some(u) = json.get("usage") {
                out.prompt_tokens = u
                    .get("prompt_tokens")
                    .or_else(|| u.get("input_tokens"))
                    .and_then(|v| v.as_u64())
                    .map(|n| n as u32);
                out.completion_tokens = u
                    .get("completion_tokens")
                    .or_else(|| u.get("output_tokens"))
                    .and_then(|v| v.as_u64())
                    .map(|n| n as u32);
            }
        }
    }

    out
}

fn infer_model_from_path(provider: &LlmProvider, path: &str) -> Option<String> {
    if matches!(provider, LlmProvider::GoogleGemini) {
        // e.g. /v1beta/models/gemini-2.5-flash:streamGenerateContent
        if let Some(idx) = path.find("/models/") {
            let rest = &path[idx + 8..];
            let model = rest.split(':').next().unwrap_or(rest);
            if !model.is_empty() {
                return Some(model.to_string());
            }
        }
    }
    None
}

fn collect_text_from_value(val: &Value, out: &mut Vec<String>) {
    match val {
        Value::String(s) => out.push(s.clone()),
        Value::Array(arr) => {
            for item in arr {
                if let Some(t) = item.get("text").and_then(|v| v.as_str()) {
                    out.push(t.to_string());
                } else {
                    collect_text_from_value(item, out);
                }
            }
        }
        _ => {}
    }
}

pub fn truncate_preview(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}
