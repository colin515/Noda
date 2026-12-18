//! Smart Hardware & Multi-Agent Resource Guard ("Smart Slot System").
//!
//! Monitors GPU VRAM, system RAM, active Ollama models, heavy foreground applications, and user
//! idle state to guarantee parallel sub-agents never freeze or OOM the user's PC.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceProfile {
    /// Maximum headroom for Blender, Roblox Studio, games, heavy Chrome tabs (1 lightweight slot).
    HeavyApps3d,
    /// Everyday multitasking default.
    Balanced,
    /// Maximum GPU/RAM allocation for parallel sub-agents while user is away.
    AgentMaxAfk,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilePolicy {
    pub profile: ResourceProfile,
    pub protected_vram_ratio: f32,
    pub min_protected_vram_mb: u64,
    pub protected_ram_mb: u64,
    pub max_slots_cap: u32,
    pub ollama_num_parallel: u32,
    pub ollama_max_loaded_models: u32,
    pub ollama_keep_alive: String,
    pub kv_cache_per_slot_mb: u64,
    pub ram_per_slot_mb: u64,
}

impl ResourceProfile {
    pub fn policy(self) -> ProfilePolicy {
        match self {
            ResourceProfile::HeavyApps3d => ProfilePolicy {
                profile: self,
                protected_vram_ratio: 0.40,
                min_protected_vram_mb: 3072,
                protected_ram_mb: 6144,
                max_slots_cap: 1,
                ollama_num_parallel: 1,
                ollama_max_loaded_models: 1,
                ollama_keep_alive: "60s".into(),
                kv_cache_per_slot_mb: 384,
                ram_per_slot_mb: 512,
            },
            ResourceProfile::Balanced => ProfilePolicy {
                profile: self,
                protected_vram_ratio: 0.25,
                min_protected_vram_mb: 2048,
                protected_ram_mb: 4096,
                max_slots_cap: 3,
                ollama_num_parallel: 3,
                ollama_max_loaded_models: 1,
                ollama_keep_alive: "5m".into(),
                kv_cache_per_slot_mb: 450,
                ram_per_slot_mb: 640,
            },
            ResourceProfile::AgentMaxAfk => ProfilePolicy {
                profile: self,
                protected_vram_ratio: 0.12,
                min_protected_vram_mb: 1024,
                protected_ram_mb: 2048,
                max_slots_cap: 6,
                ollama_num_parallel: 6,
                ollama_max_loaded_models: 2,
                ollama_keep_alive: "15m".into(),
                kv_cache_per_slot_mb: 450,
                ram_per_slot_mb: 640,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareTelemetry {
    pub gpu_name: String,
    pub total_vram_mb: u64,
    pub free_vram_mb: u64,
    pub total_ram_mb: u64,
    pub free_ram_mb: u64,
    pub loaded_ollama_models: Vec<String>,
    pub heavy_apps_running: Vec<String>,
    pub user_idle_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlotLease {
    pub slot_id: String,
    pub chat_id: String,
    pub agent_label: String,
    pub model: String,
    pub started_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueuedTask {
    pub task_id: String,
    pub chat_id: String,
    pub prompt: String,
    pub preferred_model: String,
    pub run_when_afk: bool,
    pub enqueued_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlotStatusSnapshot {
    pub profile: ResourceProfile,
    pub active_slots: u32,
    pub max_safe_slots: u32,
    pub queued_count: usize,
    pub afk_queued_count: usize,
    pub active_leases: Vec<SlotLease>,
    pub should_unload_idle_models: bool,
    pub ollama_env_config: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum SlotAdmission {
    Granted {
        slot_id: String,
        model: String,
        reused_loaded_weights: bool,
    },
    Blocked {
        reason: String,
        can_queue: bool,
        fallback_model_suggestion: Option<String>,
        active_slots: u32,
        max_safe_slots: u32,
    },
}

pub struct SmartSlotManager {
    profile: ResourceProfile,
    primary_model: String,
    fallback_model: String,
    afk_idle_threshold_secs: u64,
    active_leases: HashMap<String, SlotLease>,
    immediate_queue: VecDeque<QueuedTask>,
    afk_queue: VecDeque<QueuedTask>,
}

impl SmartSlotManager {
    pub fn new(
        profile: ResourceProfile,
        primary_model: impl Into<String>,
        fallback_model: impl Into<String>,
    ) -> Self {
        Self {
            profile,
            primary_model: primary_model.into(),
            fallback_model: fallback_model.into(),
            afk_idle_threshold_secs: 300,
            active_leases: HashMap::new(),
            immediate_queue: VecDeque::new(),
            afk_queue: VecDeque::new(),
        }
    }

    pub fn set_profile(&mut self, profile: ResourceProfile) {
        self.profile = profile;
    }

    pub fn profile(&self) -> ResourceProfile {
        self.profile
    }

    /// Compute the maximum safe concurrent agent slots given live hardware telemetry.
    pub fn compute_max_safe_slots(&self, telemetry: &HardwareTelemetry) -> u32 {
        let policy = self.profile.policy();
        let protected_vram = ((telemetry.total_vram_mb as f32) * policy.protected_vram_ratio)
            .round() as u64;
        let protected_vram = protected_vram.max(policy.min_protected_vram_mb);

        // If heavy 3D apps are open under Balanced mode, tighten safety margin automatically.
        let effective_cap = if !telemetry.heavy_apps_running.is_empty()
            && self.profile == ResourceProfile::Balanced
        {
            policy.max_slots_cap.min(1)
        } else {
            policy.max_slots_cap
        };

        let active = self.active_leases.len() as u32;
        let vram_headroom = telemetry.free_vram_mb.saturating_sub(protected_vram);
        let ram_headroom = telemetry.free_ram_mb.saturating_sub(policy.protected_ram_mb);

        let additional_vram_slots = (vram_headroom / policy.kv_cache_per_slot_mb.max(1)) as u32;
        let additional_ram_slots = (ram_headroom / policy.ram_per_slot_mb.max(1)) as u32;
        let additional = additional_vram_slots.min(additional_ram_slots);

        let total_safe = active.saturating_add(additional);
        total_safe.min(effective_cap)
    }

    /// Request a concurrent execution slot. Enforces Ollama single-weight sharing whenever possible.
    pub fn request_slot(
        &mut self,
        chat_id: impl Into<String>,
        agent_label: impl Into<String>,
        requested_model: Option<&str>,
        telemetry: &HardwareTelemetry,
    ) -> SlotAdmission {
        let active = self.active_leases.len() as u32;
        let max_safe = self.compute_max_safe_slots(telemetry);
        let chosen_model = requested_model
            .map(|s| s.to_string())
            .unwrap_or_else(|| self.primary_model.clone());

        if active >= max_safe {
            let policy = self.profile.policy();
            let can_fallback = chosen_model != self.fallback_model
                && telemetry.free_ram_mb > policy.protected_ram_mb + 2048;

            let reason = if !telemetry.heavy_apps_running.is_empty() {
                format!(
                    "Slot limit reached ({active}/{max_safe}) while heavy app(s) [{}] are open. Protected VRAM/RAM buffer preserved.",
                    telemetry.heavy_apps_running.join(", ")
                )
            } else {
                format!(
                    "Slot limit reached ({active}/{max_safe}). Free VRAM: {} MB, Free RAM: {} MB — starting another agent would breach the {:?} safety buffer.",
                    telemetry.free_vram_mb, telemetry.free_ram_mb, self.profile
                )
            };

            return SlotAdmission::Blocked {
                reason,
                can_queue: true,
                fallback_model_suggestion: if can_fallback {
                    Some(self.fallback_model.clone())
                } else {
                    None
                },
                active_slots: active,
                max_safe_slots: max_safe,
            };
        }

        let reused_loaded_weights = telemetry
            .loaded_ollama_models
            .iter()
            .any(|m| m.eq_ignore_ascii_case(&chosen_model));

        let slot_id = format!("slot_{}", Uuid::new_v4().simple());
        self.active_leases.insert(
            slot_id.clone(),
            SlotLease {
                slot_id: slot_id.clone(),
                chat_id: chat_id.into(),
                agent_label: agent_label.into(),
                model: chosen_model.clone(),
                started_at: Utc::now(),
            },
        );

        SlotAdmission::Granted {
            slot_id,
            model: chosen_model,
            reused_loaded_weights,
        }
    }

    pub fn release_slot(&mut self, slot_id: &str) -> bool {
        self.active_leases.remove(slot_id).is_some()
    }

    pub fn enqueue_task(
        &mut self,
        chat_id: impl Into<String>,
        prompt: impl Into<String>,
        preferred_model: Option<&str>,
        run_when_afk: bool,
    ) -> QueuedTask {
        let task = QueuedTask {
            task_id: format!("task_{}", Uuid::new_v4().simple()),
            chat_id: chat_id.into(),
            prompt: prompt.into(),
            preferred_model: preferred_model
                .map(|s| s.to_string())
                .unwrap_or_else(|| self.primary_model.clone()),
            run_when_afk,
            enqueued_at: Utc::now(),
        };
        if run_when_afk {
            self.afk_queue.push_back(task.clone());
        } else {
            self.immediate_queue.push_back(task.clone());
        }
        task
    }

    /// Pop the next ready queued task when a slot is available (or AFK threshold is met).
    pub fn pop_next_runnable_task(&mut self, telemetry: &HardwareTelemetry) -> Option<QueuedTask> {
        let max_safe = self.compute_max_safe_slots(telemetry);
        if (self.active_leases.len() as u32) >= max_safe {
            return None;
        }
        if let Some(task) = self.immediate_queue.pop_front() {
            return Some(task);
        }
        let is_afk = telemetry.user_idle_seconds >= self.afk_idle_threshold_secs
            || self.profile == ResourceProfile::AgentMaxAfk;
        if is_afk && telemetry.heavy_apps_running.is_empty() {
            return self.afk_queue.pop_front();
        }
        None
    }

    /// Returns whether Noda should ask Ollama to unload idle models immediately (`keep_alive: 0`).
    pub fn should_unload_idle_models(&self, telemetry: &HardwareTelemetry) -> bool {
        if !self.active_leases.is_empty() || telemetry.loaded_ollama_models.is_empty() {
            return false;
        }
        let policy = self.profile.policy();
        let protected_vram = ((telemetry.total_vram_mb as f32) * policy.protected_vram_ratio)
            .round() as u64;
        !telemetry.heavy_apps_running.is_empty() && telemetry.free_vram_mb < protected_vram
    }

    pub fn snapshot(&self, telemetry: &HardwareTelemetry) -> SlotStatusSnapshot {
        let policy = self.profile.policy();
        let mut env = HashMap::new();
        env.insert(
            "OLLAMA_NUM_PARALLEL".into(),
            policy.ollama_num_parallel.to_string(),
        );
        env.insert(
            "OLLAMA_MAX_LOADED_MODELS".into(),
            policy.ollama_max_loaded_models.to_string(),
        );
        env.insert("OLLAMA_FLASH_ATTENTION".into(), "1".into());
        env.insert("OLLAMA_KV_CACHE_TYPE".into(), "q8_0".into());
        env.insert("OLLAMA_KEEP_ALIVE".into(), policy.ollama_keep_alive.clone());

        SlotStatusSnapshot {
            profile: self.profile,
            active_slots: self.active_leases.len() as u32,
            max_safe_slots: self.compute_max_safe_slots(telemetry),
            queued_count: self.immediate_queue.len(),
            afk_queued_count: self.afk_queue.len(),
            active_leases: self.active_leases.values().cloned().collect(),
            should_unload_idle_models: self.should_unload_idle_models(telemetry),
            ollama_env_config: env,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_8gb_telemetry() -> HardwareTelemetry {
        HardwareTelemetry {
            gpu_name: "NVIDIA GeForce RTX 4060".into(),
            total_vram_mb: 8192,
            free_vram_mb: 3500, // after primary 9B Q4_K_M weights loaded
            total_ram_mb: 16384,
            free_ram_mb: 8192,
            loaded_ollama_models: vec!["qwen3.5:9b".into()],
            heavy_apps_running: vec![],
            user_idle_seconds: 10,
        }
    }

    #[test]
    fn grants_shared_weight_slots_up_to_safe_threshold_then_blocks() {
        let mut mgr = SmartSlotManager::new(
            ResourceProfile::Balanced,
            "qwen3.5:9b",
            "qwen3.5:4b",
        );
        let t = sample_8gb_telemetry();
        assert_eq!(mgr.compute_max_safe_slots(&t), 3);

        let a1 = mgr.request_slot("chat-1", "Main", None, &t);
        assert!(matches!(
            a1,
            SlotAdmission::Granted {
                reused_loaded_weights: true,
                ..
            }
        ));

        let _ = mgr.request_slot("chat-2", "Research Dot", None, &t);
        let _ = mgr.request_slot("chat-3", "Code Dot", None, &t);

        let a4 = mgr.request_slot("chat-4", "Overflow Dot", None, &t);
        assert!(matches!(
            a4,
            SlotAdmission::Blocked {
                can_queue: true,
                fallback_model_suggestion: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn heavy_3d_app_limits_slots_and_triggers_idle_unload() {
        let mut mgr = SmartSlotManager::new(
            ResourceProfile::HeavyApps3d,
            "qwen3.5:9b",
            "qwen3.5:4b",
        );
        let mut t = sample_8gb_telemetry();
        t.heavy_apps_running = vec!["blender.exe".into()];
        t.free_vram_mb = 2200; // below 40% of 8192 (3277 MB)

        assert!(mgr.should_unload_idle_models(&t));
        let blocked = mgr.request_slot("chat-1", "Main", None, &t);
        assert!(matches!(blocked, SlotAdmission::Blocked { .. }));
    }

    #[test]
    fn afk_queue_dispatches_only_when_idle_and_headroom_available() {
        let mut mgr = SmartSlotManager::new(
            ResourceProfile::Balanced,
            "qwen3.5:9b",
            "qwen3.5:4b",
        );
        mgr.enqueue_task("chat-afk", "Refactor workspace overnight", None, true);

        let mut t = sample_8gb_telemetry();
        t.user_idle_seconds = 30;
        assert!(mgr.pop_next_runnable_task(&t).is_none());

        t.user_idle_seconds = 600;
        let popped = mgr.pop_next_runnable_task(&t);
        assert!(popped.is_some());
        assert_eq!(popped.unwrap().chat_id, "chat-afk");
    }
}
