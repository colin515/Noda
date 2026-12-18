//! Anti-Give-Up Adaptive Recovery Loop & Session-Scoped On-Demand Manual Learning.
//!
//! Ensures compact local models (8B–9B) never quit after a single failure (3–5 adaptive
//! attempts per step with strategy diversity + Tool-Loop Detection), and lets Noda learn
//! unfamiliar apps/CLIs from official docs scoped strictly to the current chat session.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryStrategy {
    InitialAttempt,
    InspectErrorAndAdjustArgs,
    CaptureVisualScreenshotAndRetry,
    SwitchToAlternativeToolOrCli,
    ConsultOfficialManualForSession,
    ExhaustedEscalateToUser,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryAttempt {
    pub attempt_number: u8,
    pub tool_name: String,
    pub action_signature: String,
    pub error_summary: String,
    pub next_strategy: RecoveryStrategy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryDecision {
    pub should_retry: bool,
    pub attempt_number: u8,
    pub max_attempts: u8,
    pub loop_detected: bool,
    pub strategy: RecoveryStrategy,
    pub guidance: String,
}

pub struct StepRecoveryController {
    max_attempts: u8,
    attempts: Vec<RecoveryAttempt>,
    seen_signatures: HashSet<String>,
}

impl StepRecoveryController {
    pub fn new(max_attempts: u8) -> Self {
        Self {
            max_attempts: max_attempts.clamp(3, 5),
            attempts: Vec::new(),
            seen_signatures: HashSet::new(),
        }
    }

    /// Compute a canonical hash of `(tool_name, args)` to detect identical repeating loops.
    pub fn action_signature(tool_name: &str, normalized_args: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(tool_name.trim().to_lowercase().as_bytes());
        hasher.update(b"::");
        hasher.update(normalized_args.trim().as_bytes());
        hex::encode(hasher.finalize())
    }

    /// Record a failed step attempt and decide the next adaptive recovery strategy.
    pub fn record_failure(
        &mut self,
        tool_name: &str,
        normalized_args: &str,
        error_summary: &str,
    ) -> RecoveryDecision {
        let sig = Self::action_signature(tool_name, normalized_args);
        let loop_detected = !self.seen_signatures.insert(sig.clone());
        let attempt_num = (self.attempts.len() as u8).saturating_add(1);

        let strategy = if attempt_num >= self.max_attempts {
            RecoveryStrategy::ExhaustedEscalateToUser
        } else if loop_detected {
            // Immediately break identical tool loops by switching mechanism or consulting docs
            if attempt_num <= 2 {
                RecoveryStrategy::SwitchToAlternativeToolOrCli
            } else {
                RecoveryStrategy::ConsultOfficialManualForSession
            }
        } else {
            match attempt_num {
                1 => RecoveryStrategy::InspectErrorAndAdjustArgs,
                2 => RecoveryStrategy::CaptureVisualScreenshotAndRetry,
                3 => RecoveryStrategy::SwitchToAlternativeToolOrCli,
                _ => RecoveryStrategy::ConsultOfficialManualForSession,
            }
        };

        let should_retry = strategy != RecoveryStrategy::ExhaustedEscalateToUser;
        let guidance = match strategy {
            RecoveryStrategy::InspectErrorAndAdjustArgs => format!(
                "Attempt {}/{}: Analyze error '{}' and adjust arguments/selectors without repeating the exact call.",
                attempt_num, self.max_attempts, error_summary
            ),
            RecoveryStrategy::CaptureVisualScreenshotAndRetry => format!(
                "Attempt {}/{}: Capture current window state/screenshot to verify UI elements before retrying.",
                attempt_num, self.max_attempts
            ),
            RecoveryStrategy::SwitchToAlternativeToolOrCli => format!(
                "Attempt {}/{}: Previous approach {} — switch to an alternative tool (e.g., CLI/PowerShell/MCP instead of UI click, or UIA instead of coordinates).",
                attempt_num,
                self.max_attempts,
                if loop_detected { "repeated an identical broken call (loop detected)" } else { "failed" }
            ),
            RecoveryStrategy::ConsultOfficialManualForSession => format!(
                "Attempt {}/{}: Search official documentation for '{}' via Safe Browsing and load session-scoped manual notes.",
                attempt_num, self.max_attempts, tool_name
            ),
            RecoveryStrategy::ExhaustedEscalateToUser => format!(
                "Exhausted all {} adaptive attempts. Report root cause '{}' clearly to the user with captured trace.",
                self.max_attempts, error_summary
            ),
            RecoveryStrategy::InitialAttempt => String::new(),
        };

        self.attempts.push(RecoveryAttempt {
            attempt_number: attempt_num,
            tool_name: tool_name.to_string(),
            action_signature: sig,
            error_summary: error_summary.to_string(),
            next_strategy: strategy.clone(),
        });

        RecoveryDecision {
            should_retry,
            attempt_number: attempt_num,
            max_attempts: self.max_attempts,
            loop_detected,
            strategy,
            guidance,
        }
    }

    pub fn history(&self) -> &[RecoveryAttempt] {
        &self.attempts
    }
}

/// On-Demand Manual Learning cache strictly scoped to a single chat session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearnedManualNote {
    pub app_or_tool: String,
    pub official_source_url: String,
    pub extracted_usage: String,
}

