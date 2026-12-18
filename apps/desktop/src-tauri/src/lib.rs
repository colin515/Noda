use noda_core::agent::{
    execute_agent_turn_with_events, AgentEvent, AgentRunRequest, AgentRunResult,
    AgentRuntimeContext, AskUserRequest, ExecutionPlanStep, RunControl,
};
use noda_core::benchmark::{recommend_model, BenchmarkRecommendation};
use noda_core::browser::CdpBrowser;
use noda_core::desktop;
use noda_core::guard::{GuardAction, GuardDecision, SecurityGuard};
use noda_core::ollama::{OllamaClient, OllamaStatus};
use noda_core::pipeline::{build_prompt_plan as core_build_plan, PromptPlan};
use noda_core::replay::ReplayStore;
use noda_core::slots::{ResourceProfile, SlotStatusSnapshot, SmartSlotManager};
use noda_core::storage::{export_user_backup, NodaPaths};
use noda_core::telegram::{
    self, TelegramAutoCompleteResult, TelegramAutoStartResult, TelegramPublicStatus,
    TelegramSavedConfig, DEFAULT_TELEGRAM_API_URL,
};
use noda_core::updater::{evaluate_openclaw_update, CompatManifest, OpenClawUpdateCheck};
use noda_core::vault::{EphemeralVault, SecretKind, TargetBinding};
use noda_core::watchdog::{WatchdogManager, WatchdogState};
use noda_win32::telemetry::{collect_hardware_spec, collect_live_telemetry};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, PhysicalPosition, PhysicalSize, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudActionItem {
    pub tool: String,
    pub summary: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudMiniChatItem {
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudStateSnapshot {
    pub status: String,
    pub goal: String,
    pub current_step_label: String,
    pub current_step_index: usize,
    pub total_steps: usize,
    pub plan_steps: Vec<ExecutionPlanStep>,
    pub recent_actions: Vec<HudActionItem>,
    pub mini_chat: Vec<HudMiniChatItem>,
    pub pending_question: Option<AskUserRequest>,
    pub completion_summary: Option<String>,
    pub ignore_user_mouse: bool,
    pub pause_hotkey: String,
}

impl Default for HudStateSnapshot {
    fn default() -> Self {
        Self {
            status: "idle".into(),
            goal: String::new(),
            current_step_label: String::new(),
            current_step_index: 0,
            total_steps: 0,
            plan_steps: Vec::new(),
            recent_actions: Vec::new(),
            mini_chat: Vec::new(),
            pending_question: None,
            completion_summary: None,
            ignore_user_mouse: true,
            pause_hotkey: "Escape".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CursorOverlayState {
    pub visible: bool,
    pub controlling: bool,
    pub status: String,
    pub x: i32,
    pub y: i32,
    pub clicking: bool,
    pub action_label: String,
    pub ignore_user_mouse: bool,
    pub pause_hotkey: String,
}

impl Default for CursorOverlayState {
    fn default() -> Self {
        Self {
            visible: false,
            controlling: false,
            status: "idle".into(),
            x: 480,
            y: 320,
            clicking: false,
            action_label: "Noda Agent".into(),
            ignore_user_mouse: true,
            pause_hotkey: "Escape".into(),
        }
    }
}

pub struct NodaHostState {
    pub paths: NodaPaths,
    pub guard: SecurityGuard,
    pub vault: Arc<EphemeralVault>,
    pub slots: Mutex<SmartSlotManager>,
    pub watchdog: WatchdogManager,
    pub browser: CdpBrowser,
    pub agent_control: RunControl,
    pub hud_state: Arc<Mutex<HudStateSnapshot>>,
    pub active_run_seq: Arc<AtomicU64>,
    pub telegram_stop_flag: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    pub telegram_last_error: Arc<Mutex<Option<String>>>,
}

#[derive(Serialize)]
struct VaultStoreResult {
    handle: String,
    #[serde(rename = "wipedSource")]
    wiped_source: bool,
}

#[derive(Serialize)]
struct BackupExportResult {
    filename: String,
    json: String,
}

#[derive(Serialize)]
struct RuntimeStatus {
    ollama: OllamaStatus,
    openclaw_gateway_reachable: bool,
    browser_executable: Option<String>,
}

#[derive(Serialize)]
struct GithubReleaseInfo {
    current_version: String,
    latest_tag: String,
    update_available: bool,
    download_url: String,
    release_url: String,
}

#[derive(Deserialize)]
struct GithubApiRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GithubApiAsset>,
}

#[derive(Deserialize)]
struct GithubApiAsset {
    name: String,
    browser_download_url: String,
}

fn spawn_detached_hidden(mut cmd: Command) {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = cmd.spawn();
}

fn normalize_hotkey_accelerator(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Escape".into();
    }
    trimmed
        .replace("Ctrl+", "Control+")
        .replace("ctrl+", "Control+")
}

/// Reliably bring the main Noda window back (unminimize, show, focus) or recreate it if destroyed.
pub fn show_or_recreate_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }
    if let Ok(win) = tauri::WebviewWindowBuilder::new(
        app,
        "main",
        tauri::WebviewUrl::App("index.html".into()),
    )
    .title("Noda")
    .inner_size(1240.0, 820.0)
    .min_inner_size(900.0, 620.0)
    .center()
    .build()
    {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn position_and_show_overlays(app: &tauri::AppHandle, show_cursor_border: bool) {
    let monitor = app
        .get_webview_window("main")
        .and_then(|w| w.primary_monitor().ok().flatten())
        .or_else(|| {
            app.get_webview_window("mini-hud")
                .and_then(|w| w.primary_monitor().ok().flatten())
        });

    if show_cursor_border {
        if let Some(cursor_win) = app.get_webview_window("virtual-cursor") {
            if let Some(ref m) = monitor {
                let _ = cursor_win.set_position(PhysicalPosition::new(
                    m.position().x,
                    m.position().y,
                ));
                let _ = cursor_win.set_size(PhysicalSize::new(
                    m.size().width,
                    m.size().height,
                ));
            }
            let _ = cursor_win.set_ignore_cursor_events(true);
            let _ = cursor_win.set_focusable(false);
            let _ = cursor_win.set_always_on_top(true);
            let _ = cursor_win.show();
        }
    }

    if let Some(hud_win) = app.get_webview_window("mini-hud") {
        if let Some(ref m) = monitor {
            let scale = m.scale_factor();
            let work = m.work_area();
            let hud_w = (360.0 * scale) as i32;
            let hud_h = (390.0 * scale) as i32;
            let margin = (16.0 * scale) as i32;
            let x = work.position.x + (work.size.width as i32) - hud_w - margin;
            let y = work.position.y + (work.size.height as i32) - hud_h - margin;
            let _ = hud_win.set_size(PhysicalSize::new(hud_w.max(320) as u32, hud_h.max(340) as u32));
            let _ = hud_win.set_position(PhysicalPosition::new(x.max(work.position.x), y.max(work.position.y)));
        }
        let _ = hud_win.set_always_on_top(true);
        let _ = hud_win.show();
    }
}

fn hide_cursor_overlay(app: &tauri::AppHandle) {
    let _ = app.emit("noda://cursor-update", &CursorOverlayState::default());
    if let Some(cursor_win) = app.get_webview_window("virtual-cursor") {
        let _ = cursor_win.hide();
    }
}

fn schedule_hide_mini_hud(app: tauri::AppHandle, seq_arc: Arc<AtomicU64>, my_seq: u64, delay_ms: u64) {
    if delay_ms == 0 {
        if let Some(hud_win) = app.get_webview_window("mini-hud") {
            let _ = hud_win.hide();
        }
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        if seq_arc.load(Ordering::SeqCst) == my_seq {
            if let Some(hud_win) = app.get_webview_window("mini-hud") {
                let _ = hud_win.hide();
            }
        }
    });
}

fn emit_hud_snapshot(app: &tauri::AppHandle, hud_state: &Arc<Mutex<HudStateSnapshot>>) {
    let snap = hud_state.lock().ok().map(|g| g.clone());
    if let Some(s) = snap {
        let _ = app.emit("noda://hud-state", &s);
    }
}

fn stop_telegram_poller(stop_slot: &Arc<Mutex<Option<Arc<AtomicBool>>>>) {
    if let Ok(mut guard) = stop_slot.lock() {
        if let Some(flag) = guard.take() {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

fn spawn_telegram_poller(
    app: tauri::AppHandle,
    cfg: TelegramSavedConfig,
    user_data_dir: PathBuf,
    browser: CdpBrowser,
    guard: SecurityGuard,
    vault: Arc<EphemeralVault>,
    control: RunControl,
    stop_slot: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    last_error_slot: Arc<Mutex<Option<String>>>,
) {
    stop_telegram_poller(&stop_slot);
    if !telegram::is_valid_user_id(&cfg.owner_user_id) || cfg.bot_token.trim().is_empty() {
        return;
    }

    let stop_flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut g) = stop_slot.lock() {
        *g = Some(stop_flag.clone());
    }
    if let Ok(mut e) = last_error_slot.lock() {
        *e = None;
    }

    tauri::async_runtime::spawn(async move {
        let mut offset: Option<i64> = None;
        while !stop_flag.load(Ordering::SeqCst) {
            match telegram::get_updates(DEFAULT_TELEGRAM_API_URL, &cfg.bot_token, offset, 20).await
            {
                Ok(updates) => {
                    if let Ok(mut e) = last_error_slot.lock() {
                        *e = None;
                    }
                    for upd in updates {
                        offset = Some(upd.update_id + 1);
                        // Unbypassable Owner Lock allowlist!
                        if !telegram::is_owner_authorized(&cfg.owner_user_id, &upd.from_user_id) {
                            continue;
                        }
                        let text = upd.text.unwrap_or_default().trim().to_string();
                        if text.is_empty() {
                            continue;
                        }
                        let chat_id_str = upd.chat_id.to_string();
                        let lower = text.to_lowercase();
                        if lower == "/start" || lower == "/ping" {
                            let _ = telegram::send_message(
                                DEFAULT_TELEGRAM_API_URL,
                                &cfg.bot_token,
                                &chat_id_str,
                                &format!(
                                    "Noda v{} is online and locked to your Telegram ID ({}). Send any task or /pause /stop.",
                                    env!("CARGO_PKG_VERSION"),
                                    cfg.owner_user_id
                                ),
                            )
                            .await;
                            continue;
                        }
                        if lower == "/stop" || lower == "/abort" {
                            control.request_abort();
                            let _ = telegram::send_message(
                                DEFAULT_TELEGRAM_API_URL,
                                &cfg.bot_token,
                                &chat_id_str,
                                "Kill-Switch triggered — stopped active Noda task.",
                            )
                            .await;
                            continue;
                        }
                        if lower == "/pause" {
                            let paused = control.toggle_pause();
                            let _ = telegram::send_message(
                                DEFAULT_TELEGRAM_API_URL,
                                &cfg.bot_token,
                                &chat_id_str,
                                if paused {
                                    "Active Noda task paused."
                                } else {
                                    "Active Noda task resumed."
                                },
                            )
                            .await;
                            continue;
                        }

                        // If waiting for ask_user reply, route Telegram reply straight to the waiting question!
                        if let Some(pending_q) = control.get_pending_question() {
                            control.submit_question_answer(&pending_q.request_id, text.clone());
                            let _ = telegram::send_message(
                                DEFAULT_TELEGRAM_API_URL,
                                &cfg.bot_token,
                                &chat_id_str,
                                "Got your answer — continuing the task now!",
                            )
                            .await;
                            continue;
                        }

                        // Execute task via local Ollama agent
                        let _ = telegram::send_message(
                            DEFAULT_TELEGRAM_API_URL,
                            &cfg.bot_token,
                            &chat_id_str,
                            &format!("Running task on your PC: {}", text.chars().take(120).collect::<String>()),
                        )
                        .await;

                        let ctx = AgentRuntimeContext {
                            user_data_dir: user_data_dir.clone(),
                            browser: browser.clone(),
                            guard: guard.clone(),
                            vault: vault.clone(),
                            control: control.clone(),
                        };
                        let app_clone = app.clone();
                        let res = execute_agent_turn_with_events(
                            &ctx,
                            AgentRunRequest {
                                chat_id: format!("telegram-{}", upd.chat_id),
                                prompt: text,
                                history: vec![],
                                model: "qwen3.5:9b".into(),
                                ollama_base_url: "http://127.0.0.1:11434".into(),
                                keep_alive: "5m".into(),
                                memory_context: String::new(),
                                dry_run: false,
                                max_steps: 20,
                                step_isolation: true,
                                ignore_user_mouse: true,
                                max_plan_steps: 40,
                            },
                            move |ev| {
                                if let AgentEvent::Trace(tr) = ev {
                                    let _ = app_clone.emit("noda://agent-trace", &tr);
                                }
                            },
                        )
                        .await;
                        let _ = telegram::send_message(
                            DEFAULT_TELEGRAM_API_URL,
                            &cfg.bot_token,
                            &chat_id_str,
                            &res.reply,
                        )
                        .await;
                    }
                }
                Err(err) => {
                    if let Ok(mut e) = last_error_slot.lock() {
                        *e = Some(err.to_string());
                    }
                    tokio::time::sleep(Duration::from_secs(4)).await;
                }
            }
        }
    });
}

async fn check_openclaw_gateway_reachable() -> bool {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(800))
        .build()
        .ok();
    let Some(c) = client else { return false };
    c.get("http://127.0.0.1:18789/")
        .send()
        .await
        .map(|r| r.status().is_success() || r.status().as_u16() == 426 || r.status().as_u16() == 404)
        .unwrap_or(false)
}

fn try_launch_local_ollama() {
    #[cfg(target_os = "windows")]
    {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let candidates = [
            PathBuf::from(&local).join(r"Programs\Ollama\ollama.exe"),
            PathBuf::from("ollama.exe"),
        ];
        for exe in candidates {
            if exe.exists() || exe == PathBuf::from("ollama.exe") {
                let mut c = Command::new(&exe);
                c.arg("serve");
                spawn_detached_hidden(c);
                return;
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut c = Command::new("ollama");
        c.arg("serve");
        spawn_detached_hidden(c);
    }
}

fn try_launch_openclaw_gateway(paths: &NodaPaths) {
    let node_bin = if cfg!(target_os = "windows") {
        paths.runtime_dir.join("node").join("node.exe")
    } else {
        PathBuf::from("node")
    };
    let openclaw_entry = paths
        .runtime_dir
        .join("openclaw")
        .join("node_modules")
        .join("openclaw")
        .join("openclaw.mjs");
    if node_bin.exists() && openclaw_entry.exists() {
        let mut c = Command::new(node_bin);
        c.arg(openclaw_entry)
            .arg("gateway")
            .arg("--port")
            .arg("18789");
        spawn_detached_hidden(c);
    }
}

#[tauri::command]
async fn get_runtime_status(
    #[allow(non_snake_case)] ollamaBaseUrl: Option<String>,
) -> RuntimeStatus {
    let base = ollamaBaseUrl.unwrap_or_else(|| "http://127.0.0.1:11434".into());
    let ollama = OllamaClient::new(base).status().await;
    let openclaw_gateway_reachable = check_openclaw_gateway_reachable().await;
    let browser_executable =
        CdpBrowser::find_browser_executable().map(|p| p.to_string_lossy().to_string());
    RuntimeStatus {
        ollama,
        openclaw_gateway_reachable,
        browser_executable,
    }
}

#[tauri::command]
async fn start_local_services(
    #[allow(non_snake_case)] ollamaBaseUrl: Option<String>,
    state: State<'_, NodaHostState>,
) -> Result<RuntimeStatus, String> {
    let base = ollamaBaseUrl.unwrap_or_else(|| "http://127.0.0.1:11434".into());
    let client = OllamaClient::new(&base);
    if !client.status().await.reachable {
        try_launch_local_ollama();
    }
    if !check_openclaw_gateway_reachable().await {
        try_launch_openclaw_gateway(&state.paths);
    }
    tokio::time::sleep(Duration::from_millis(1200)).await;
    Ok(get_runtime_status(Some(base)).await)
}

#[tauri::command]
async fn pull_ollama_model(
    model: String,
    #[allow(non_snake_case)] ollamaBaseUrl: Option<String>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let base = ollamaBaseUrl.unwrap_or_else(|| "http://127.0.0.1:11434".into());
    let client = OllamaClient::new(&base);
    client
        .pull_model(&model, |progress| {
            let _ = app.emit("noda://pull-progress", &progress);
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn execute_agent_prompt(
    request: AgentRunRequest,
    #[allow(non_snake_case)] pauseHotkey: Option<String>,
    #[allow(non_snake_case)] showVirtualPointer: Option<bool>,
    #[allow(non_snake_case)] showBorderGlow: Option<bool>,
    #[allow(non_snake_case)] notifyOnComplete: Option<bool>,
    app: tauri::AppHandle,
    state: State<'_, NodaHostState>,
) -> Result<AgentRunResult, String> {
    let my_seq = state.active_run_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let hotkey_label = pauseHotkey.unwrap_or_else(|| "Escape".into());
    let show_overlay_window = !request.dry_run
        && (showVirtualPointer.unwrap_or(true) || showBorderGlow.unwrap_or(true));
    let notify_enabled = notifyOnComplete.unwrap_or(true) && !request.dry_run;
    let ignore_mouse = request.ignore_user_mouse;

    // Auto-start Ollama if installed locally and currently asleep
    let client = OllamaClient::new(&request.ollama_base_url);
    if !client.status().await.reachable {
        try_launch_local_ollama();
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }

    // Initialize shared HUD state snapshot
    {
        if let Ok(mut h) = state.hud_state.lock() {
            *h = HudStateSnapshot {
                status: "running".into(),
                goal: request.prompt.clone(),
                current_step_label: format!("Starting on {}...", request.model),
                current_step_index: 0,
                total_steps: 0,
                plan_steps: Vec::new(),
                recent_actions: Vec::new(),
                mini_chat: vec![HudMiniChatItem {
                    role: "agent".into(),
                    text: format!("Working on: {}", request.prompt.chars().take(90).collect::<String>()),
                }],
                pending_question: None,
                completion_summary: None,
                ignore_user_mouse: ignore_mouse,
                pause_hotkey: hotkey_label.clone(),
            };
        }
    }

    if !request.dry_run {
        position_and_show_overlays(&app, show_overlay_window);
        emit_hud_snapshot(&app, &state.hud_state);
        let _ = app.emit(
            "noda://cursor-update",
            &CursorOverlayState {
                visible: showVirtualPointer.unwrap_or(true),
                controlling: showBorderGlow.unwrap_or(true),
                status: "running".into(),
                x: 480,
                y: 280,
                clicking: false,
                action_label: "Noda Controlling PC".into(),
                ignore_user_mouse: ignore_mouse,
                pause_hotkey: hotkey_label.clone(),
            },
        );

        // Register system-wide Pause Hotkey (Escape or user-configured combo)
        let accel = normalize_hotkey_accelerator(&hotkey_label);
        let ctrl_for_hk = state.agent_control.clone();
        let hud_for_hk = state.hud_state.clone();
        let hk_label_clone = hotkey_label.clone();
        let _ = app.global_shortcut().unregister_all();
        let _ = app.global_shortcut().on_shortcut(accel.as_str(), move |app_h, _sc, ev| {
            if ev.state != ShortcutState::Pressed {
                return;
            }
            if ctrl_for_hk.suppress_global_hotkey.load(Ordering::SeqCst) {
                return;
            }
            let paused = ctrl_for_hk.toggle_pause();
            let next_status = if paused { "paused" } else { "running" };
            if let Ok(mut h) = hud_for_hk.lock() {
                h.status = next_status.into();
                h.current_step_label = if paused {
                    format!("Paused — press {} to resume", hk_label_clone)
                } else {
                    "Resumed task".into()
                };
            }
            emit_hud_snapshot(app_h, &hud_for_hk);
            let _ = app_h.emit("noda://pause-toggled", paused);
            let _ = app_h.emit(
                "noda://cursor-update",
                &CursorOverlayState {
                    visible: true,
                    controlling: true,
                    status: next_status.into(),
                    x: 480,
                    y: 280,
                    clicking: false,
                    action_label: if paused { "Paused" } else { "Resumed" }.into(),
                    ignore_user_mouse: ctrl_for_hk.ignore_user_mouse.load(Ordering::SeqCst),
                    pause_hotkey: hk_label_clone.clone(),
                },
            );
        });
    }

    let ctx = AgentRuntimeContext {
        user_data_dir: state.paths.user_data_dir.clone(),
        browser: state.browser.clone(),
        guard: state.guard.clone(),
        vault: state.vault.clone(),
        control: state.agent_control.clone(),
    };

    let app_ev = app.clone();
    let hud_arc = state.hud_state.clone();
    let pointer_enabled = showVirtualPointer.unwrap_or(true);
    let border_enabled = showBorderGlow.unwrap_or(true);
    let hk_ev = hotkey_label.clone();

    let result = execute_agent_turn_with_events(&ctx, request, move |ev| match ev {
        AgentEvent::Trace(tr) => {
            if let Ok(mut h) = hud_arc.lock() {
                h.current_step_label = format!("{} ({})", tr.chosen_step, tr.status);
                h.recent_actions.push(HudActionItem {
                    tool: tr.tool_name.clone(),
                    summary: tr.result_summary.chars().take(120).collect(),
                    status: tr.status.clone(),
                });
                if h.recent_actions.len() > 6 {
                    let drop_n = h.recent_actions.len() - 6;
                    h.recent_actions.drain(0..drop_n);
                }
            }
            let _ = app_ev.emit("noda://agent-trace", &tr);
            emit_hud_snapshot(&app_ev, &hud_arc);
        }
        AgentEvent::PlanUpdate(steps) => {
            if let Ok(mut h) = hud_arc.lock() {
                h.total_steps = steps.len();
                h.current_step_index = steps
                    .iter()
                    .find(|s| s.status == "in_progress")
                    .map(|s| s.index)
                    .unwrap_or(steps.iter().filter(|s| s.status == "done").count());
                h.plan_steps = steps.clone();
            }
            let _ = app_ev.emit("noda://plan-update", &steps);
            emit_hud_snapshot(&app_ev, &hud_arc);
        }
        AgentEvent::AskUser(q) => {
            if let Ok(mut h) = hud_arc.lock() {
                h.status = "waiting_user".into();
                h.pending_question = Some(q.clone());
                h.current_step_label = "Question for you".into();
                h.mini_chat.push(HudMiniChatItem {
                    role: "agent".into(),
                    text: format!("Question: {}", q.question),
                });
            }
            if notify_enabled {
                let _ = desktop::send_windows_notification("Noda Needs Your Input", &q.question);
            }
            let _ = app_ev.emit("noda://ask-user", &q);
            emit_hud_snapshot(&app_ev, &hud_arc);
        }
        AgentEvent::AskUserResolved { request_id, answer } => {
            if let Ok(mut h) = hud_arc.lock() {
                h.status = "running".into();
                h.pending_question = None;
                h.mini_chat.push(HudMiniChatItem {
                    role: "user".into(),
                    text: answer.clone(),
                });
            }
            let _ = app_ev.emit(
                "noda://ask-user-resolved",
                &serde_json::json!({ "request_id": request_id, "answer": answer }),
            );
            emit_hud_snapshot(&app_ev, &hud_arc);
        }
        AgentEvent::Cursor(c) => {
            let _ = app_ev.emit(
                "noda://cursor-update",
                &CursorOverlayState {
                    visible: c.visible && pointer_enabled,
                    controlling: c.controlling && border_enabled,
                    status: c.status,
                    x: c.x,
                    y: c.y,
                    clicking: c.clicking,
                    action_label: c.action_label,
                    ignore_user_mouse: ignore_mouse,
                    pause_hotkey: hk_ev.clone(),
                },
            );
        }
        AgentEvent::SteeringApplied { message } => {
            if let Ok(mut h) = hud_arc.lock() {
                h.mini_chat.push(HudMiniChatItem {
                    role: "agent".into(),
                    text: format!("Redirect applied: {}", message.chars().take(90).collect::<String>()),
                });
            }
            emit_hud_snapshot(&app_ev, &hud_arc);
        }
        AgentEvent::StatusChanged { status, label } => {
            if let Ok(mut h) = hud_arc.lock() {
                h.status = status.clone();
                h.current_step_label = label;
            }
            emit_hud_snapshot(&app_ev, &hud_arc);
        }
    })
    .await;

    // Clean up global shortcut & glowing screen border immediately
    let _ = app.global_shortcut().unregister_all();
    hide_cursor_overlay(&app);

    let short_summary: String = result
        .reply
        .lines()
        .find(|l| !l.trim().is_empty() && !l.trim().starts_with('#'))
        .unwrap_or("Finished executing task.")
        .chars()
        .take(180)
        .collect();

    if let Ok(mut h) = state.hud_state.lock() {
        h.status = if result.aborted { "idle" } else { "completed" }.into();
        h.pending_question = None;
        h.completion_summary = Some(short_summary.clone());
        h.current_step_label = if result.aborted {
            "Aborted".into()
        } else if result.ok {
            "Done!".into()
        } else {
            "Finished with issue".into()
        };
    }
    emit_hud_snapshot(&app, &state.hud_state);

    if notify_enabled && result.ok && !result.aborted {
        let _ = desktop::send_windows_notification("Noda Task Completed", &short_summary);
    }

    // Keep Mini-HUD briefly visible showing "Done!" then auto-hide if no new task started
    schedule_hide_mini_hud(
        app,
        state.active_run_seq.clone(),
        my_seq,
        if result.aborted { 0 } else { 4500 },
    );

    Ok(result)
}

#[tauri::command]
fn send_agent_steering(
    message: String,
    app: tauri::AppHandle,
    state: State<'_, NodaHostState>,
) {
    let clean = message.trim().to_string();
    if clean.is_empty() {
        return;
    }
    state.agent_control.push_steering(clean.clone());
    if let Ok(mut h) = state.hud_state.lock() {
        h.mini_chat.push(HudMiniChatItem {
            role: "user".into(),
            text: clean,
        });
        if h.status == "paused" {
            h.status = "running".into();
        }
    }
    emit_hud_snapshot(&app, &state.hud_state);
}

#[tauri::command]
fn answer_agent_question(
    #[allow(non_snake_case)] requestId: String,
    answer: String,
    app: tauri::AppHandle,
    state: State<'_, NodaHostState>,
) -> bool {
    let ok = state.agent_control.submit_question_answer(&requestId, answer.clone());
    if let Ok(mut h) = state.hud_state.lock() {
        h.pending_question = None;
        h.status = "running".into();
        h.mini_chat.push(HudMiniChatItem {
            role: "user".into(),
            text: answer,
        });
    }
    emit_hud_snapshot(&app, &state.hud_state);
    ok
}

#[tauri::command]
fn get_hud_state(state: State<'_, NodaHostState>) -> HudStateSnapshot {
    state
        .hud_state
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn focus_main_window(app: tauri::AppHandle) {
    show_or_recreate_main_window(&app);
}

#[tauri::command]
fn save_app_settings(
    #[allow(non_snake_case)] settingsJson: String,
    state: State<'_, NodaHostState>,
) -> Result<(), String> {
    std::fs::create_dir_all(&state.paths.user_data_dir).map_err(|e| e.to_string())?;
    std::fs::write(&state.paths.config_file, settingsJson).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn load_app_settings(state: State<'_, NodaHostState>) -> Option<String> {
    std::fs::read_to_string(&state.paths.config_file).ok()
}

// --- REAL TELEGRAM CONNECTOR COMMANDS ---

#[tauri::command]
fn telegram_get_status(state: State<'_, NodaHostState>) -> TelegramPublicStatus {
    let poller_running = state
        .telegram_stop_flag
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|f| !f.load(Ordering::SeqCst)))
        .unwrap_or(false);
    let last_error = state.telegram_last_error.lock().ok().and_then(|g| g.clone());
    if let Some(cfg) = telegram::load_saved_config(&state.paths.user_data_dir) {
        cfg.to_public_status(poller_running, last_error)
    } else {
        TelegramPublicStatus::default()
    }
}

#[tauri::command]
async fn telegram_start_auto_connect(
    #[allow(non_snake_case)] botUsername: String,
    state: State<'_, NodaHostState>,
) -> Result<TelegramAutoStartResult, String> {
    telegram::start_botfather_auto_connect(&state.browser, &botUsername)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn telegram_complete_auto_connect(
    #[allow(non_snake_case)] botName: String,
    #[allow(non_snake_case)] botUsername: String,
    #[allow(non_snake_case)] ownerUserId: Option<String>,
    app: tauri::AppHandle,
    state: State<'_, NodaHostState>,
) -> Result<TelegramAutoCompleteResult, String> {
    let res = telegram::complete_botfather_auto_connect(
        &state.browser,
        DEFAULT_TELEGRAM_API_URL,
        &botName,
        &botUsername,
        ownerUserId.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())?;

    if let Some(cfg) = res.saved_config.clone() {
        telegram::save_config(&state.paths.user_data_dir, &cfg).map_err(|e| e.to_string())?;
        if telegram::is_valid_user_id(&cfg.owner_user_id) {
            spawn_telegram_poller(
                app,
                cfg,
                state.paths.user_data_dir.clone(),
                state.browser.clone(),
                state.guard.clone(),
                state.vault.clone(),
                state.agent_control.clone(),
                state.telegram_stop_flag.clone(),
                state.telegram_last_error.clone(),
            );
        }
    }
    Ok(res)
}

#[tauri::command]
async fn telegram_connect_manual(
    #[allow(non_snake_case)] botToken: String,
    #[allow(non_snake_case)] ownerUserId: Option<String>,
    app: tauri::AppHandle,
    state: State<'_, NodaHostState>,
) -> Result<TelegramPublicStatus, String> {
    let token = botToken.trim().to_string();
    let me = telegram::verify_bot_token(DEFAULT_TELEGRAM_API_URL, &token)
        .await
        .map_err(|e| e.to_string())?;

    let mut owner_id = ownerUserId
        .map(|s| s.trim().to_string())
        .filter(|s| telegram::is_valid_user_id(s))
        .unwrap_or_default();

    if owner_id.is_empty() {
        if let Ok(Some(found)) =
            telegram::detect_owner_user_id_from_updates(DEFAULT_TELEGRAM_API_URL, &token).await
        {
            owner_id = found;
        }
    }

    let cfg = TelegramSavedConfig {
        bot_token: token,
        bot_username: me.username.clone(),
        owner_user_id: owner_id.clone(),
        setup_mode: "manual".into(),
        live_view_enabled: true,
        live_view_diff_threshold: 0.015,
    };
    telegram::save_config(&state.paths.user_data_dir, &cfg).map_err(|e| e.to_string())?;

    if telegram::is_valid_user_id(&owner_id) {
        let _ = telegram::send_message(
            DEFAULT_TELEGRAM_API_URL,
            &cfg.bot_token,
            &owner_id,
            &format!("Noda v{} connected to @{} with Owner Lock!", env!("CARGO_PKG_VERSION"), me.username),
        )
        .await;
        spawn_telegram_poller(
            app,
            cfg.clone(),
            state.paths.user_data_dir.clone(),
            state.browser.clone(),
            state.guard.clone(),
            state.vault.clone(),
            state.agent_control.clone(),
            state.telegram_stop_flag.clone(),
            state.telegram_last_error.clone(),
        );
    }

    Ok(cfg.to_public_status(telegram::is_valid_user_id(&owner_id), None))
}

#[tauri::command]
async fn telegram_test_message(state: State<'_, NodaHostState>) -> Result<String, String> {
    let cfg = telegram::load_saved_config(&state.paths.user_data_dir)
        .ok_or_else(|| "Telegram is not connected yet.".to_string())?;
    if !telegram::is_valid_user_id(&cfg.owner_user_id) {
        return Err(
            "Owner Telegram User ID is missing. Tap Start in your bot chat on Telegram and click Verify."
                .into(),
        );
    }
    telegram::send_message(
        DEFAULT_TELEGRAM_API_URL,
        &cfg.bot_token,
        &cfg.owner_user_id,
        &format!("Test message from Noda v{} on your Windows PC — connection is working!", env!("CARGO_PKG_VERSION")),
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(format!("Test message sent to Telegram ID {}", cfg.owner_user_id))
}

#[tauri::command]
fn telegram_disconnect(state: State<'_, NodaHostState>) -> Result<(), String> {
    stop_telegram_poller(&state.telegram_stop_flag);
    telegram::delete_config(&state.paths.user_data_dir).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn toggle_pause_active_run(app: tauri::AppHandle, state: State<'_, NodaHostState>) -> bool {
    let paused = state.agent_control.toggle_pause();
    if let Ok(mut h) = state.hud_state.lock() {
        if h.status == "running" || h.status == "paused" {
            h.status = if paused { "paused" } else { "running" }.into();
        }
    }
    emit_hud_snapshot(&app, &state.hud_state);
    paused
}

#[tauri::command]
fn rollback_file_snapshot(
    #[allow(non_snake_case)] snapshotId: String,
    state: State<'_, NodaHostState>,
) -> Result<String, String> {
    let store = ReplayStore::open(&state.paths.user_data_dir).map_err(|e| e.to_string())?;
    store
        .rollback_snapshot(&snapshotId)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn run_hardware_benchmark() -> BenchmarkRecommendation {
    let spec = collect_hardware_spec();
    recommend_model(spec)
}

#[tauri::command]
fn evaluate_security_guard(command: String, state: State<'_, NodaHostState>) -> GuardDecision {
    state.guard.evaluate(&GuardAction::ShellCommand {
        command,
        elevated: false,
    })
}

#[tauri::command]
async fn get_slot_snapshot(
    profile: ResourceProfile,
    state: State<'_, NodaHostState>,
) -> Result<SlotStatusSnapshot, String> {
    let running = OllamaClient::new("http://127.0.0.1:11434")
        .status()
        .await
        .running_models;
    let mut mgr = state.slots.lock().expect("slots lock");
    mgr.set_profile(profile);
    let tel = collect_live_telemetry(running);
    Ok(mgr.snapshot(&tel))
}

#[tauri::command]
fn build_prompt_plan(
    prompt: String,
    #[allow(non_snake_case)] tokensPerSec: f32,
    #[allow(non_snake_case)] alwaysRunImmediately: bool,
) -> PromptPlan {
    core_build_plan(&prompt, tokensPerSec, alwaysRunImmediately)
}

#[tauri::command]
fn store_ephemeral_secret(
    #[allow(non_snake_case)] domainOrProcess: String,
    kind: SecretKind,
    #[allow(non_snake_case)] secretValue: String,
    state: State<'_, NodaHostState>,
) -> Result<VaultStoreResult, String> {
    let binding = if domainOrProcess.to_lowercase().ends_with(".exe") {
        TargetBinding::DesktopWindow {
            process_name: domainOrProcess,
            window_title_contains: String::new(),
        }
    } else {
        TargetBinding::WebDomain {
            domain: domainOrProcess,
        }
    };
    let meta = state
        .vault
        .store_ephemeral(secretValue, kind, binding, 180, "in_app", false)
        .map_err(|e| e.to_string())?;
    Ok(VaultStoreResult {
        handle: meta.handle,
        wiped_source: true,
    })
}

#[tauri::command]
fn trigger_kill_switch(app: tauri::AppHandle, state: State<'_, NodaHostState>) -> usize {
    state.agent_control.request_abort();
    let _ = app.global_shortcut().unregister_all();
    hide_cursor_overlay(&app);
    if let Some(hud_win) = app.get_webview_window("mini-hud") {
        let _ = hud_win.hide();
    }
    let wiped = state.vault.wipe_all();
    let _ = app.emit("noda://kill-switch", ());
    wiped
}

#[tauri::command]
fn export_local_backup(state: State<'_, NodaHostState>) -> Result<BackupExportResult, String> {
    let date = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let filename = format!("noda-backup-{}.json", date);
    let dest = state.paths.backups_dir.join(&filename);
    let bundle = export_user_backup(&state.paths, &dest).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&bundle).map_err(|e| e.to_string())?;
    Ok(BackupExportResult { filename, json })
}

#[tauri::command]
async fn check_noda_github_release() -> Result<GithubReleaseInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let client = reqwest::Client::builder()
        .user_agent("Noda-Desktop-Updater/0.4.0")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get("https://api.github.com/repos/colin515/Noda/releases/latest")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("GitHub Releases API returned HTTP {}", resp.status()));
    }
    let rel: GithubApiRelease = resp.json().await.map_err(|e| e.to_string())?;
    let latest_clean = rel.tag_name.trim_start_matches('v').to_string();
    let download_url = rel
        .assets
        .iter()
        .find(|a| a.name.to_lowercase().ends_with(".exe"))
        .map(|a| a.browser_download_url.clone())
        .unwrap_or_else(|| rel.html_url.clone());

    Ok(GithubReleaseInfo {
        update_available: latest_clean != current,
        current_version: current,
        latest_tag: rel.tag_name,
        download_url,
        release_url: rel.html_url,
    })
}

#[tauri::command]
async fn check_openclaw_compat_online(
    current_version: String,
    candidate_version: String,
) -> Result<OpenClawUpdateCheck, String> {
    let client = reqwest::Client::builder()
        .user_agent("Noda-Compat-Checker/0.4.0")
        .build()
        .map_err(|e| e.to_string())?;
    let manifest: CompatManifest = client
        .get("https://raw.githubusercontent.com/colin515/Noda/main/compat.json")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(evaluate_openclaw_update(
        &current_version,
        &candidate_version,
        &manifest,
    ))
}

#[tauri::command]
fn check_openclaw_compat(
    current_version: String,
    candidate_version: String,
    manifest: CompatManifest,
) -> OpenClawUpdateCheck {
    evaluate_openclaw_update(&current_version, &candidate_version, &manifest)
}

#[tauri::command]
fn restore_last_known_good(state: State<'_, NodaHostState>) -> Result<WatchdogState, String> {
    state
        .watchdog
        .restore_last_known_good()
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt().with_env_filter("info").init();

    let paths = NodaPaths::resolve(None, None);
    let _ = paths.ensure_dirs();
    let watchdog = WatchdogManager::new(
        &paths.user_data_dir,
        &paths.config_file,
        &paths.known_good_config_file,
    );
    let boot_health = watchdog.check_boot_health().unwrap_or_default();
    if !boot_health.safe_mode_active {
        let _ = watchdog.mark_healthy_boot();
    }

    try_launch_openclaw_gateway(&paths);

    let browser_profile = paths.user_data_dir.join("browser-profile");
    let browser = CdpBrowser::new(browser_profile, 9222, false);

    let host_state = NodaHostState {
        paths: paths.clone(),
        guard: SecurityGuard::new(),
        vault: Arc::new(EphemeralVault::new()),
        slots: Mutex::new(SmartSlotManager::new(
            ResourceProfile::Balanced,
            "qwen3.5:9b",
            "qwen3.5:4b",
        )),
        watchdog,
        browser: browser.clone(),
        agent_control: RunControl::default(),
        hud_state: Arc::new(Mutex::new(HudStateSnapshot::default())),
        active_run_seq: Arc::new(AtomicU64::new(0)),
        telegram_stop_flag: Arc::new(Mutex::new(None)),
        telegram_last_error: Arc::new(Mutex::new(None)),
    };

    tauri::Builder::default()
        .manage(host_state)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_or_recreate_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            // Make virtual-cursor overlay strictly click-through and non-focusable
            if let Some(cursor_win) = app.get_webview_window("virtual-cursor") {
                let _ = cursor_win.set_ignore_cursor_events(true);
                let _ = cursor_win.set_focusable(false);
            }

            // Build clean Windows System Tray icon so Noda can always be reopened cleanly
            let open_i = MenuItem::with_id(app, "open", "Open Noda", true, None::<&str>)?;
            let pause_i =
                MenuItem::with_id(app, "pause", "Pause / Resume Active Task", true, None::<&str>)?;
            let stop_i =
                MenuItem::with_id(app, "stop", "Stop Active Task (Kill-Switch)", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit Noda", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_i, &pause_i, &stop_i, &quit_i])?;

            let mut tray_builder = TrayIconBuilder::with_id("noda-tray")
                .tooltip("Noda — Local AI Desktop Agent")
                .menu(&menu)
                .on_menu_event(|app_h, event| match event.id().as_ref() {
                    "open" => show_or_recreate_main_window(app_h),
                    "pause" => {
                        let st = app_h.state::<NodaHostState>();
                        let paused = st.agent_control.toggle_pause();
                        let _ = app_h.emit("noda://pause-toggled", paused);
                    }
                    "stop" => {
                        let st = app_h.state::<NodaHostState>();
                        st.agent_control.request_abort();
                        let _ = app_h.global_shortcut().unregister_all();
                        hide_cursor_overlay(app_h);
                        if let Some(hud_win) = app_h.get_webview_window("mini-hud") {
                            let _ = hud_win.hide();
                        }
                    }
                    "quit" => {
                        let _ = app_h.global_shortcut().unregister_all();
                        app_h.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_or_recreate_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _ = tray_builder.build(app);

            // Auto-start Telegram poller if previously configured
            if let Some(saved_tg) = telegram::load_saved_config(&paths.user_data_dir) {
                let st = app.state::<NodaHostState>();
                spawn_telegram_poller(
                    app.handle().clone(),
                    saved_tg,
                    st.paths.user_data_dir.clone(),
                    st.browser.clone(),
                    st.guard.clone(),
                    st.vault.clone(),
                    st.agent_control.clone(),
                    st.telegram_stop_flag.clone(),
                    st.telegram_last_error.clone(),
                );
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Fix "After opening the app once it won't open again":
            // Closing the main window exits cleanly instead of leaving invisible overlay windows alive!
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    let app_h = window.app_handle();
                    let _ = app_h.global_shortcut().unregister_all();
                    hide_cursor_overlay(app_h);
                    if let Some(hud_win) = app_h.get_webview_window("mini-hud") {
                        let _ = hud_win.hide();
                    }
                    app_h.exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_runtime_status,
            start_local_services,
            pull_ollama_model,
            execute_agent_prompt,
            send_agent_steering,
            answer_agent_question,
            get_hud_state,
            focus_main_window,
            save_app_settings,
            load_app_settings,
            telegram_get_status,
            telegram_start_auto_connect,
            telegram_complete_auto_connect,
            telegram_connect_manual,
            telegram_test_message,
            telegram_disconnect,
            toggle_pause_active_run,
            rollback_file_snapshot,
            run_hardware_benchmark,
            evaluate_security_guard,
            get_slot_snapshot,
            build_prompt_plan,
            store_ephemeral_secret,
            trigger_kill_switch,
            export_local_backup,
            check_noda_github_release,
            check_openclaw_compat_online,
            check_openclaw_compat,
            restore_last_known_good,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Noda desktop application");
}
