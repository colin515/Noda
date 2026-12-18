//! Watchdog & Safe Mode Recovery.
//!
//! Tracks consecutive crashes / GPU resets / corrupted configs. After 2 crashes in a short
//! window (or unreadable settings JSON), launches Noda into Safe Mode (automations & PC
//! tools paused) with 1-click "Restore Last Known-Good Config".

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchdogState {
    pub consecutive_crashes: u32,
    pub last_crash_at: Option<DateTime<Utc>>,
    pub last_crash_reason: Option<String>,
    pub safe_mode_active: bool,
    pub automations_paused: bool,
    pub pc_actions_paused: bool,
}

impl Default for WatchdogState {
    fn default() -> Self {
        Self {
            consecutive_crashes: 0,
            last_crash_at: None,
            last_crash_reason: None,
            safe_mode_active: false,
            automations_paused: false,
            pc_actions_paused: false,
        }
    }
}

pub struct WatchdogManager {
    state_file: PathBuf,
    config_file: PathBuf,
    known_good_file: PathBuf,
    crash_threshold: u32,
}

impl WatchdogManager {
    pub fn new(
        user_data_dir: impl AsRef<Path>,
        config_file: impl AsRef<Path>,
        known_good_file: impl AsRef<Path>,
    ) -> Self {
        Self {
            state_file: user_data_dir.as_ref().join("watchdog-state.json"),
            config_file: config_file.as_ref().to_path_buf(),
            known_good_file: known_good_file.as_ref().to_path_buf(),
            crash_threshold: 2,
        }
    }

    pub fn load_state(&self) -> WatchdogState {
        if let Ok(raw) = fs::read_to_string(&self.state_file) {
            if let Ok(s) = serde_json::from_str::<WatchdogState>(&raw) {
                return s;
            }
        }
        WatchdogState::default()
    }

    fn save_state(&self, state: &WatchdogState) -> anyhow::Result<()> {
        if let Some(parent) = self.state_file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&self.state_file, serde_json::to_string_pretty(state)?)?;
        Ok(())
    }

    /// Record an unexpected process crash or GPU driver reset. Enters Safe Mode once threshold is reached.
    pub fn record_crash(&self, reason: impl Into<String>) -> anyhow::Result<WatchdogState> {
        let mut state = self.load_state();
        let now = Utc::now();
        let within_window = state
            .last_crash_at
            .map(|t| now - t <= Duration::minutes(10))
            .unwrap_or(false);

        state.consecutive_crashes = if within_window {
            state.consecutive_crashes.saturating_add(1)
        } else {
            1
        };
        state.last_crash_at = Some(now);
        state.last_crash_reason = Some(reason.into());

        if state.consecutive_crashes >= self.crash_threshold {
            state.safe_mode_active = true;
            state.automations_paused = true;
            state.pc_actions_paused = true;
        }
        self.save_state(&state)?;
        Ok(state)
    }

    /// Verify config integrity on boot; enters Safe Mode automatically if `settings.json` is corrupted.
    pub fn check_boot_health(&self) -> anyhow::Result<WatchdogState> {
        let mut state = self.load_state();
        if self.config_file.exists() {
            let raw = fs::read_to_string(&self.config_file).unwrap_or_default();
            if serde_json::from_str::<serde_json::Value>(&raw).is_err() {
                state.safe_mode_active = true;
                state.automations_paused = true;
                state.pc_actions_paused = true;
                state.last_crash_reason = Some("Corrupted settings.json detected on startup".into());
                self.save_state(&state)?;
            }
        }
        Ok(state)
    }

    /// Snapshot current valid settings as Last Known-Good Config and clear crash counter.
    pub fn mark_healthy_boot(&self) -> anyhow::Result<WatchdogState> {
        if self.config_file.exists() {
            let raw = fs::read_to_string(&self.config_file)?;
            if serde_json::from_str::<serde_json::Value>(&raw).is_ok() {
                fs::copy(&self.config_file, &self.known_good_file)?;
            }
        }
        let clean = WatchdogState::default();
        self.save_state(&clean)?;
        Ok(clean)
    }

    /// 1-click "Restore Last Known-Good Config" and exit Safe Mode.
    pub fn restore_last_known_good(&self) -> anyhow::Result<WatchdogState> {
        if self.known_good_file.exists() {
            fs::copy(&self.known_good_file, &self.config_file)?;
        } else {
            fs::write(&self.config_file, "{}\n")?;
        }
        let clean = WatchdogState::default();
        self.save_state(&clean)?;
        Ok(clean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn enters_safe_mode_after_consecutive_crashes_and_restores_known_good_config() {
        let dir = tempdir().unwrap();
        let cfg = dir.path().join("settings.json");
        let lkg = dir.path().join("settings.last-known-good.json");
        fs::write(&cfg, r#"{"profile":"balanced","model":"qwen3.5:9b"}"#).unwrap();

        let wd = WatchdogManager::new(dir.path(), &cfg, &lkg);
        wd.mark_healthy_boot().unwrap();
        assert!(lkg.exists());

        // Simulate 2 crashes
        let s1 = wd.record_crash("GPU TDR reset").unwrap();
        assert!(!s1.safe_mode_active);
        let s2 = wd.record_crash("Gateway OOM").unwrap();
        assert!(s2.safe_mode_active);
        assert!(s2.automations_paused);
        assert!(s2.pc_actions_paused);

        // Corrupt settings.json, then restore
        fs::write(&cfg, "{corrupted json!!!").unwrap();
        let restored = wd.restore_last_known_good().unwrap();
        assert!(!restored.safe_mode_active);
        assert!(fs::read_to_string(&cfg).unwrap().contains("qwen3.5:9b"));
    }
}