#[derive(Default)]
pub struct SessionManualCache {
    by_chat: HashMap<String, Vec<LearnedManualNote>>,
}

impl SessionManualCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_for_session(&mut self, chat_id: &str, note: LearnedManualNote) {
        self.by_chat
            .entry(chat_id.to_string())
            .or_default()
            .push(note);
    }

    pub fn get_for_session(&self, chat_id: &str) -> &[LearnedManualNote] {
        self.by_chat
            .get(chat_id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn clear_session(&mut self, chat_id: &str) {
        self.by_chat.remove(chat_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_adaptively_and_breaks_duplicate_tool_loops() {
        let mut ctrl = StepRecoveryController::new(4);

        let d1 = ctrl.record_failure("desktop_uia", "click #btn-save", "Element not found");
        assert!(d1.should_retry);
        assert!(!d1.loop_detected);
        assert_eq!(d1.strategy, RecoveryStrategy::InspectErrorAndAdjustArgs);

        // Same broken call -> tool-loop detection kicks in immediately
        let d2 = ctrl.record_failure("desktop_uia", "click #btn-save", "Element not found");
        assert!(d2.should_retry);
        assert!(d2.loop_detected);
        assert_eq!(d2.strategy, RecoveryStrategy::SwitchToAlternativeToolOrCli);

        let d3 = ctrl.record_failure("shell", "blender --help", "Unknown flag");
        assert!(d3.should_retry);
        assert_eq!(d3.strategy, RecoveryStrategy::SwitchToAlternativeToolOrCli);

        let d4 = ctrl.record_failure("shell", "blender --render", "Still failed");
        assert!(!d4.should_retry);
        assert_eq!(d4.strategy, RecoveryStrategy::ExhaustedEscalateToUser);
    }

    #[test]
    fn manual_learning_stays_strictly_scoped_to_chat_session() {
        let mut cache = SessionManualCache::new();
        cache.add_for_session(
            "chat-1",
            LearnedManualNote {
                app_or_tool: "blender".into(),
                official_source_url: "https://docs.blender.org/manual/en/latest/".into(),
                extracted_usage: "Use `blender -b file.blend -f 1` for headless render.".into(),
            },
        );
        assert_eq!(cache.get_for_session("chat-1").len(), 1);
        assert!(cache.get_for_session("chat-2").is_empty());
        cache.clear_session("chat-1");
        assert!(cache.get_for_session("chat-1").is_empty());
    }
}
