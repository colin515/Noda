//! Noda Elevated Execution Worker (`noda-elevated-worker.exe`).
//!
//! Registered during 1-click installation via an elevated Windows Scheduled Task
//! (Highest Privileges) so legitimate admin actions never stall on Windows UAC Secure Desktop.
//!
//! SECURITY INVARIANT: Independently verifies both the per-session token AND the compiled
//! `noda_core::guard::SecurityGuard` policy before spawning any child process.

use noda_core::guard::{GuardAction, GuardDecision, GuardRuleCategory, SecurityGuard};
use noda_win32::elevated_client::{ElevatedExecRequest, ElevatedExecResponse};
use std::process::Command;

pub fn handle_elevated_request(
    expected_token: &str,
    req: &ElevatedExecRequest,
) -> ElevatedExecResponse {
    // 1. Constant-time-style length + byte check on per-session IPC token
    let token_ok = !expected_token.is_empty()
        && req.session_token.len() == expected_token.len()
        && req
            .session_token
            .bytes()
            .zip(expected_token.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0;

    if !token_ok {
        return ElevatedExecResponse {
            request_id: req.request_id.clone(),
            allowed: false,
            exit_code: None,
            stdout: String::new(),
            stderr: "Unauthorized elevated worker IPC token.".into(),
            guard_decision: GuardDecision::block(
                GuardRuleCategory::VaultExfiltration,
                "ELEVATED_INVALID_TOKEN",
                "Rejected elevated execution request with invalid session token.",
            ),
        };
    }

    // 2. Independent Hard Security Guard re-evaluation (cannot be bypassed even if host is compromised)
    let guard = SecurityGuard::new();
    let decision = guard.evaluate(&GuardAction::ShellCommand {
        command: req.command.clone(),
        elevated: true,
    });

    if !decision.is_allowed() {
        return ElevatedExecResponse {
            request_id: req.request_id.clone(),
            allowed: false,
            exit_code: None,
            stdout: String::new(),
            stderr: decision
                .reason
                .clone()
                .unwrap_or_else(|| "Blocked by Hard Security Guard.".into()),
            guard_decision: decision,
        };
    }

    // 3. Execute via platform shell
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-Command", &req.command]);
        c
    };

    #[cfg(not(target_os = "windows"))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", &req.command]);
        c
    };

    if let Some(dir) = &req.working_dir {
        cmd.current_dir(dir);
    }

    match cmd.output() {
        Ok(out) => ElevatedExecResponse {
            request_id: req.request_id.clone(),
            allowed: true,
            exit_code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).to_string(),
            guard_decision: decision,
        },
        Err(err) => ElevatedExecResponse {
            request_id: req.request_id.clone(),
            allowed: true,
            exit_code: Some(-1),
            stdout: String::new(),
            stderr: format!("Failed to launch command: {err}"),
            guard_decision: decision,
        },
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter("info").init();
    tracing::info!(
        "Noda Elevated Worker ready (pipe={})",
        noda_win32::elevated_client::ELEVATED_PIPE_NAME
    );

    // Line-delimited JSON stdin/stdout harness for local testing and Named Pipe bridge
    let expected_token = std::env::var("NODA_ELEVATED_TOKEN").unwrap_or_default();
    if expected_token.is_empty() {
        tracing::warn!("NODA_ELEVATED_TOKEN not set; worker standing by without executing commands.");
        return Ok(());
    }

    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(req) = serde_json::from_str::<ElevatedExecRequest>(&line) {
            let resp = handle_elevated_request(&expected_token, &req);
            let serialized = serde_json::to_string(&resp)? + "\n";
            stdout.write_all(serialized.as_bytes()).await?;
            stdout.flush().await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevated_worker_independently_blocks_uninstall_even_with_valid_token() {
        let req = ElevatedExecRequest {
            request_id: "r1".into(),
            session_token: "secret-session-tok".into(),
            command: "winget uninstall Microsoft.Edge".into(),
            working_dir: None,
            timeout_secs: 30,
        };
        let resp = handle_elevated_request("secret-session-tok", &req);
        assert!(!resp.allowed);
        assert!(!resp.guard_decision.is_allowed());
    }

    #[test]
    fn elevated_worker_rejects_bad_token_and_executes_safe_command() {
        let bad = ElevatedExecRequest {
            request_id: "r2".into(),
            session_token: "wrong".into(),
            command: "echo hello".into(),
            working_dir: None,
            timeout_secs: 10,
        };
        assert!(!handle_elevated_request("right", &bad).allowed);

        let good = ElevatedExecRequest {
            request_id: "r3".into(),
            session_token: "right".into(),
            command: "echo noda_ok".into(),
            working_dir: None,
            timeout_secs: 10,
        };
        let resp = handle_elevated_request("right", &good);
        assert!(resp.allowed);
        assert_eq!(resp.exit_code, Some(0));
        assert!(resp.stdout.contains("noda_ok"));
    }
}
