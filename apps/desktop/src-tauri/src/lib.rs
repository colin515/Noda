use noda_core::benchmark::{recommend_model, BenchmarkRecommendation};
use noda_core::guard::{GuardAction, GuardDecision, SecurityGuard};
use noda_core::pipeline::{build_prompt_plan as core_build_plan, PromptPlan};
use noda_core::slots::{ResourceProfile, SlotStatusSnapshot, SmartSlotManager};
use noda_core::storage::{export_user_backup, NodaPaths};
use noda_core::updater::{evaluate_openclaw_update, CompatManifest, OpenClawUpdateCheck};
use noda_core::vault::{EphemeralVault, SecretKind, TargetBinding};
use noda_core::watchdog::{WatchdogManager, WatchdogState};
use noda_win32::telemetry::{collect_hardware_spec, collect_live_telemetry};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{Emitter, Manager, State};

pub struct NodaHostState {
    pub paths: NodaPaths,
    pub guard: SecurityGuard,
    pub vault: EphemeralVault,
    pub slots: Mutex<SmartSlotManager>,
    pub watchdog: WatchdogManager,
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
fn get_slot_snapshot(
    profile: ResourceProfile,
    state: State<'_, NodaHostState>,
) -> SlotStatusSnapshot {
    let mut mgr = state.slots.lock().expect("slots lock");
    mgr.set_profile(profile);
    let tel = collect_live_telemetry(vec![]);
    mgr.snapshot(&tel)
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
    // Immediately wipe all active ephemeral RAM credentials and notify Mini-HUD & Main windows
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

    let host_state = NodaHostState {
        paths,
        guard: SecurityGuard::new(),
        vault: EphemeralVault::new(),
        slots: Mutex::new(SmartSlotManager::new(
            ResourceProfile::Balanced,
            "qwen3.5:9b",
            "qwen3.5:4b",
        )),
        watchdog,
    };

    tauri::Builder::default()
        .manage(host_state)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_focus();
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            run_hardware_benchmark,
            evaluate_security_guard,
            get_slot_snapshot,
            build_prompt_plan,
            store_ephemeral_secret,
            trigger_kill_switch,
            export_local_backup,
            check_openclaw_compat,
            restore_last_known_good,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Noda desktop application");
}
