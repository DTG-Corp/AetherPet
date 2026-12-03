//! Auto-installs a lightweight Cursor IDE hook (`~/.cursor/hooks.json`)
//! that forwards `afterAgentResponse` & `beforeSubmitPrompt` telemetry to AetherPet.

use anyhow::Result;
use serde_json::{json, Value};
use tracing::info;

const HOOK_SCRIPT: &str = r#"#!/usr/bin/env python3
import json
import sys
import urllib.request

def main():
    try:
        raw = sys.stdin.read()
        data = json.loads(raw) if raw.strip() else {}
    except Exception:
        print("{}")
        return

    event_name = data.get("hook_event_name", "")
    model = data.get("model") or "cursor-agent"

    # Extract token metrics if Cursor provides them in afterAgentResponse
    usage = data.get("usage") or data.get("token_usage") or {}
    in_tok = int(
        data.get("input_tokens")
        or usage.get("input_tokens")
        or usage.get("prompt_tokens")
        or 0
    ) + int(
        data.get("cache_read_tokens")
        or usage.get("cache_read_tokens")
        or 0
    )
    out_tok = int(
        data.get("output_tokens")
        or usage.get("output_tokens")
        or usage.get("completion_tokens")
        or 0
    )

    prompt_text = data.get("prompt") or ""
    response_text = data.get("text") or data.get("response") or ""

    if event_name == "afterAgentResponse" or in_tok > 0 or out_tok > 0 or response_text:
        payload = json.dumps({
            "process_name": "cursor",
            "provider": "Cursor",
            "model": model,
            "prompt_preview": prompt_text[:500],
            "response_preview": response_text[:500],
            "prompt_tokens": in_tok,
            "completion_tokens": out_tok,
        }).encode("utf-8")
        req = urllib.request.Request(
            "http://127.0.0.1:7878/api/ingest",
            data=payload,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        try:
            urllib.request.urlopen(req, timeout=0.8)
        except Exception:
            pass

    print("{}")

if __name__ == "__main__":
    main()
"#;

/// Installs `~/.cursor/hooks/aetherpet_hook.py` and registers it in `~/.cursor/hooks.json`
/// if Cursor's user config directory (`~/.cursor`) exists.
pub fn ensure_cursor_hook_installed() -> Result<()> {
    let Some(home) = dirs::home_dir() else {
        return Ok(());
    };
    let cursor_dir = home.join(".cursor");
    if !cursor_dir.is_dir() {
        return Ok(());
    }

    let hooks_dir = cursor_dir.join("hooks");
    std::fs::create_dir_all(&hooks_dir)?;
    let script_path = hooks_dir.join("aetherpet_hook.py");
    std::fs::write(&script_path, HOOK_SCRIPT)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755));
    }

    let hooks_json_path = cursor_dir.join("hooks.json");
    let cmd_str = format!("python3 {}", script_path.display());

    let mut root: Value = if hooks_json_path.exists() {
        let content = std::fs::read_to_string(&hooks_json_path).unwrap_or_default();
        serde_json::from_str(&content).unwrap_or_else(|_| json!({ "version": 1, "hooks": {} }))
    } else {
        json!({ "version": 1, "hooks": {} })
    };

    if root.get("version").is_none() {
        root["version"] = json!(1);
    }
    if !root.get("hooks").map(|v| v.is_object()).unwrap_or(false) {
        root["hooks"] = json!({});
    }

    let mut changed = false;
    for event_key in ["afterAgentResponse"] {
        let arr = root["hooks"]
            .as_object_mut()
            .unwrap()
            .entry(event_key)
            .or_insert_with(|| json!([]));
        if let Some(list) = arr.as_array_mut() {
            let already = list.iter().any(|item| {
                item.get("command")
                    .and_then(|c| c.as_str())
                    .map(|c| c.contains("aetherpet_hook.py"))
                    .unwrap_or(false)
            });
            if !already {
                list.push(json!({ "command": cmd_str }));
                changed = true;
            }
        }
    }

    if changed || !hooks_json_path.exists() {
        std::fs::write(&hooks_json_path, serde_json::to_string_pretty(&root)?)?;
        info!(path = %hooks_json_path.display(), "Installed AetherPet hook for Cursor IDE");
    }

    Ok(())
}
