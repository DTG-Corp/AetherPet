# AetherPet

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2021-orange.svg)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8D8.svg)](https://v2.tauri.app/)
[![Platform](https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey.svg)](#quick-start)

Cross-platform **Transparent LLM Observability** daemon with an always-on-top **Floating Desktop Pet** and an independent **Analytics Dashboard**.

AetherPet monitors token usage, streaming speed (TPS), TTFT, latency, and estimated USD cost across local AI agents and LLM providers without requiring you to modify agent code.

---

## Key Features

- **Floating Desktop Pet (Tauri v2 + 60fps HTML5 Canvas):**
  - Transparent, always-on-top, draggable window with position persistence, click-through on empty regions, and a clean hover-only HUD (level, XP bar, live tokens & cost appear on hover; double-click opens the Dashboard).
  - Real-time animation states: `IDLE` (sleeps after 30s), `CATCHING` (shows provider & process), `EATING_TOKENS` (orbs synced to live TPS), `CELEBRATE` (token & cost bubble), and `PANIC` (loop detection >10 calls/min, budget threshold, HTTP 429).
  - **Token-Based Leveling & Evolution (Lv.1–Lv.10):** Every token acts as XP (`1 token = 1 XP`, calibrated up to 25B tokens at Lv.10). As your Pet levels up, it unlocks visual evolutions (forehead gem, floating halo, orbiting wisps, celestial crown) and celebrates level-ups with particle bursts.
  - macOS Menu Bar tray icon with **Open Dashboard**, **Center Pet**, and **Exit AetherPet**.
- **Independent Analytics Dashboard:**
  - Separate window (`900x640`) so the Pet remains visible on your desktop.
  - **Pet Level & XP Banner** showing current rank, total XP, and progress to the next evolution.
  - KPI summaries for **Today / This Week / This Month**.
  - Breakdown charts by **Agent (Process)**, **Provider**, and **Time Period (Day / Week / Month)**.
  - Filterable call history with Prompt/Response previews, token counts, TTFT, latency, and USD cost.
- **Multi-Source Collectors:**
  - **macOS & Windows (`collector-mitm`):** Selective HTTPS MITM proxy (`hudsucker` + `rcgen`) generating a unique per-machine Local Root CA (never hardcoded), intercepting only `TARGET_LLM_DOMAINS` (`api.openai.com`, `api.anthropic.com`, `generativelanguage.googleapis.com`, `api.x.ai`, `api.groq.com`, `openrouter.ai`, `api.deepseek.com`, `api.together.xyz`, `api.mistral.ai`, `api.fireworks.ai`, `api.perplexity.ai`, and local `localhost`/`127.0.0.1` for Ollama).
  - **Linux (`collector-linux-ebpf`):** eBPF `SSL_write` / `SSL_read` uprobe/uretprobe collector (`aya` + `aya-ebpf`) with `RingBuf` and `/proc/<pid>/maps` + cgroup container resolution.
  - **Antigravity CLI Watcher:** Tails `~/.gemini/antigravity-cli/brain/*/.system_generated/logs/transcript.jsonl` for exact `input_tokens`, `cache_read_tokens`, and `output_tokens`.
  - **Cursor IDE Hook:** Auto-installs `~/.cursor/hooks.json` (`afterAgentResponse`) forwarding telemetry to `POST /api/ingest`.
  - **Grok Bot Watcher:** Watches `~/Library/Application Support/Grok Bot/sand-client-persistence/*.blob` (Base32-encoded `.transcript.replicas.<uuid>.blob` files) and counts tokens via `tiktoken-rs`.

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
│   ├── monitor-common/            # Shared models (RawTlsChunk, PetEvent, LlmProvider, ABI structs)
│   ├── monitor-core/              # HTTP/1.1 & HTTP/2 parser, gzip/brotli, SSE parser, tiktoken-rs, SQLite WAL
│   ├── collector-mitm/            # Selective MITM proxy (hudsucker + rcgen) & OS trust/proxy/PID helpers
│   ├── collector-linux-ebpf/      # Linux eBPF uprobe collector (aya) + kernel program in ebpf-prog/
│   ├── monitor-daemon/            # Background daemon (Axum WS/REST, Antigravity/Grok Bot watchers, Cursor hook)
│   └── pet-ui/                    # Tauri v2 + React + TypeScript Floating Pet & Dashboard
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
