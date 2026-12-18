use noda_core::agent::{
    execute_agent_turn, AgentRunRequest, AgentRunResult, AgentRuntimeContext, RunControl,
};
use noda_core::benchmark::{recommend_model, BenchmarkRecommendation};
use noda_core::browser::CdpBrowser;
use noda_core::guard::{GuardAction, GuardDecision, SecurityGuard};
use noda_core::ollama::{OllamaClient, OllamaStatus};
use noda_core::pipeline::{build_prompt_plan as core_build_plan, PromptPlan};
use noda_core::replay::ReplayStore;
use noda_core::slots::{ResourceProfile, SlotStatusSnapshot, SmartSlotManager};
use noda_core::storage::{export_user_backup, NodaPaths};
use noda_core::updater::{evaluate_openclaw_update, CompatManifest, OpenClawUpdateCheck};
use noda_core::vault::{EphemeralVault, SecretKind, TargetBinding};
use noda_core::watchdog::{WatchdogManager, WatchdogState};
use noda_win32::telemetry::{collect_hardware_spec, collect_live_telemetry};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Emitter, Manager, State};

pub struct NodaHostState {
    pub paths: NodaPaths,
    pub guard: SecurityGuard,
    pub vault: Arc<EphemeralVault>,
    pub slots: Mutex<SmartSlotManager>,
    pub watchdog: WatchdogManager,
    pub browser: CdpBrowser,
    pub agent_control: RunControl,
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
    let browser_executable = CdpBrowser::find_browser_executable()
        .map(|p| p.to_string_lossy().to_string());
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
    app: tauri::AppHandle,
    state: State<'_, NodaHostState>,
) -> Result<AgentRunResult, String> {
    // Auto-start Ollama if installed locally and currently asleep
    let client = OllamaClient::new(&request.ollama_base_url);
    if !client.status().await.reachable {
        try_launch_local_ollama();
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }

    let ctx = AgentRuntimeContext {
        user_data_dir: state.paths.user_data_dir.clone(),
        browser: state.browser.clone(),
        guard: state.guard.clone(),
        vault: state.vault.clone(),
        control: state.agent_control.clone(),
    };

    let result = execute_agent_turn(&ctx, request, |trace| {
        let _ = app.emit("noda://agent-trace", &trace);
    })
    .await;

    Ok(result)
}

#[tauri::command]
fn toggle_pause_active_run(state: State<'_, NodaHostState>) -> bool {
    state.agent_control.toggle_pause()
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
        .user_agent("Noda-Desktop-Updater/0.2.0")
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
        .user_agent("Noda-Compat-Checker/0.2.0")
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

    // Proactively ensure OpenClaw Gateway is launched in background if installed
    try_launch_openclaw_gateway(&paths);

    let browser_profile = paths.user_data_dir.join("browser-profile");
    let browser = CdpBrowser::new(browser_profile, 9222, false);

    let host_state = NodaHostState {
        paths,
        guard: SecurityGuard::new(),
        vault: Arc::new(EphemeralVault::new()),
        slots: Mutex::new(SmartSlotManager::new(
            ResourceProfile::Balanced,
            "qwen3.5:9b",
            "qwen3.5:4b",
        )),
        watchdog,
        browser,
        agent_control: RunControl::default(),
    };

    tauri::Builder::default()
        .manage(host_state)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_focus();
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_runtime_status,
            start_local_services,
            pull_ollama_model,
            execute_agent_prompt,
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
