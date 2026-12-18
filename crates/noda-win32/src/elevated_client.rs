//! IPC protocol contract between Noda Host Core and the Elevated Windows Worker
//! (`\\.\pipe\NodaElevatedWorker`).

use noda_core::guard::{GuardAction, GuardDecision, SecurityGuard};
use serde::{Deserialize, Serialize};

pub const ELEVATED_PIPE_NAME: &str = r"\\.\pipe\NodaElevatedWorker";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElevatedExecRequest {
    pub request_id: String,
    pub session_token: String,
    pub command: String,
    pub working_dir: Option<String>,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElevatedExecResponse {
    pub request_id: String,
    pub allowed: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub guard_decision: GuardDecision,
}

/// Pre-flight check executed on the client side before even touching the Named Pipe.
pub fn preflight_validate_elevated_request(req: &ElevatedExecRequest) -> GuardDecision {
    SecurityGuard::new().evaluate(&GuardAction::ShellCommand {
        command: req.command.clone(),
        elevated: true,
    })
}
