# AetherPet

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2021-orange.svg)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8D8.svg)](https://v2.tauri.app/)
[![Platform](https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey.svg)](#quick-start)

Cross-platform **Transparent LLM Observability** & **Privacy-First Personal Assistant** daemon with an always-on-top **Floating Desktop Pet** and an independent **3-Tab Dashboard** (also served as an embedded WebUI at `http://127.0.0.1:7878`).

---

## Key Features

### 1. Floating Desktop Pet & Token-Based Leveling (Lv.1–Lv.10)
Your Pet lives on your desktop at 60fps, reacts live to AI traffic and personal reminders, and evolves across 10 levels as you work. Built with Tauri v2 + HTML5 Canvas, the transparent always-on-top window supports click-through on empty areas, position persistence, a hover-only HUD (`level`, `XP bar`, live tokens/cost), and real-time states (`IDLE`, `CATCHING`, `EATING_TOKENS`, `CELEBRATE`, `PANIC`).

Every tracked LLM token grants XP (`1 token = 1 XP`, up to 25B tokens at Lv.10), unlocking visual evolutions such as a forehead gem, floating halo, orbiting wisps, and celestial crown. You can switch Pet Skins anytime in the **Cài đặt Pet** tab. For example, when Cursor or `agy` streams a response at 45 tok/s, the Pet enters `EATING_TOKENS` with orbs synced to the stream speed, pops a `+1,240 tok | $0.0021` bubble on completion, and bursts particles when leveling up.

### 2. Personal Assistant with `No-AI` vs. `Use-AI` Strategy
You choose—per chat scope—whether AetherPet handles reminders strictly with local rules (`No-AI`) or summarizes noisy threads with AI (`Use-AI`). `AssistantEngine` (`monitor-core/src/assistant.rs`) is configurable directly from the Dashboard:

- **`No-AI` (Rule-Based, default for Private 1-on-1 messages):** Zero external API calls. Uses your custom reminder template (`{sender}`, `{app}`, `{minutes}`, `{preview}`, `{group}`), delay thresholds, repeat intervals, keyword filters, ignored senders, and Quiet Hours. For instance, an unanswered private Zalo message waits past your configured delay and pops: *"Tin nhắn riêng từ Anh Minh (Zalo) đã 15 phút chưa trả lời!"*.
- **`Use-AI` (default for Group chats):** Summarizes long or busy group threads into a concise 1-sentence reminder using a local-first Ollama (`http://127.0.0.1:11434/v1/chat/completions`) or OpenAI-compatible endpoint, with automatic fallback to your custom template if offline.
- **Interactive Pet Bubble:** Due reminders float above the Pet with one-click **Đã rep** (Mark Replied), **15p nữa** (Snooze), and **Dismiss** actions.

### 3. OS Notification & Browser/Outlook Watchers (Native Rust)
AetherPet monitors Zalo, Telegram, WhatsApp, Outlook, and browser tabs using native OS interfaces—without browser extensions, private APIs, or RAM tampering:

- **macOS Notification Watcher (`notification_watcher.rs`):** Polls macOS Notification Center (`db2/db`) in **read-only** mode (`sqlite3 -readonly` + `plutil`), normalizing apps and classifying `Private` vs. `Group` notifications (plus a universal `POST /api/assistant/ingest` endpoint for Shortcuts/bridges).
- **Native Rust `AXUIElement` Browser & Outlook Watcher (`browser_ax_watcher.rs`):** Uses Apple's `ApplicationServices` Accessibility FFI to inspect window and tab titles of `Google Chrome`, `Microsoft Edge`, `Safari`, `Arc`, and `Microsoft Outlook`—catching unattended tabs like `"Inbox (3) - Outlook"` or keyword-matched pages past your configured delay.

### 4. Independent 3-Tab Dashboard & Embedded WebUI
Manage observability, assistant rules, and Pet appearance from a 3-tab interface—either in the native Tauri window (double-click the Pet or click **Open Dashboard** in the Menu Bar tray) or in any browser at `http://127.0.0.1:7878/?view=dashboard`. A pinned **Pet Level & XP Banner** stays visible above three dedicated tabs:

- **LLM Observability:** Today/Week/Month KPIs, Agent/Provider/Period charts, and filterable call history.
- **Trợ lý & Nhắc nhở:** `No-AI`/`AI` rules, Quiet Hours, tracked messages, and a **Gửi test lên Pet** simulator to preview bubbles immediately.
- **Cài đặt Pet:** Real-time Skin Picker and animation preview.

### 5. Multi-Source LLM Observability Collectors
Capture token usage, TTFT, latency, and USD cost across local AI agents automatically without changing your agent code:

- **macOS & Windows (`collector-mitm`):** Selective HTTPS MITM proxy (`hudsucker` + `rcgen`) generating a unique per-machine Local Root CA, intercepting only `TARGET_LLM_DOMAINS` (`api.openai.com`, `api.anthropic.com`, `generativelanguage.googleapis.com`, `api.x.ai`, `api.groq.com`, `openrouter.ai`, `api.deepseek.com`, `api.together.xyz`, `api.mistral.ai`, `api.fireworks.ai`, `api.perplexity.ai`, and `localhost`/`127.0.0.1` for Ollama).
- **Linux (`collector-linux-ebpf`):** eBPF `SSL_write` / `SSL_read` uprobe/uretprobe collector (`aya` + `aya-ebpf`) with `RingBuf` and `/proc/<pid>/maps` + cgroup container resolution.
- **IDE & CLI Watchers:** `antigravity_watcher` (`transcript.jsonl`), `cursor_hook` (`~/.cursor/hooks.json` → `/api/ingest`), and `grok_bot_watcher` (Base32 `.blob` transcripts with `tiktoken-rs`), recording exact `input_tokens`, `cache_read_tokens`, and `output_tokens` into `~/.aetherpet/aetherpet.db`.

---

## Tested Agents

| Agent | Integration Method | Status | Notes |
| --- | --- | --- | --- |
| **Antigravity CLI (`agy`)** | `antigravity_watcher` (`transcript.jsonl`) | Tested | Exact `input_tokens`, `cache_read_tokens`, `output_tokens` |
| **Cursor IDE** | `cursor_hook` (`afterAgentResponse`) | Tested | Auto-installed `~/.cursor/hooks.json` → `/api/ingest` |
| **Grok Bot (`com.anysphere.sand`)** | `grok_bot_watcher` (`sand-client-persistence/*.blob`) | Tested | Decodes Base32 transcript replicas; estimates tokens with `tiktoken-rs` |

---

## Workspace Architecture

```text
AetherPet/
├── Cargo.toml                     # Cargo workspace definition
├── LICENSE                        # MIT License
├── README.md                      # Project documentation
├── AetherPet.command              # One-click macOS launcher
├── crates/
│   ├── monitor-common/            # Shared models (RawTlsChunk, PetEvent, AssistantConfig, ABI structs)
│   ├── monitor-core/              # HTTP/SSE parser, assistant No-AI/AI engine, tiktoken-rs, SQLite WAL
│   ├── collector-mitm/            # Selective MITM proxy (hudsucker + rcgen) & OS trust/proxy/PID helpers
│   ├── collector-linux-ebpf/      # Linux eBPF uprobe collector (aya) + kernel program in ebpf-prog/
│   ├── monitor-daemon/            # Axum WS/REST, Antigravity/Grok/Notification/Browser AX watchers, embedded UI
│   └── pet-ui/                    # Tauri v2 + React + TypeScript Floating Pet, Skins & 3-Tab Dashboard
```

---

## Quick Start

### Prerequisites
- **Rust** toolchain (`rustc`, `cargo`)
- **Node.js** (v18+) & `npm`
- **Platform Tauri dependencies:**
  - macOS: Xcode Command Line Tools (`xcode-select --install`)
  - Linux: `libwebkit2gtk-4.1-dev`, `libssl-dev`, `pkg-config`
  - Windows: Microsoft C++ Build Tools & WebView2

### Build & Run Tests
```bash
cargo test --workspace
```

### Build & Launch Desktop App (macOS)
```bash
# 1. Build daemon
cargo build --release --bin monitor-daemon

# 2. Build frontend & bundle Tauri .app
cd crates/pet-ui
npm install
npx tauri build --bundles app

# 3. Bundle daemon inside AetherPet.app and launch
cp ../../target/release/monitor-daemon src-tauri/target/release/bundle/macos/AetherPet.app/Contents/MacOS/monitor-daemon
open src-tauri/target/release/bundle/macos/AetherPet.app
```

Or double-click `AetherPet.command` after building.

### CLI Daemon Usage
```bash
# Run in simulated mode (for UI demos)
cargo run --bin monitor-daemon -- simulate

# Install/uninstall per-machine Local Root CA
cargo run --bin monitor-daemon -- install-ca
cargo run --bin monitor-daemon -- uninstall-ca

# Toggle macOS System HTTPS Proxy (127.0.0.1:8443)
cargo run --bin monitor-daemon -- enable-system-proxy
cargo run --bin monitor-daemon -- disable-system-proxy
```

---

## Security & Privacy

- **Unique Per-Machine Root CA:** Root CA keys are generated locally at `~/.aetherpet/ca/` (`0600` permissions on private key) and are never committed or hardcoded.
- **Selective Interception:** Only domains listed in `TARGET_LLM_DOMAINS` are intercepted; banking, browser, and general web traffic bypasses the proxy untouched.
- **Local-Only Storage:** All captured metadata and SQLite WAL records (`~/.aetherpet/aetherpet.db`) remain strictly local on your machine (`127.0.0.1:7878`).
- **Clean Exit:** Exiting `AetherPet.app` automatically disables the macOS System HTTPS Proxy so normal network traffic is unaffected.

---

## Contributing

Contributions are welcome! Please run `cargo test --workspace` and `cd crates/pet-ui && npm run build` before opening a pull request.

---

## License

This project is licensed under the [MIT License](LICENSE).
