# Noda — Local-First Windows AI Desktop Agent

**Powered by [OpenClaw](https://github.com/openclaw/openclaw) & [Ollama](https://github.com/ollama/ollama)** · **100% Permissive Open Source (MIT License)**

Noda wraps OpenClaw's multi-agent runtime and Ollama's local LLM inference inside a lightweight **Tauri v2 (Rust + WebView2) + React 19** Windows desktop app with a **1-click all-in-one installer (`Noda-Setup.exe`)**—designed to run smoothly alongside heavy creative & engineering apps like **Blender, Roblox Studio, Chrome, and IDEs**.

---

## Key Capabilities

- **1-Click All-in-One Windows Installer (`Noda-Setup.exe`)**: Silently configures Ollama, a private portable Node.js 24 LTS runtime, the pinned OpenClaw Gateway engine, the elevated `NodaElevatedWorker` Scheduled Task (Highest Privileges), and launches an automatic **Hardware Benchmark** recommending the optimal local model (e.g., `qwen3.5:9b` Q4_K_M on an 8 GB VRAM / 16 GB RAM PC) while explicitly preserving GPU VRAM & RAM headroom.
- **ChatGPT-Style Desktop UI & Full OpenClaw Parity**: Clean dark/light ChatGPT-inspired interface with collapsible sidebar, searchable chat history, **Dots** (`SOUL.md` / `AGENTS.md`), parallel sub-agents, **Empty Skill Base** (zero pre-installed bloat) + Skill Builder + **Dry-Run / Preview Mode**, expandable plain-text **Live-Trace ("Why did it do that?")**, and **1-Click File Rollback** with unified diffs.
- **Prompt Efficiency Pipeline & Compressed Local Memory**: Strips conversational filler, decomposes complex tasks into atomic JSON steps, shows a **Cost/Speed Preview**, and compacts *"remember this"* local memory (`MEMORY.md`) within tight token budgets.
- **Smart Hardware & Multi-Agent Slot Guard**: Direct Windows DXGI VRAM & RAM watcher, **3 switchable Resource Profiles** (*Heavy Apps / 3D*, *Balanced*, *Agent-Max / AFK*), Ollama single-weight sharing (`OLLAMA_MAX_LOADED_MODELS=1`, `OLLAMA_FLASH_ATTENTION=1`, `OLLAMA_KV_CACHE_TYPE=q8_0`), clean slot-limit blocking (Queue / Fallback Model / Run When AFK), and fast idle VRAM unload.
- **Unbypassable Hard Security Guard**: Enforced outside the LLM across 3 independent layers (compiled Rust Host Core, OpenClaw `before_tool_call` plugin hook, and Elevated Worker): permanently blocks app uninstalls (`msiexec /x`, `winget uninstall`, `Program Files` wipes), browser password stores & OS credential vaults (Chrome `Login Data`, Windows Credential Manager), and destructive OS/registry wipes (`C:\Windows`, `System32`, `HKLM\SYSTEM`)—including decoded Base64 PowerShell payloads.
- **Ephemeral Login & 2FA Vault**: Passwords and 2FA codes live solely in RAM inside Rust `zeroize`, strictly bound to the exact HTTPS domain (e.g., `github.com`) or target desktop window, exposed only as opaque handles (`noda_sec_...`), wiped immediately after use, and instantly deleted from Telegram via `deleteMessage`.
- **Telegram Connector & Anti-Spam Live-View**: Supports both **Manual Mode** and automated **"Do It For Me" `@BotFather` Mode**, strict Owner User ID allowlist, single-message `editMessageMedia` Live-View with Rust pixel-diff throttling, and 50 MB Bot API file transfers.
- **Floating Bottom-Right Mini-HUD & Pause/Abort Controls**: Red **Kill-Switch Abort**, configurable **`Escape` Pause Hotkey** (auto-suppressible in 3D apps/games), **1-click Live Mini-Chat Drawer**, and a transparent click-through **Virtual Agent Cursor** overlay.
- **Resilience, Web Security & Dual Auto-Updater**: 3–5x adaptive recovery loop with Tool-Loop Detection, session-scoped On-Demand Manual Learning, Indirect Prompt Injection Data Isolation, Safe Browsing HTTPS/blocklist/download filter, Watchdog + Safe Mode (**Restore Last Known-Good Config**), GitHub Releases App Auto-Updater (preserving `%APPDATA%\Noda`), and `compat.json`-gated OpenClaw Engine Updater.

---

## Architecture Overview

| Directory | Purpose |
| :--- | :--- |
| `apps/desktop` | Tauri v2 Windows shell + React 19 / Tailwind v4 ChatGPT-style UI, Floating Mini-HUD, and Virtual Cursor overlay |
| `crates/noda-core` | Platform-independent Rust host core: Guard, Ephemeral Vault (`zeroize`), Smart Slot Guard, Benchmark, Prompt Pipeline, Compressed Memory, SQLite Action Replay/Rollback, Recovery, Web Security, Watchdog, and `compat.json` Updater |
| `crates/noda-win32` | Windows DXGI VRAM telemetry, heavy-app & AFK idle detection, pure-Rust pixel-diff engine (`image`), and Elevated Worker IPC contract |
| `crates/noda-elevated` | Minimal elevated Windows Scheduled Task worker independently re-enforcing `noda-core::guard` |
| `packages/openclaw-adapter` | Typed OpenClaw Gateway WS RPC client, `@noda/openclaw-plugin` (`before_tool_call` Guard/Dry-Run/Vault hook), native Ollama bridge (no `/v1`), Telegram Owner Lock / Live-View bridge, and BotFather setup automator |
| `packages/shared-types` | Shared TypeScript interfaces mirroring Rust IPC payloads |
| `installer/nsis` | 1-click `Noda-Setup.exe` NSIS hooks, safety disclaimer, and `NodaElevatedWorker` PowerShell registration script |
| `scripts/` | Automated permissive license auditor (`audit-licenses.mjs`) and sidecar staging (`prepare-sidecar.mjs`) |

---

## Local Development & Verification

```bash
# Install TypeScript workspace dependencies
pnpm install

# Run all Rust unit tests (29 tests across noda-core, noda-win32, noda-elevated)
cargo test --workspace

# Run TypeScript typechecks, Vitest suites, and multi-window desktop build
pnpm -r typecheck
pnpm -r test
pnpm --filter @noda/desktop build

# Run strict permissive license audit & regenerate THIRD_PARTY_LICENSES.md + licenses.json
node scripts/audit-licenses.mjs
```

---

## Licensing & Attribution

Noda is released under the [MIT License](./LICENSE). Every Rust crate and npm dependency is continuously audited via `scripts/audit-licenses.mjs` and `deny.toml` to guarantee 100% permissive licensing (zero GPL, AGPL, LGPL, or restrictive custom licenses). See [NOTICE](./NOTICE) and [THIRD_PARTY_LICENSES.md](./THIRD_PARTY_LICENSES.md) for full upstream credits.
