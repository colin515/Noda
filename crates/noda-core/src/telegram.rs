//! Real Telegram Bot API Client, Full Command Router, Fuzzy "Did You Mean?",
//! Anti-Spam Live-View Frame Diff, 50 MB File Transfer, Secret-Safe Persistence,
//! and Automated `@BotFather` Flow (CDP + Real Private Chrome UIA fallback).
//!
//! - Stores bot credentials strictly in `%APPDATA%\Noda\telegram.secret.json` (never wiped by
//!   updates and automatically excluded from 1-click backups by `storage.rs`).
//! - NEVER exposes raw `bot_token` inside `TelegramPublicStatus`.
//! - Enforces the unbypassable Owner User ID allowlist before handling any incoming update.

use crate::browser::CdpBrowser;
use crate::desktop;
use anyhow::Context;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::time::sleep;

pub const DEFAULT_TELEGRAM_API_URL: &str = "https://api.telegram.org";
pub const TELEGRAM_SECRET_FILENAME: &str = "telegram.secret.json";
pub const TELEGRAM_MAX_FILE_BYTES: usize = 50 * 1024 * 1024; // 50 MB Bot API limit

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramSavedConfig {
    pub bot_token: String,
    pub bot_username: String,
    pub owner_user_id: String,
    pub setup_mode: String,
    #[serde(default = "default_true")]
    pub live_view_enabled: bool,
    #[serde(default = "default_diff_threshold")]
    pub live_view_diff_threshold: f32,
}

fn default_true() -> bool {
    true
}

fn default_diff_threshold() -> f32 {
    0.015
}

