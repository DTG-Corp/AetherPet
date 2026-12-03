# AGENTS.md — AetherPet Development Guide

This file provides context and conventions for AI coding agents working in the **AetherPet** repository.

## Project Overview

AetherPet is a cross-platform LLM observability suite written in Rust (backend/collectors/daemon) and TypeScript/React + Tauri v2 (desktop UI).

### Crates & Responsibilities
- `crates/monitor-common`: Shared types (`RawTlsChunk`, `PetEvent`, `DaemonCommand`, `LlmProvider`, `LlmCallRecord`, `ProcessCostSummary`, `ProviderCostSummary`, `PeriodCostSummary`, `EbpfTlsEventHeader`). Keep this crate dependency-light and `#[repr(C)]` ABI-safe where noted.
- `crates/monitor-core`: HTTP/1.1 & HTTP/2 frame parsing, `Transfer-Encoding: chunked` decoding, `gzip`/`brotli` decompression, real-time SSE parsing, `tiktoken-rs` fallback token counting, pricing table, loop/cost/429 alerting, and `sqlx` SQLite WAL storage.
- `crates/collector-mitm`: Selective HTTPS MITM proxy (`hudsucker` + `rcgen`) for macOS and Windows, OS trust-store helpers, macOS `networksetup` proxy helpers, and port-to-PID resolution (`libproc` on macOS, `GetExtendedTcpTable` on Windows).
- `crates/collector-linux-ebpf`: Linux `aya` uprobe/uretprobe loader and `/proc/<pid>/maps` + cgroup container mapper. Kernel eBPF program lives in `crates/collector-linux-ebpf/ebpf-prog/` (kept outside root workspace `members` so non-Linux hosts build cleanly).
- `crates/monitor-daemon`: Axum WebSocket (`/ws`) + REST (`/api/status`, `/api/calls`, `/api/stats/*`, `/api/command`, `/api/ingest`) server, Antigravity CLI `transcript.jsonl` watcher, and Cursor IDE hook installer.
- `crates/pet-ui`: Tauri v2 + React + Vite app with two windows: `pet` (transparent always-on-top canvas) and `dashboard` (`index.html?view=dashboard`). Note `crates/pet-ui/src-tauri/Cargo.toml` defines its own `[workspace]` table so it remains independent from the root Cargo workspace.

## Build & Verification Commands

- **Run all Rust unit tests:**
  ```bash
  cargo test --workspace
  ```
- **Typecheck & build frontend:**
  ```bash
  cd crates/pet-ui && npm run build
  ```
- **Build daemon binary:**
  ```bash
  cargo build --release --bin monitor-daemon
  ```

## Security & Hygiene Rules

1. **Never commit secrets or generated artifacts:** No `.pem`, `.key`, `.crt`, `.db`, `.sqlite`, `.env`, `target/`, or `node_modules/`.
2. **Never hardcode Root CA material:** Always generate per-machine CA certificates at runtime via `rcgen` (`collector-mitm/src/ca.rs`).
3. **Preserve selective interception:** Only intercept domains in `TARGET_LLM_DOMAINS`; never intercept general web/banking traffic.
4. **Cross-platform builds:** Keep Linux-only (`aya`, `notify`) and Windows/macOS-only (`windows`, `libproc`) dependencies gated behind `[target.'cfg(target_os = "...")'.dependencies]`.
