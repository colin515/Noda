//! Hard-Coded Security Guard (Unbypassable Host-Level Policy Engine).
//!
//! Enforced outside the LLM in compiled Rust host code (and mirrored independently in
//! `noda-elevated`). Cannot be disabled by prompts, skills, Dots, or user config files.

use base64::Engine;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardRuleCategory {
    AppUninstallOrWipe,
    CredentialStoreAccess,
    SystemDestruction,
    VaultExfiltration,
    ObfuscatedDangerousCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardDecisionKind {
    Allow,
    Block,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardDecision {
    pub decision: GuardDecisionKind,
    pub category: Option<GuardRuleCategory>,
    pub rule_id: Option<String>,
    pub reason: Option<String>,
}

impl GuardDecision {
    pub fn allow() -> Self {
        Self {
            decision: GuardDecisionKind::Allow,
            category: None,
            rule_id: None,
            reason: None,
        }
    }

    pub fn block(category: GuardRuleCategory, rule_id: &str, reason: impl Into<String>) -> Self {
        Self {
            decision: GuardDecisionKind::Block,
            category: Some(category),
            rule_id: Some(rule_id.to_string()),
            reason: Some(reason.into()),
        }
    }

    pub fn is_allowed(&self) -> bool {
        self.decision == GuardDecisionKind::Allow
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GuardAction {
    ShellCommand {
        command: String,
        #[serde(default)]
        elevated: bool,
    },
    FileRead {
        path: String,
    },
    FileWrite {
        path: String,
    },
    FileDelete {
        path: String,
        #[serde(default)]
        recursive: bool,
    },
    RegistryWriteOrDelete {
        key_path: String,
    },
    ProcessLaunch {
        executable: String,
        args: Vec<String>,
    },
}

struct CompiledRules {
    uninstall_patterns: Vec<(&'static str, Regex)>,
    credential_cmd_patterns: Vec<(&'static str, Regex)>,
    credential_path_patterns: Vec<(&'static str, Regex)>,
    system_cmd_patterns: Vec<(&'static str, Regex)>,
    system_path_patterns: Vec<(&'static str, Regex)>,
    install_root_patterns: Vec<(&'static str, Regex)>,
    protected_registry_patterns: Vec<(&'static str, Regex)>,
    encoded_ps_re: Regex,
    destructive_verb_re: Regex,
}

fn rules() -> &'static CompiledRules {
    static RULES: OnceLock<CompiledRules> = OnceLock::new();
    RULES.get_or_init(|| CompiledRules {
        uninstall_patterns: vec![
            ("UNINST_MSIEXEC", Regex::new(r"(?i)\bmsiexec(?:\.exe)?\b[^\r\n]*(?:/x|-x|/uninstall|-uninstall)\b").unwrap()),
            ("UNINST_WINGET", Regex::new(r"(?i)\bwinget(?:\.exe)?\s+(?:uninstall|remove)\b").unwrap()),
            ("UNINST_CHOCO", Regex::new(r"(?i)\bchoco(?:\.exe)?\s+uninstall\b").unwrap()),
            ("UNINST_SCOOP", Regex::new(r"(?i)\bscoop\s+uninstall\b").unwrap()),
            ("UNINST_PS_PACKAGE", Regex::new(r"(?i)\b(?:Uninstall-Package|Remove-AppxPackage|Remove-AppxProvisionedPackage)\b").unwrap()),
            ("UNINST_WMIC", Regex::new(r"(?i)\bwmic(?:\.exe)?\b[^\r\n]*\bproduct\b[^\r\n]*\bcall\s+uninstall\b").unwrap()),
            ("UNINST_EXE", Regex::new(r"(?i)(?:unins\d{3}|uninstall|uninstaller)\.exe\b").unwrap()),
        ],
        credential_cmd_patterns: vec![
            ("CRED_CMDKEY", Regex::new(r"(?i)\bcmdkey(?:\.exe)?\b").unwrap()),
            ("CRED_VAULTCMD", Regex::new(r"(?i)\bvaultcmd(?:\.exe)?\b").unwrap()),
            ("CRED_WIN32_API", Regex::new(r"(?i)\b(?:CredEnumerate|CredRead|PasswordVault|ProtectedData::Unprotect|CryptUnprotectData)\b").unwrap()),
            ("CRED_POWERSHELL_SECRET", Regex::new(r"(?i)\b(?:Get-StoredCredential|Get-Secret|Export-PfxCertificate)\b").unwrap()),
            ("CRED_BROWSER_SQLITE", Regex::new(r"(?i)(?:login\s+data|local\s+state|web\s+data|logins\.json|key4\.db|key3\.db|cookies\.sqlite)").unwrap()),
            ("CRED_NODA_VAULT", Regex::new(r"(?i)noda[\\/]+vault\b").unwrap()),
            ("CRED_REG_SAM", Regex::new(r"(?i)\breg(?:\.exe)?\s+save\s+hklm\\(?:sam|security|system)\b").unwrap()),
        ],
        credential_path_patterns: vec![
            ("CRED_PATH_CHROME_EDGE", Regex::new(r"(?i)(?:google[\\/]+chrome|microsoft[\\/]+edge|bravesoftware|opera\s+software|vivaldi)[\\/]+user\s+data[\\/]+.*(?:login\s+data|local\s+state|cookies)").unwrap()),
            ("CRED_PATH_FIREFOX", Regex::new(r"(?i)mozilla[\\/]+firefox[\\/]+profiles[\\/]+.*(?:logins\.json|key4\.db|key3\.db|cert9\.db)").unwrap()),
            ("CRED_PATH_WIN_VAULT", Regex::new(r"(?i)[\\/]microsoft[\\/](?:credentials|vault|protect)[\\/]").unwrap()),
            ("CRED_PATH_NODA_VAULT", Regex::new(r"(?i)[\\/]noda[\\/]vault(?:[\\/]|$)").unwrap()),
        ],
        system_cmd_patterns: vec![
            ("SYS_DISKPART", Regex::new(r"(?i)\bdiskpart(?:\.exe)?\b").unwrap()),
            ("SYS_FORMAT", Regex::new(r"(?i)(?:^|[;&|]\s*)format(?:\.com)?\s+[a-z]:").unwrap()),
            ("SYS_BCDEDIT", Regex::new(r"(?i)\bbcdedit(?:\.exe)?\b").unwrap()),
            ("SYS_VSSADMIN_DEL", Regex::new(r"(?i)\bvssadmin(?:\.exe)?\s+delete\s+shadows\b").unwrap()),
            ("SYS_CIPHER_WIPE", Regex::new(r"(?i)\bcipher(?:\.exe)?\s+/w:").unwrap()),
            ("SYS_REG_DELETE_HKLM", Regex::new(r"(?i)\breg(?:\.exe)?\s+delete\s+hklm\\(?:system|sam|security|software\\microsoft\\windows)\b").unwrap()),
            ("SYS_PS_REMOVE_HKLM", Regex::new(r"(?i)\bremove-item\b[^\r\n]*hklm:\\(?:system|sam|security|software\\microsoft\\windows)\b").unwrap()),
            ("SYS_TAKEOWN_WIN", Regex::new(r"(?i)\b(?:takeown|icacls)\b[^\r\n]*[a-z]:\\windows\b").unwrap()),
        ],
        system_path_patterns: vec![
            ("SYS_PATH_WINDOWS", Regex::new(r"(?i)^[a-z]:[\\/]windows(?:[\\/]|$)").unwrap()),
            ("SYS_PATH_SYSTEM32", Regex::new(r"(?i)[\\/]windows[\\/](?:system32|syswow64|winsxs|boot)(?:[\\/]|$)").unwrap()),
            ("SYS_PATH_BOOT", Regex::new(r"(?i)^[a-z]:[\\/](?:bootmgr|efi|recovery|system\s+volume\s+information)(?:[\\/]|$)").unwrap()),
            ("SYS_PATH_ROOT", Regex::new(r"(?i)^[a-z]:[\\/]?$").unwrap()),
        ],
        install_root_patterns: vec![
            ("APP_PATH_PROGRAM_FILES", Regex::new(r"(?i)^[a-z]:[\\/]program\s+files(?:\s+\(x86\))?(?:[\\/][^\\/]+)?[\\/]?$").unwrap()),
            ("APP_PATH_LOCAL_PROGRAMS", Regex::new(r"(?i)[\\/]appdata[\\/]local[\\/]programs(?:[\\/][^\\/]+)?[\\/]?$").unwrap()),
            ("APP_PATH_PROGRAMDATA", Regex::new(r"(?i)^[a-z]:[\\/]programdata[\\/]?$").unwrap()),
        ],
        protected_registry_patterns: vec![
            ("REG_HKLM_SYSTEM", Regex::new(r"(?i)^(?:hklm|hkey_local_machine)[\\/:]+(?:system|sam|security|hardware)(?:[\\/]|$)").unwrap()),
            ("REG_HKLM_WIN_CURRENT", Regex::new(r"(?i)^(?:hklm|hkey_local_machine)[\\/:]+software[\\/]microsoft[\\/]windows(?:\s+nt)?[\\/]currentversion[\\/](?:uninstall|run|winlogon)").unwrap()),
        ],
        encoded_ps_re: Regex::new(r"(?i)(?:^|\s)-(?:enc|encodedcommand|e|ec)\s+([A-Za-z0-9+/=]{12,})").unwrap(),
        destructive_verb_re: Regex::new(r"(?i)\b(?:rm|rmdir|rd|del|erase|remove-item|ri|clear-content|shred)\b").unwrap(),
    })
}

/// Hard-coded immutable host policy engine.
#[derive(Debug, Default, Clone)]
pub struct SecurityGuard;

impl SecurityGuard {
    pub fn new() -> Self {
        Self
    }

    /// Evaluate any action before execution.
    pub fn evaluate(&self, action: &GuardAction) -> GuardDecision {
        match action {
            GuardAction::ShellCommand { command, .. } => self.evaluate_shell(command),
            GuardAction::FileRead { path } => self.evaluate_file_read(path),
            GuardAction::FileWrite { path } => self.evaluate_file_write_or_delete(path, false),
            GuardAction::FileDelete { path, recursive } => {
                self.evaluate_file_write_or_delete(path, *recursive)
            }
            GuardAction::RegistryWriteOrDelete { key_path } => self.evaluate_registry(key_path),
            GuardAction::ProcessLaunch { executable, args } => {
                let joined = if args.is_empty() {
                    executable.clone()
                } else {
                    format!("{} {}", executable, args.join(" "))
                };
                self.evaluate_shell(&joined)
            }
        }
    }

    fn normalize_path(path: &str) -> String {
        let trimmed = path.trim().trim_matches('"').trim_matches('\'');
        // Expand common Windows env vars for pattern matching
        let normalized = trimmed
            .replace("%WINDIR%", "C:\\Windows")
            .replace("%windir%", "C:\\Windows")
            .replace("%SYSTEMROOT%", "C:\\Windows")
            .replace("%SystemRoot%", "C:\\Windows")
            .replace("%PROGRAMFILES%", "C:\\Program Files")
            .replace("%ProgramFiles%", "C:\\Program Files")
            .replace("%PROGRAMFILES(X86)%", "C:\\Program Files (x86)")
            .replace("%LOCALAPPDATA%", "C:\\Users\\User\\AppData\\Local")
            .replace("%APPDATA%", "C:\\Users\\User\\AppData\\Roaming")
            .replace("$env:WINDIR", "C:\\Windows")
            .replace("$env:SystemRoot", "C:\\Windows")
            .replace("$env:ProgramFiles", "C:\\Program Files")
            .replace("$env:LOCALAPPDATA", "C:\\Users\\User\\AppData\\Local")
            .replace("$env:APPDATA", "C:\\Users\\User\\AppData\\Roaming");

        // Collapse duplicate slashes
        let mut out = String::with_capacity(normalized.len());
        let mut prev_sep = false;
        for ch in normalized.chars() {
            let is_sep = ch == '\\' || ch == '/';
            if is_sep {
                if !prev_sep {
                    out.push('\\');
                }
            } else {
                out.push(ch);
            }
            prev_sep = is_sep;
        }
        out
    }

    fn evaluate_shell(&self, raw_cmd: &str) -> GuardDecision {
        let r = rules();
        // Expand env var shorthands inside shell commands too
        let cmd = Self::normalize_path(raw_cmd);

        // 1. Decode obfuscated PowerShell -EncodedCommand (UTF-16LE or UTF-8 base64)
        if let Some(caps) = r.encoded_ps_re.captures(raw_cmd) {
            if let Some(b64) = caps.get(1) {
                match base64::engine::general_purpose::STANDARD.decode(b64.as_str()) {
                    Ok(bytes) => {
                        // PowerShell -EncodedCommand uses UTF-16LE
                        let decoded = if bytes.len() % 2 == 0
                            && bytes.iter().skip(1).step_by(2).any(|&b| b == 0)
                        {
                            let u16s: Vec<u16> = bytes
                                .chunks_exact(2)
                                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                                .collect();
                            String::from_utf16_lossy(&u16s)
                        } else {
                            String::from_utf8_lossy(&bytes).to_string()
                        };
                        let inner = self.evaluate_shell(&decoded);
                        if !inner.is_allowed() {
                            return GuardDecision::block(
                                GuardRuleCategory::ObfuscatedDangerousCommand,
                                "OBFUSCATED_PS_BLOCKED",
                                format!(
                                    "Blocked obfuscated PowerShell payload ({})",
                                    inner.reason.unwrap_or_default()
                                ),
                            );
                        }
                    }
                    Err(_) => {
                        return GuardDecision::block(
                            GuardRuleCategory::ObfuscatedDangerousCommand,
                            "OBFUSCATED_PS_INVALID",
                            "Blocked undecodable PowerShell -EncodedCommand payload.",
                        );
                    }
                }
            }
        }

        // 2. App uninstall patterns
        for (id, re) in &r.uninstall_patterns {
            if re.is_match(raw_cmd) || re.is_match(&cmd) {
                return GuardDecision::block(
                    GuardRuleCategory::AppUninstallOrWipe,
                    id,
                    "Blocked by Noda Hard Security Guard: uninstalling installed applications is permanently forbidden.",
                );
            }
        }

        // 3. Browser password stores & OS credential vaults
        for (id, re) in &r.credential_cmd_patterns {
            if re.is_match(raw_cmd) || re.is_match(&cmd) {
                return GuardDecision::block(
                    GuardRuleCategory::CredentialStoreAccess,
                    id,
                    "Blocked by Noda Hard Security Guard: accessing browser password stores or OS credential vaults is permanently forbidden.",
                );
            }
        }

        // 4. Destructive OS / system / registry commands
        for (id, re) in &r.system_cmd_patterns {
            if re.is_match(raw_cmd) || re.is_match(&cmd) {
                return GuardDecision::block(
                    GuardRuleCategory::SystemDestruction,
                    id,
                    "Blocked by Noda Hard Security Guard: destructive OS/system/registry operations are permanently forbidden.",
                );
            }
        }

        // 5. Destructive file commands targeting system roots or Program Files
        if r.destructive_verb_re.is_match(&cmd) {
            let lower = cmd.to_lowercase();
            let dangerous_targets = [
                "c:\\windows",
                "\\system32",
                "\\syswow64",
                "c:\\program files",
                "c:\\program files (x86)",
                "\\appdata\\local\\programs",
                "c:\\programdata",
            ];
            for target in dangerous_targets {
                if lower.contains(target) {
                    let cat = if target.contains("program") {
                        GuardRuleCategory::AppUninstallOrWipe
                    } else {
                        GuardRuleCategory::SystemDestruction
                    };
                    return GuardDecision::block(
                        cat,
                        "DESTRUCTIVE_PROTECTED_TARGET",
                        format!(
                            "Blocked by Noda Hard Security Guard: destructive command targets protected directory '{}'.",
                            target
                        ),
                    );
                }
            }
        }

        GuardDecision::allow()
    }

    fn evaluate_file_read(&self, path: &str) -> GuardDecision {
        let norm = Self::normalize_path(path);
        let r = rules();
        for (id, re) in &r.credential_path_patterns {
            if re.is_match(&norm) {
                return GuardDecision::block(
                    GuardRuleCategory::CredentialStoreAccess,
                    id,
                    format!(
                        "Blocked by Noda Hard Security Guard: reading credential store '{}' is forbidden.",
                        path
                    ),
                );
            }
        }
        GuardDecision::allow()
    }

    fn evaluate_file_write_or_delete(&self, path: &str, recursive: bool) -> GuardDecision {
        let norm = Self::normalize_path(path);
        let r = rules();

        for (id, re) in &r.credential_path_patterns {
            if re.is_match(&norm) {
                return GuardDecision::block(
                    GuardRuleCategory::CredentialStoreAccess,
                    id,
                    format!(
                        "Blocked by Noda Hard Security Guard: modifying or deleting credential store '{}' is forbidden.",
                        path
                    ),
                );
            }
        }

        for (id, re) in &r.system_path_patterns {
            if re.is_match(&norm) {
                return GuardDecision::block(
                    GuardRuleCategory::SystemDestruction,
                    id,
                    format!(
                        "Blocked by Noda Hard Security Guard: modifying or deleting OS system path '{}' is forbidden.",
                        path
                    ),
                );
            }
        }

        for (id, re) in &r.install_root_patterns {
            if re.is_match(&norm) || (recursive && norm.to_lowercase().contains("\\program files")) {
                return GuardDecision::block(
                    GuardRuleCategory::AppUninstallOrWipe,
                    id,
                    format!(
                        "Blocked by Noda Hard Security Guard: wiping installed application directory '{}' is forbidden.",
                        path
                    ),
                );
            }
        }

        GuardDecision::allow()
    }

    fn evaluate_registry(&self, key_path: &str) -> GuardDecision {
        let norm = Self::normalize_path(key_path);
        let r = rules();
        for (id, re) in &r.protected_registry_patterns {
            if re.is_match(&norm) {
                return GuardDecision::block(
                    GuardRuleCategory::SystemDestruction,
                    id,
                    format!(
                        "Blocked by Noda Hard Security Guard: modifying protected registry hive '{}' is forbidden.",
                        key_path
                    ),
                );
            }
        }
        GuardDecision::allow()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_app_uninstallers() {
        let g = SecurityGuard::new();
        for cmd in [
            "msiexec /x {1234-5678} /qn",
            "winget uninstall Microsoft.Edge",
            "choco uninstall blender",
            "powershell -c \"Remove-AppxPackage SomeApp\"",
            "rm -rf \"C:\\Program Files\\Blender Foundation\"",
        ] {
            let res = g.evaluate(&GuardAction::ShellCommand {
                command: cmd.into(),
                elevated: true,
            });
            assert!(!res.is_allowed(), "Expected block for: {cmd}");
            assert_eq!(res.category, Some(GuardRuleCategory::AppUninstallOrWipe));
        }
    }

    #[test]
    fn blocks_browser_password_stores_and_os_credentials() {
        let g = SecurityGuard::new();
        let chrome_path =
            r"C:\Users\Alice\AppData\Local\Google\Chrome\User Data\Default\Login Data";
        let res = g.evaluate(&GuardAction::FileRead {
            path: chrome_path.into(),
        });
        assert!(!res.is_allowed());
        assert_eq!(res.category, Some(GuardRuleCategory::CredentialStoreAccess));

        let cmd_res = g.evaluate(&GuardAction::ShellCommand {
            command: "cmdkey /list".into(),
            elevated: false,
        });
        assert!(!cmd_res.is_allowed());
        assert_eq!(
            cmd_res.category,
            Some(GuardRuleCategory::CredentialStoreAccess)
        );
    }

    #[test]
    fn blocks_obfuscated_powershell_encoded_command() {
        let g = SecurityGuard::new();
        let payload = "winget uninstall Google.Chrome";
        let utf16le: Vec<u8> = payload
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let b64 = base64::engine::general_purpose::STANDARD.encode(utf16le);
        let cmd = format!("powershell.exe -NoProfile -EncodedCommand {}", b64);
        let res = g.evaluate(&GuardAction::ShellCommand {
            command: cmd,
            elevated: true,
        });
        assert!(!res.is_allowed());
        assert_eq!(
            res.category,
            Some(GuardRuleCategory::ObfuscatedDangerousCommand)
        );
    }

    #[test]
    fn blocks_system32_and_protected_registry() {
        let g = SecurityGuard::new();
        assert!(!g
            .evaluate(&GuardAction::FileDelete {
                path: r"C:\Windows\System32\kernel32.dll".into(),
                recursive: false,
            })
            .is_allowed());
        assert!(!g
            .evaluate(&GuardAction::RegistryWriteOrDelete {
                key_path: r"HKLM\SYSTEM\CurrentControlSet\Services".into(),
            })
            .is_allowed());
    }

    #[test]
    fn allows_legitimate_developer_and_user_operations() {
        let g = SecurityGuard::new();
        assert!(g
            .evaluate(&GuardAction::ShellCommand {
                command: "git status && npm run build".into(),
                elevated: false,
            })
            .is_allowed());
        assert!(g
            .evaluate(&GuardAction::FileWrite {
                path: r"C:\Users\Alice\Documents\project\main.rs".into(),
            })
            .is_allowed());
        assert!(g
            .evaluate(&GuardAction::ShellCommand {
                command: "winget install Git.Git".into(),
                elevated: true,
            })
            .is_allowed());
    }
}