impl TelegramSavedConfig {
    pub fn to_public_status(
        &self,
        poller_running: bool,
        last_error: Option<String>,
    ) -> TelegramPublicStatus {
        TelegramPublicStatus {
            connected: !self.bot_token.is_empty(),
            bot_username: self.bot_username.clone(),
            owner_user_id: self.owner_user_id.clone(),
            setup_mode: self.setup_mode.clone(),
            poller_running,
            last_error,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TelegramPublicStatus {
    pub connected: bool,
    pub bot_username: String,
    pub owner_user_id: String,
    pub setup_mode: String,
    pub poller_running: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramBotMe {
    pub id: i64,
    pub username: String,
    pub first_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramUpdate {
    pub update_id: i64,
    pub chat_id: i64,
    pub from_user_id: String,
    pub message_id: i64,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramAutoStartResult {
    pub opened: bool,
    pub already_logged_in: bool,
    pub detected_owner_user_id: Option<String>,
    pub suggested_bot_username: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramAutoCompleteResult {
    pub ok: bool,
    pub needs_login: bool,
    pub needs_owner_start: bool,
    pub bot_username: Option<String>,
    pub bot_link: Option<String>,
    pub owner_user_id: Option<String>,
    pub message: String,
    #[serde(skip_serializing)]
    pub saved_config: Option<TelegramSavedConfig>,
}

/// Canonical Telegram bot command catalogue (used for `/help`, `setMyCommands`, and fuzzy matching).
pub const BOT_COMMANDS: &[(&str, &str)] = &[
    ("help", "Show all Noda Telegram commands and examples"),
    ("stop", "Immediately abort everything running on the PC (Kill-Switch)"),
    ("pause", "Pause the active task without aborting it"),
    ("resume", "Resume a paused task"),
    ("info", "List all executed actions from the current or last task"),
    ("status", "Show live PC/agent status, model, profile, Chrome mode & WLAN host"),
    ("screenshot", "Send a fresh live screenshot of your PC right now"),
    ("liveview", "Toggle live anti-spam screen updates (/liveview on|off)"),
    ("host", "Start zero-password WLAN live-view & remote control (/host stop to close)"),
    ("steer", "Redirect or change a running task (/steer <instruction>)"),
    ("model", "View or switch the active Ollama model (/model <name>)"),
    ("profile", "Switch resource profile (/profile heavy|balanced|max)"),
    ("memory", "Manage local memory (/memory list|add <fact>|clear)"),
    ("chrome", "Switch Chrome mode (/chrome private|isolated)"),
    ("hud", "Show or hide the bottom-right Mini-HUD (/hud show|hide)"),
    ("sendfile", "Send a file from your PC to Telegram (/sendfile <path>)"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelegramCommand {
    Help,
    Stop,
    Pause,
    Resume,
    Info,
    Status,
    Screenshot,
    LiveView(Option<bool>),
    Host { stop: bool },
    Steer(String),
    Model(Option<String>),
    Profile(Option<String>),
    Memory(String),
    Chrome(Option<String>),
    Hud(Option<bool>),
    SendFile(String),
    DidYouMean {
        typed: String,
        suggestion: String,
        description: String,
        original_args: String,
    },
    UnknownCommand {
        typed: String,
    },
    Prompt(String),
}

/// Standard Levenshtein edit distance for fuzzy `"Did you mean /...?"` command suggestions.
pub fn levenshtein(a: &str, b: &str) -> usize {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    if ac.is_empty() {
        return bc.len();
    }
    if bc.is_empty() {
        return ac.len();
    }
    let mut prev: Vec<usize> = (0..=bc.len()).collect();
    let mut curr = vec![0usize; bc.len() + 1];
    for (i, ca) in ac.iter().enumerate() {
        curr[0] = i + 1;
        for (j, cb) in bc.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
        }
        prev.copy_from_slice(&curr);
    }
    prev[bc.len()]
}

/// Parse an incoming owner Telegram message into a canonical command, fuzzy suggestion, or freeform prompt.
pub fn parse_telegram_command(raw: &str) -> TelegramCommand {
    let trimmed = raw.trim();
    if !trimmed.starts_with('/') {
        return TelegramCommand::Prompt(trimmed.to_string());
    }

    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let head = parts.next().unwrap_or("");
    let args = parts.next().unwrap_or("").trim();
    // Strip leading '/' and optional '@bot_username' suffix
    let cmd_clean = head
        .trim_start_matches('/')
        .split('@')
        .next()
        .unwrap_or("")
        .to_lowercase();

    if cmd_clean.is_empty() {
        return TelegramCommand::Help;
    }

    match cmd_clean.as_str() {
        "help" | "start" | "commands" => TelegramCommand::Help,
        "stop" | "abort" | "kill" | "cancel" => TelegramCommand::Stop,
        "pause" | "hold" => TelegramCommand::Pause,
        "resume" | "continue" => TelegramCommand::Resume,
        "info" | "actions" | "trace" | "log" | "logs" => TelegramCommand::Info,
        "status" | "ping" => TelegramCommand::Status,
        "screenshot" | "screen" | "snap" => TelegramCommand::Screenshot,
        "liveview" | "live" => match args.to_lowercase().as_str() {
            "on" | "true" | "enable" | "start" => TelegramCommand::LiveView(Some(true)),
            "off" | "false" | "disable" | "stop" => TelegramCommand::LiveView(Some(false)),
            _ => TelegramCommand::LiveView(None),
        },
        "host" | "wlan" | "lan" => {
            let stop = matches!(args.to_lowercase().as_str(), "stop" | "off" | "close" | "end");
            TelegramCommand::Host { stop }
        }
        "steer" | "redirect" | "change" => TelegramCommand::Steer(args.to_string()),
        "model" | "models" => {
            if args.is_empty() {
                TelegramCommand::Model(None)
            } else {
                TelegramCommand::Model(Some(args.to_string()))
            }
        }
        "profile" | "mode" => {
            if args.is_empty() {
                TelegramCommand::Profile(None)
            } else {
                TelegramCommand::Profile(Some(args.to_lowercase()))
            }
        }
        "memory" | "mem" => TelegramCommand::Memory(args.to_string()),
        "chrome" | "browser" => {
            if args.is_empty() {
                TelegramCommand::Chrome(None)
            } else {
                TelegramCommand::Chrome(Some(args.to_lowercase()))
            }
        }
        "hud" | "overlay" => match args.to_lowercase().as_str() {
            "show" | "on" | "open" => TelegramCommand::Hud(Some(true)),
            "hide" | "off" | "close" => TelegramCommand::Hud(Some(false)),
            _ => TelegramCommand::Hud(None),
        },
        "sendfile" | "file" | "download" => TelegramCommand::SendFile(args.to_string()),
        unknown => {
            // Find closest canonical command via Levenshtein distance <= 2 or prefix >= 2 chars
            let mut best: Option<(&str, &str, usize)> = None;
            for &(cand, desc) in BOT_COMMANDS {
                let d = levenshtein(unknown, cand);
                let is_prefix = unknown.len() >= 2 && cand.starts_with(unknown);
                if d <= 2 || is_prefix {
                    let score = if is_prefix { d.min(1) } else { d };
                    if best.map(|b| score < b.2).unwrap_or(true) {
                        best = Some((cand, desc, score));
                    }
                }
            }
            if let Some((suggestion, description, _)) = best {
                TelegramCommand::DidYouMean {
                    typed: format!("/{unknown}"),
                    suggestion: format!("/{suggestion}"),
                    description: description.to_string(),
                    original_args: args.to_string(),
                }
            } else {
                TelegramCommand::UnknownCommand {
                    typed: format!("/{unknown}"),
                }
            }
        }
    }
}

/// Formatted overview returned by `/help`.
pub fn format_help_message() -> String {
    let mut lines = vec![
        format!("Noda v{} — Telegram Commands", env!("CARGO_PKG_VERSION")),
        String::new(),
        "Control & Safety:".to_string(),
        "  /stop — Immediately abort everything on the PC (Kill-Switch)".to_string(),
        "  /pause — Pause active task (without aborting)".to_string(),
        "  /resume — Resume paused task".to_string(),
        "  /steer <text> — Redirect or adjust the running task live".to_string(),
        "  /info — List all actions executed in the current/last task".to_string(),
        "  /status — Show live PC status, model, profile & WLAN host".to_string(),
        String::new(),
        "Live-View & WLAN Remote Control:".to_string(),
        "  /screenshot — Grab a fresh PC screenshot right now".to_string(),
        "  /liveview on|off — Toggle anti-spam in-place Live-View updates".to_string(),
        "  /host — Start zero-password WLAN live-view + mouse/keyboard (phone & MacBook)".to_string(),
        "  /host stop — Stop the WLAN live-view server".to_string(),
        String::new(),
        "Settings & Files (Full App Parity):".to_string(),
        "  /model [name] — View or switch active Ollama model".to_string(),
        "  /profile [heavy|balanced|max] — Switch VRAM/RAM resource profile".to_string(),
        "  /memory list|add <fact>|clear — View or edit compressed memory".to_string(),
        "  /chrome [private|isolated] — Use your real Chrome profile or isolated debug".to_string(),
        "  /hud [show|hide] — Show or hide the bottom-right Mini-HUD".to_string(),
        "  /sendfile <path> — Send a file from your PC (up to 50 MB)".to_string(),
        "  /help — Show this command overview".to_string(),
        String::new(),
        "Tip: Send any normal text (without '/') to run a task on your PC. Pressing Escape on the PC aborts Telegram runs immediately and shows the green control border.".to_string(),
    ];
    lines.push(String::new());
    lines.join("\n")
}

/// Fast strided byte-change ratio (`0.0..=1.0`) for Anti-Spam Live-View JPEG frame comparison.
pub fn compute_frame_change_ratio(prev: &[u8], curr: &[u8]) -> f32 {
    if prev == curr {
        return 0.0;
    }
    if prev.is_empty() || curr.is_empty() {
        return 1.0;
    }
    let min_len = prev.len().min(curr.len());
    let max_len = prev.len().max(curr.len());
    let len_diff_ratio = (max_len - min_len) as f32 / (max_len as f32);
    if len_diff_ratio >= 0.15 {
        return 1.0;
    }
    let step = (min_len / 2048).max(1);
    let mut sampled = 0u64;
    let mut changed = 0u64;
    let mut i = 0usize;
    while i < min_len {
        sampled += 1;
        if (prev[i] as i16 - curr[i] as i16).abs() > 10 {
            changed += 1;
        }
        i += step;
    }
    if sampled == 0 {
        0.0
    } else {
        (changed as f32 / sampled as f32).max(len_diff_ratio)
    }
}

pub fn config_path(user_data_dir: &Path) -> PathBuf {
    user_data_dir.join(TELEGRAM_SECRET_FILENAME)
}

pub fn load_saved_config(user_data_dir: &Path) -> Option<TelegramSavedConfig> {
    let path = config_path(user_data_dir);
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_config(user_data_dir: &Path, cfg: &TelegramSavedConfig) -> anyhow::Result<()> {
    std::fs::create_dir_all(user_data_dir)?;
    let path = config_path(user_data_dir);
    let raw = serde_json::to_string_pretty(cfg)?;
    std::fs::write(path, raw)?;
    Ok(())
}

pub fn delete_config(user_data_dir: &Path) -> anyhow::Result<()> {
    let path = config_path(user_data_dir);
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn bot_token_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{6,14}:[A-Za-z0-9_-]{25,60})\b").unwrap())
}

/// Extract a BotFather HTTP API token safely from a reply string.
pub fn extract_bot_token(text: &str) -> Option<String> {
    bot_token_regex()
        .captures(text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

/// Validate and normalize a numeric Telegram User ID.
pub fn is_valid_user_id(id: &str) -> bool {
    let trimmed = id.trim();
    trimmed.len() >= 4 && trimmed.len() <= 20 && trimmed.chars().all(|c| c.is_ascii_digit())
}

/// Strict unbypassable Owner User ID allowlist check.
pub fn is_owner_authorized(owner_user_id: &str, sender_user_id: &str) -> bool {
    is_valid_user_id(owner_user_id) && owner_user_id.trim() == sender_user_id.trim()
}

/// Sanitize a desired bot username so it satisfies Telegram's rules (5-32 chars, ends in `bot`).
pub fn sanitize_bot_username(raw: &str, random_suffix: Option<u32>) -> String {
    let mut base: String = raw
        .trim()
        .trim_start_matches('@')
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    while base.contains("__") {
        base = base.replace("__", "_");
    }
    base = base.trim_matches('_').to_string();
    if base.ends_with("_bot") {
        base.truncate(base.len() - 4);
    } else if base.ends_with("bot") && base.len() > 6 {
        base.truncate(base.len() - 3);
    }
    base = base.trim_matches('_').to_string();
    if base.is_empty()
        || !base
            .chars()
            .next()
            .map(|c| c.is_ascii_alphabetic())
            .unwrap_or(false)
    {
        base = format!("noda_{}", base);
    }
    let suffix = match random_suffix {
        Some(n) => format!("_{}_bot", n),
        None => "_bot".to_string(),
    };
    let max_base = 32usize.saturating_sub(suffix.len()).max(3);
    if base.len() > max_base {
        base.truncate(max_base);
        base = base.trim_end_matches('_').to_string();
    }
    format!("{}{}", base, suffix)
}

fn http_client(timeout_secs: u64) -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .context("Failed to build Telegram HTTP client")
}

fn api_endpoint(base_api_url: &str, token: &str, method: &str) -> String {
    format!(
        "{}/bot{}/{}",
        base_api_url.trim_end_matches('/'),
        token.trim(),
        method
    )
}

/// Register all canonical Noda slash commands with Telegram's native `/` autocomplete menu.
pub async fn register_bot_commands(base_api_url: &str, token: &str) -> anyhow::Result<()> {
    let url = api_endpoint(base_api_url, token, "setMyCommands");
    let cmds: Vec<Value> = BOT_COMMANDS
        .iter()
        .map(|(cmd, desc)| json!({ "command": cmd, "description": desc }))
        .collect();
    let _ = http_client(12)?
        .post(url)
        .json(&json!({ "commands": cmds }))
        .send()
        .await?;
    Ok(())
}

/// Call Telegram `getMe` to verify a Bot API token is live and retrieve the bot username.
pub async fn verify_bot_token(base_api_url: &str, token: &str) -> anyhow::Result<TelegramBotMe> {
    let url = api_endpoint(base_api_url, token, "getMe");
    let resp = http_client(12)?.get(url).send().await?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() || v.get("ok").and_then(|b| b.as_bool()) != Some(true) {
        let desc = v
            .get("description")
            .and_then(|s| s.as_str())
            .unwrap_or("Invalid Telegram Bot Token");
        anyhow::bail!("Telegram getMe failed ({}): {}", status, desc);
    }
    let res = &v["result"];
    Ok(TelegramBotMe {
        id: res.get("id").and_then(|n| n.as_i64()).unwrap_or(0),
        username: res
            .get("username")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string(),
        first_name: res
            .get("first_name")
            .and_then(|s| s.as_str())
            .unwrap_or("Noda")
            .to_string(),
    })
}

/// Send a text message to a Telegram chat ID.
pub async fn send_message(
    base_api_url: &str,
    token: &str,
    chat_id: &str,
    text: &str,
) -> anyhow::Result<i64> {
    let url = api_endpoint(base_api_url, token, "sendMessage");
    let payload = json!({
        "chat_id": chat_id.trim(),
        "text": text.chars().take(4000).collect::<String>()
    });
    let resp = http_client(15)?.post(url).json(&payload).send().await?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() || v.get("ok").and_then(|b| b.as_bool()) != Some(true) {
        let desc = v
            .get("description")
            .and_then(|s| s.as_str())
            .unwrap_or("sendMessage failed");
        anyhow::bail!("Telegram sendMessage failed ({}): {}", status, desc);
    }
    Ok(v.pointer("/result/message_id")
        .and_then(|n| n.as_i64())
        .unwrap_or(0))
}

fn build_multipart_file_body(
    boundary: &str,
    fields: &[(&str, String)],
    field_name: &str,
    filename: &str,
    content_type: &str,
    file_bytes: &[u8],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(file_bytes.len() + 512);
    for (k, v) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes(),
        );
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{field_name}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// Send a JPEG screenshot via Telegram `sendPhoto` (for initial Anti-Spam Live-View frame).
pub async fn send_photo_bytes(
    base_api_url: &str,
    token: &str,
    chat_id: &str,
    jpeg_bytes: &[u8],
    caption: &str,
) -> anyhow::Result<i64> {
    let boundary = format!("NodaBoundary{}", uuid::Uuid::new_v4().simple());
    let body = build_multipart_file_body(
        &boundary,
        &[
            ("chat_id", chat_id.trim().to_string()),
            ("caption", caption.chars().take(900).collect()),
        ],
        "photo",
        "live.jpg",
        "image/jpeg",
        jpeg_bytes,
    );
    let url = api_endpoint(base_api_url, token, "sendPhoto");
    let resp = http_client(25)?
        .post(url)
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await?;
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if v.get("ok").and_then(|b| b.as_bool()) != Some(true) {
        anyhow::bail!("Telegram sendPhoto failed: {}", v);
    }
    Ok(v.pointer("/result/message_id")
        .and_then(|n| n.as_i64())
        .unwrap_or(0))
}

/// Edit an existing Live-View photo message in-place via `editMessageMedia`.
pub async fn edit_message_photo(
    base_api_url: &str,
    token: &str,
    chat_id: &str,
    message_id: i64,
    jpeg_bytes: &[u8],
    caption: &str,
) -> anyhow::Result<()> {
    let boundary = format!("NodaBoundary{}", uuid::Uuid::new_v4().simple());
    let media_json = json!({
        "type": "photo",
        "media": "attach://photo",
        "caption": caption.chars().take(900).collect::<String>()
    })
    .to_string();
    let body = build_multipart_file_body(
        &boundary,
        &[
            ("chat_id", chat_id.trim().to_string()),
            ("message_id", message_id.to_string()),
            ("media", media_json),
        ],
        "photo",
        "live.jpg",
        "image/jpeg",
        jpeg_bytes,
    );

    let url = api_endpoint(base_api_url, token, "editMessageMedia");
    let resp = http_client(25)?
        .post(url)
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await?;
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if v.get("ok").and_then(|b| b.as_bool()) != Some(true) {
        anyhow::bail!("Telegram editMessageMedia failed: {}", v);
    }
    Ok(())
}

/// Send any file (up to Telegram's 50 MB Bot API limit) via `sendDocument`.
pub async fn send_document_bytes(
    base_api_url: &str,
    token: &str,
    chat_id: &str,
    filename: &str,
    file_bytes: &[u8],
    caption: &str,
) -> anyhow::Result<i64> {
    if file_bytes.len() > TELEGRAM_MAX_FILE_BYTES {
        anyhow::bail!(
            "File '{}' ({:.1} MB) exceeds Telegram's 50 MB Bot API limit.",
            filename,
            file_bytes.len() as f64 / (1024.0 * 1024.0)
        );
    }
    let boundary = format!("NodaBoundary{}", uuid::Uuid::new_v4().simple());
    let body = build_multipart_file_body(
        &boundary,
        &[
            ("chat_id", chat_id.trim().to_string()),
            ("caption", caption.chars().take(900).collect()),
        ],
        "document",
        filename,
        "application/octet-stream",
        file_bytes,
    );
    let url = api_endpoint(base_api_url, token, "sendDocument");
    let resp = http_client(45)?
        .post(url)
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await?;
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if v.get("ok").and_then(|b| b.as_bool()) != Some(true) {
        anyhow::bail!("Telegram sendDocument failed: {}", v);
    }
    Ok(v.pointer("/result/message_id")
        .and_then(|n| n.as_i64())
        .unwrap_or(0))
}

/// Immediately delete a sensitive Telegram message (used by Ephemeral Vault).
pub async fn delete_message(
    base_api_url: &str,
    token: &str,
    chat_id: &str,
    message_id: i64,
) -> anyhow::Result<()> {
    let url = api_endpoint(base_api_url, token, "deleteMessage");
    let _ = http_client(10)?
        .post(url)
        .json(&json!({ "chat_id": chat_id.trim(), "message_id": message_id }))
        .send()
        .await?;
    Ok(())
}

/// Poll Telegram Bot API `getUpdates`.
pub async fn get_updates(
    base_api_url: &str,
    token: &str,
    offset: Option<i64>,
    timeout_secs: u64,
) -> anyhow::Result<Vec<TelegramUpdate>> {
    let url = api_endpoint(base_api_url, token, "getUpdates");
    let mut payload = json!({
        "timeout": timeout_secs,
        "allowed_updates": ["message"]
    });
    if let Some(off) = offset {
        payload["offset"] = json!(off);
    }
    let resp = http_client(timeout_secs + 12)?
        .post(url)
        .json(&payload)
        .send()
        .await?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() || v.get("ok").and_then(|b| b.as_bool()) != Some(true) {
        anyhow::bail!("Telegram getUpdates failed ({}): {}", status, v);
    }
    let mut out = Vec::new();
    if let Some(arr) = v.get("result").and_then(|r| r.as_array()) {
        for item in arr {
            let update_id = item.get("update_id").and_then(|n| n.as_i64()).unwrap_or(0);
            if let Some(msg) = item.get("message") {
                let chat_id = msg.pointer("/chat/id").and_then(|n| n.as_i64()).unwrap_or(0);
                let from_id = msg
                    .pointer("/from/id")
                    .and_then(|n| n.as_i64())
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                let message_id = msg.get("message_id").and_then(|n| n.as_i64()).unwrap_or(0);
                let text = msg.get("text").and_then(|s| s.as_str()).map(String::from);
                if chat_id != 0 && !from_id.is_empty() {
                    out.push(TelegramUpdate {
                        update_id,
                        chat_id,
                        from_user_id: from_id,
                        message_id,
                        text,
                    });
                }
            }
        }
    }
    Ok(out)
}

/// Auto-discover the owner's numeric Telegram User ID from the most recent message sent to the bot.
pub async fn detect_owner_user_id_from_updates(
    base_api_url: &str,
    token: &str,
) -> anyhow::Result<Option<String>> {
    let updates = get_updates(base_api_url, token, None, 0).await?;
    Ok(updates
        .into_iter()
        .rev()
        .find(|u| is_valid_user_id(&u.from_user_id))
        .map(|u| u.from_user_id))
}

async fn inspect_telegram_web_state(browser: &CdpBrowser) -> anyhow::Result<(bool, Option<String>)> {
    let js = r#"
        const txt = (document.body?.innerText || '').toLowerCase();
        const hasAuthScreen = Boolean(
            document.querySelector('.auth-pages, .page-signQR, .page-sign, .page-authCode, canvas.qr-canvas')
        ) || txt.includes('log in by phone number') || txt.includes('scan the qr code') || txt.includes('mit telefonnummer anmelden') || txt.includes('qr-code scannen');
        const hasInput = Boolean(
            document.querySelector('.input-message-input, [contenteditable="true"].input-message-input, .chat-input [contenteditable="true"], #editable-message-text')
        );
        let ownerId = null;
        try {
            const raw = localStorage.getItem('user_auth');
            if (raw) {
                const parsed = JSON.parse(raw);
                if (parsed && parsed.id) ownerId = String(parsed.id);
            }
        } catch (_) {}
        if (!ownerId) {
            try {
                const raw2 = localStorage.getItem('tt-global-state');
                if (raw2) {
                    const m = raw2.match(/"currentUserId"\s*:\s*"?(\d{4,20})"?/);
                    if (m) ownerId = m[1];
                }
            } catch (_) {}
        }
        return {
            loggedIn: hasInput && !hasAuthScreen,
            ownerId
        };
    "#;
    let res = browser.eval_js(js).await?;
    let logged_in = res
        .get("loggedIn")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let owner_id = res
        .get("ownerId")
        .and_then(|v| v.as_str())
        .filter(|s| is_valid_user_id(s))
        .map(String::from);
    Ok((logged_in, owner_id))
}

async fn send_telegram_web_message(browser: &CdpBrowser, text: &str) -> anyhow::Result<bool> {
    let txt_json = serde_json::to_string(text)?;
    let js = format!(
        r#"
        const msg = {txt_json};
        const startBtn = Array.from(document.querySelectorAll('button')).find(b => /^(start|starten)$/i.test((b.innerText || '').trim()));
        if (startBtn && msg === '/newbot') {{
            startBtn.click();
            await new Promise(r => setTimeout(r, 900));
        }}
        const input = document.querySelector('.input-message-input[contenteditable="true"], [contenteditable="true"].input-message-input, .chat-input [contenteditable="true"], #editable-message-text, [contenteditable="true"]');
        if (!input) return {{ sent: false, error: 'Telegram Web message box not found' }};
        input.focus();
        input.textContent = '';
        try {{
            document.execCommand('insertText', false, msg);
        }} catch (_) {{}}
        if (!(input.textContent || '').includes(msg)) {{
            input.textContent = msg;
            input.dispatchEvent(new InputEvent('input', {{ bubbles: true, data: msg, inputType: 'insertText' }}));
        }} else {{
            input.dispatchEvent(new Event('input', {{ bubbles: true }}));
        }}
        await new Promise(r => setTimeout(r, 250));
        const sendBtn = document.querySelector('.btn-send, button.send, button[aria-label*="Send" i], button[title*="Send" i]');
        if (sendBtn && !sendBtn.disabled) {{
            sendBtn.click();
            return {{ sent: true, via: 'button' }};
        }}
        input.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }}));
        input.dispatchEvent(new KeyboardEvent('keyup', {{ key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }}));
        return {{ sent: true, via: 'enter' }};
        "#
    );
    let res = browser.eval_js(&js).await?;
    Ok(res.get("sent").and_then(|b| b.as_bool()).unwrap_or(false))
}

async fn read_botfather_recent_text(browser: &CdpBrowser) -> anyhow::Result<String> {
    let js = r#"
        const bubbles = Array.from(document.querySelectorAll('.bubble-content, .message, .Message, .text-content, code, pre'));
        const tail = bubbles.slice(-14).map(el => (el.innerText || el.textContent || '').trim()).filter(Boolean).join('\n');
        if (tail.length > 0) return tail;
        return (document.body?.innerText || '').slice(-3500);
    "#;
    let v = browser.eval_js(js).await?;
    Ok(v.as_str().unwrap_or("").to_string())
}

/// Step 1 of real Telegram "Do It For Me" setup: opens the user's real private Google Chrome
/// directly to Telegram Web (`@BotFather`) — already signed in if they use Telegram Web!
pub async fn start_botfather_auto_connect(
    browser: &CdpBrowser,
    desired_username: &str,
) -> anyhow::Result<TelegramAutoStartResult> {
    let suggested = sanitize_bot_username(desired_username, None);
    let _ = browser.open_url("https://web.telegram.org/k/#@BotFather").await?;
    sleep(Duration::from_millis(1600)).await;

    if browser.is_cdp_connected().await {
        let (logged_in, owner_id) = inspect_telegram_web_state(browser)
            .await
            .unwrap_or((false, None));

        let message = if logged_in {
            "Telegram Web is open and signed in! Click 'Automate @BotFather & Connect Now' to create your bot automatically.".into()
        } else {
            "Chrome opened to Telegram Web (@BotFather). Scan the QR code or sign in, then click 'Automate @BotFather & Connect Now'.".into()
        };
        return Ok(TelegramAutoStartResult {
            opened: true,
            already_logged_in: logged_in,
            detected_owner_user_id: owner_id,
            suggested_bot_username: suggested,
            message,
        });
    }

    Ok(TelegramAutoStartResult {
        opened: true,
        already_logged_in: true,
        detected_owner_user_id: None,
        suggested_bot_username: suggested,
        message: "Opened @BotFather in your real private Google Chrome! Make sure the @BotFather chat is visible and signed in, then click 'Automate @BotFather & Connect Now'.".into(),
    })
}

/// Step 2 of real Telegram "Do It For Me" setup: supports BOTH CDP mode (isolated debug profile)
/// AND Real Private Chrome UIA/Keyboard mode (default — zero separate profile needed!).
pub async fn complete_botfather_auto_connect(
    browser: &CdpBrowser,
    base_api_url: &str,
    bot_name: &str,
    desired_username: &str,
    owner_user_id: Option<&str>,
) -> anyhow::Result<TelegramAutoCompleteResult> {
    let clean_name = if bot_name.trim().is_empty() {
        "Noda PC Agent"
    } else {
        bot_name.trim()
    };

    let use_cdp = browser.is_cdp_connected().await;
    let mut detected_owner: Option<String> = None;
    let mut extracted_token: Option<String> = None;

    if use_cdp {
        let cur = browser
            .eval_js("return location.href;")
            .await
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        if !cur.to_lowercase().contains("web.telegram.org") {
            let _ = browser.open_url("https://web.telegram.org/k/#@BotFather").await?;
            sleep(Duration::from_millis(1800)).await;
        } else if !cur.to_lowercase().contains("botfather") {
            let _ = browser
                .eval_js("location.hash = '#@BotFather'; return true;")
                .await;
            sleep(Duration::from_millis(1500)).await;
        }

        let (logged_in, owner_opt) = inspect_telegram_web_state(browser)
            .await
            .unwrap_or((false, None));
        detected_owner = owner_opt;

        if !logged_in {
            return Ok(TelegramAutoCompleteResult {
                ok: false,
                needs_login: true,
                needs_owner_start: false,
                bot_username: None,
                bot_link: None,
                owner_user_id: None,
                message: "Telegram Web is still on the login screen. Scan the QR code or finish phone/2FA login in Chrome, then click 'Automate @BotFather & Connect Now' again.".into(),
                saved_config: None,
            });
        }

        if !send_telegram_web_message(browser, "/newbot").await? {
            return Ok(TelegramAutoCompleteResult {
                ok: false,
                needs_login: false,
                needs_owner_start: false,
                bot_username: None,
                bot_link: None,
                owner_user_id: None,
                message: "Could not find the Telegram Web message box for @BotFather. Make sure the @BotFather chat is open in Chrome, then retry (or paste your token in Manual Mode).".into(),
                saved_config: None,
            });
        }
        sleep(Duration::from_millis(1800)).await;
        let _ = send_telegram_web_message(browser, clean_name).await;
        sleep(Duration::from_millis(1800)).await;

        for attempt in 0..3u32 {
            let suffix = if attempt == 0 {
                None
            } else {
                let rand_part = (uuid::Uuid::new_v4().as_u128() % 8999) as u32 + 1000;
                Some(rand_part)
            };
            let candidate = sanitize_bot_username(desired_username, suffix);
            let _ = send_telegram_web_message(browser, &candidate).await;
            sleep(Duration::from_millis(2400)).await;

            let after_text = read_botfather_recent_text(browser).await.unwrap_or_default();
            if let Some(tok) = extract_bot_token(&after_text) {
                extracted_token = Some(tok);
                break;
            }
        }
    } else {
        // Real Private Chrome Mode (uses user's actual Chrome profile via Windows UIA + typing!)
        let _ = desktop::focus_window("Chrome");
        let _ = desktop::browser_uia_type("Write a message", "/newbot", true, true);
        sleep(Duration::from_millis(1800)).await;
        let _ = desktop::desktop_type(clean_name, true);
        sleep(Duration::from_millis(1800)).await;

        for attempt in 0..3u32 {
            let suffix = if attempt == 0 {
                None
            } else {
                let rand_part = (uuid::Uuid::new_v4().as_u128() % 8999) as u32 + 1000;
                Some(rand_part)
            };
            let candidate = sanitize_bot_username(desired_username, suffix);
            let _ = desktop::desktop_type(&candidate, true);
            sleep(Duration::from_millis(2400)).await;

            let uia = desktop::inspect_focused_ui(80).unwrap_or_else(|_| json!({}));
            if let Some(tok) = extract_bot_token(&uia.to_string()) {
                extracted_token = Some(tok);
                break;
            }
        }
    }

    let Some(token) = extracted_token else {
        return Ok(TelegramAutoCompleteResult {
            ok: false,
            needs_login: false,
            needs_owner_start: false,
            bot_username: None,
            bot_link: None,
            owner_user_id: owner_user_id.map(String::from).or(detected_owner),
            message: "Sent /newbot to @BotFather in Chrome, but couldn't automatically read the token from the reply. Copy the token shown in Chrome and paste it into Manual Token mode.".into(),
            saved_config: None,
        });
    };

    let bot_me = verify_bot_token(base_api_url, &token).await?;
    let _ = register_bot_commands(base_api_url, &token).await;
    let bot_link = format!("https://t.me/{}", bot_me.username);

    let mut final_owner = owner_user_id
        .map(str::trim)
        .filter(|s| is_valid_user_id(s))
        .map(String::from)
        .or(detected_owner);

    if final_owner.is_none() {
        final_owner = detect_owner_user_id_from_updates(base_api_url, &token)
            .await
            .ok()
            .flatten();
    }

    let saved = TelegramSavedConfig {
        bot_token: token,
        bot_username: bot_me.username.clone(),
        owner_user_id: final_owner.clone().unwrap_or_default(),
        setup_mode: "automated".into(),
        live_view_enabled: true,
        live_view_diff_threshold: 0.015,
    };

    if let Some(ref oid) = final_owner {
        let _ = send_message(
            base_api_url,
            &saved.bot_token,
            oid,
            &format!(
                "Noda v{} is now connected to @{} with strict Owner Lock!\nSend /help to see all commands (including /stop, /pause, /info, /host, /liveview).",
                env!("CARGO_PKG_VERSION"),
                bot_me.username
            ),
        )
        .await;
        return Ok(TelegramAutoCompleteResult {
            ok: true,
            needs_login: false,
            needs_owner_start: false,
            bot_username: Some(bot_me.username.clone()),
            bot_link: Some(bot_link),
            owner_user_id: Some(oid.clone()),
            message: format!(
                "Connected @{} with Owner Lock ({})! Live poller & commands are active.",
                bot_me.username, oid
            ),
            saved_config: Some(saved),
        });
    }

    Ok(TelegramAutoCompleteResult {
        ok: true,
        needs_login: false,
        needs_owner_start: true,
        bot_username: Some(bot_me.username.clone()),
        bot_link: Some(bot_link.clone()),
        owner_user_id: None,
        message: format!(
            "Created & verified @{}! Open {} and tap START once, then click 'Verify Owner Lock' (or enter your numeric User ID).",
            bot_me.username, bot_link
        ),
        saved_config: Some(saved),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn extracts_botfather_token_from_realistic_reply() {
        let sample = "Done! Congratulations on your new bot. You will find it at t.me/noda_test_bot. Use this token to access the HTTP API:\n7123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw\nKeep your token secure!";
        assert_eq!(
            extract_bot_token(sample).as_deref(),
            Some("7123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw")
        );
        assert!(extract_bot_token("No token here yet.").is_none());
    }

    #[test]
    fn sanitizes_bot_username_to_telegram_rules() {
        assert_eq!(sanitize_bot_username("My Noda Agent", None), "my_noda_agent_bot");
        assert_eq!(sanitize_bot_username("@noda_pc_bot", Some(4242)), "noda_pc_4242_bot");
        let long_name =
            sanitize_bot_username("very_long_custom_noda_windows_agent_name", Some(1234));
        assert!(long_name.len() <= 32 && long_name.ends_with("_1234_bot"));
    }

    #[test]
    fn owner_allowlist_accepts_exact_owner_and_blocks_strangers() {
        assert!(is_owner_authorized("104857600", "104857600"));
        assert!(!is_owner_authorized("104857600", "999999999"));
        assert!(!is_owner_authorized("", "104857600"));
    }

    #[test]
    fn parses_exact_telegram_commands_and_fuzzy_suggestions() {
        assert_eq!(parse_telegram_command("/stop"), TelegramCommand::Stop);
        assert_eq!(parse_telegram_command("/pause"), TelegramCommand::Pause);
        assert_eq!(parse_telegram_command("/resume"), TelegramCommand::Resume);
        assert_eq!(parse_telegram_command("/info"), TelegramCommand::Info);
        assert_eq!(parse_telegram_command("/help@noda_bot"), TelegramCommand::Help);
        assert_eq!(parse_telegram_command("/host"), TelegramCommand::Host { stop: false });
        assert_eq!(parse_telegram_command("/host stop"), TelegramCommand::Host { stop: true });
        assert_eq!(parse_telegram_command("/liveview on"), TelegramCommand::LiveView(Some(true)));
        assert_eq!(parse_telegram_command("/liveview off"), TelegramCommand::LiveView(Some(false)));
        assert_eq!(parse_telegram_command("/model qwen3.5:9b"), TelegramCommand::Model(Some("qwen3.5:9b".into())));
        assert_eq!(parse_telegram_command("/chrome private"), TelegramCommand::Chrome(Some("private".into())));
        assert_eq!(parse_telegram_command("/hud hide"), TelegramCommand::Hud(Some(false)));
        assert_eq!(parse_telegram_command("/sendfile C:\\test.txt"), TelegramCommand::SendFile("C:\\test.txt".into()));
        assert_eq!(parse_telegram_command("open youtube"), TelegramCommand::Prompt("open youtube".into()));

        match parse_telegram_command("/stpo") {
            TelegramCommand::DidYouMean { suggestion, .. } => assert_eq!(suggestion, "/stop"),
            other => panic!("Expected DidYouMean /stop, got {:?}", other),
        }
        match parse_telegram_command("/paue") {
            TelegramCommand::DidYouMean { suggestion, .. } => assert_eq!(suggestion, "/pause"),
            other => panic!("Expected DidYouMean /pause, got {:?}", other),
        }
        match parse_telegram_command("/hots") {
            TelegramCommand::DidYouMean { suggestion, .. } => assert_eq!(suggestion, "/host"),
            other => panic!("Expected DidYouMean /host, got {:?}", other),
        }
        match parse_telegram_command("/livview on") {
            TelegramCommand::DidYouMean { suggestion, original_args, .. } => {
                assert_eq!(suggestion, "/liveview");
                assert_eq!(original_args, "on");
            }
            other => panic!("Expected DidYouMean /liveview, got {:?}", other),
        }
        match parse_telegram_command("/hlep") {
            TelegramCommand::DidYouMean { suggestion, .. } => assert_eq!(suggestion, "/help"),
            other => panic!("Expected DidYouMean /help, got {:?}", other),
        }
    }

    #[test]
    fn frame_change_ratio_suppresses_identical_frames_and_detects_edits() {
        let a = vec![42u8; 4096];
        let mut b = a.clone();
        assert_eq!(compute_frame_change_ratio(&a, &b), 0.0);
        for slot in b.iter_mut().take(600) {
            *slot = 220;
        }
        assert!(compute_frame_change_ratio(&a, &b) > 0.015);
    }

    #[tokio::test]
    async fn telegram_bot_api_verifies_token_enforces_owner_lock_and_sends_message_and_doc() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base_url = format!("http://127.0.0.1:{port}");
        let sent_msgs = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sent_clone = sent_msgs.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let sc = sent_clone.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 32768];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first = req.lines().next().unwrap_or("");
                    let path = first.split_whitespace().nth(1).unwrap_or("");
                    let body = req.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");

                    let resp_json = if path.ends_with("/getMe") {
                        json!({
                            "ok": true,
                            "result": { "id": 777, "is_bot": true, "first_name": "Noda", "username": "noda_demo_bot" }
                        })
                    } else if path.ends_with("/sendMessage") {
                        sc.lock().unwrap().push(body.to_string());
                        json!({ "ok": true, "result": { "message_id": 42 } })
                    } else if path.ends_with("/sendDocument") {
                        json!({ "ok": true, "result": { "message_id": 99 } })
                    } else if path.ends_with("/setMyCommands") {
                        json!({ "ok": true, "result": true })
                    } else if path.ends_with("/getUpdates") {
                        json!({
                            "ok": true,
                            "result": [
                                {
                                    "update_id": 1,
                                    "message": { "message_id": 10, "chat": { "id": 99999 }, "from": { "id": 99999 }, "text": "intruder" }
                                },
                                {
                                    "update_id": 2,
                                    "message": { "message_id": 11, "chat": { "id": 12345678 }, "from": { "id": 12345678 }, "text": "/start" }
                                }
                            ]
                        })
                    } else {
                        json!({ "ok": false, "description": "unknown" })
                    };

                    let s = resp_json.to_string();
                    let http = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        s.len(),
                        s
                    );
                    let _ = sock.write_all(http.as_bytes()).await;
                });
            }
        });

        let token = "7123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw";
        let me = verify_bot_token(&base_url, token).await.unwrap();
        assert_eq!(me.username, "noda_demo_bot");

        register_bot_commands(&base_url, token).await.unwrap();

        let msg_id = send_message(&base_url, token, "12345678", "Hello owner!").await.unwrap();
        assert_eq!(msg_id, 42);
        assert!(sent_msgs.lock().unwrap()[0].contains("Hello owner!"));

        let doc_id = send_document_bytes(&base_url, token, "12345678", "report.txt", b"ok", "report").await.unwrap();
        assert_eq!(doc_id, 99);

        let too_big = vec![0u8; TELEGRAM_MAX_FILE_BYTES + 1];
        assert!(send_document_bytes(&base_url, token, "12345678", "huge.bin", &too_big, "").await.is_err());

        let updates = get_updates(&base_url, token, None, 0).await.unwrap();
        assert_eq!(updates.len(), 2);
        let authorized: Vec<_> = updates
            .iter()
            .filter(|u| is_owner_authorized("12345678", &u.from_user_id))
            .collect();
        assert_eq!(authorized.len(), 1);
        assert_eq!(authorized[0].text.as_deref(), Some("/start"));
    }
}
