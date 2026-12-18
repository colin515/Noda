//! Ephemeral Login & 2FA Credential Vault.
//!
//! Secrets are stored solely in RAM inside `zeroize::Zeroizing<String>`, bound to an exact
//! domain (e.g., `github.com`) or application window/process target, exposed to the agent
//! exclusively as opaque handles (`noda_sec_...`), and zeroed immediately after fill,
//! cancellation, or TTL expiration.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use thiserror::Error;
use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum VaultError {
    #[error("Ephemeral credential handle not found or already wiped")]
    NotFound,
    #[error("Ephemeral credential expired and was wiped from RAM")]
    Expired,
    #[error("Security Guard blocked credential use: target '{actual}' does not match bound target '{expected}'")]
    TargetMismatch { expected: String, actual: String },
    #[error("Security Guard blocked invalid target binding: {0}")]
    InvalidBinding(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretKind {
    Password,
    TwoFactorCode,
    ApiTokenOnce,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "binding_kind", rename_all = "snake_case")]
pub enum TargetBinding {
    WebDomain {
        /// Exact normalized lowercase host (e.g. "github.com")
        domain: String,
    },
    DesktopWindow {
        /// Process executable name (e.g. "Antigravity.exe")
        process_name: String,
        /// Substring that must appear in the active window title
        window_title_contains: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandleMetadata {
    pub handle: String,
    pub kind: SecretKind,
    pub binding: TargetBinding,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub source_channel: String,
    pub telegram_message_deleted: bool,
}

struct SecretRecord {
    secret: Zeroizing<String>,
    meta: HandleMetadata,
}

/// Thread-safe, zero-retention RAM-only Ephemeral Credential Vault.
#[derive(Default)]
pub struct EphemeralVault {
    records: Mutex<HashMap<String, SecretRecord>>,
}

impl EphemeralVault {
    pub fn new() -> Self {
        Self::default()
    }

    /// Store a secret in RAM and return ONLY an opaque handle (never the plaintext).
    pub fn store_ephemeral(
        &self,
        raw_secret: String,
        kind: SecretKind,
        binding: TargetBinding,
        ttl_seconds: i64,
        source_channel: impl Into<String>,
        telegram_message_deleted: bool,
    ) -> Result<HandleMetadata, VaultError> {
        let normalized_binding = match binding {
            TargetBinding::WebDomain { domain } => {
                let host = Self::normalize_domain(&domain)?;
                TargetBinding::WebDomain { domain: host }
            }
            TargetBinding::DesktopWindow {
                process_name,
                window_title_contains,
            } => {
                if process_name.trim().is_empty() {
                    return Err(VaultError::InvalidBinding(
                        "Desktop window binding requires a non-empty process_name".into(),
                    ));
                }
                TargetBinding::DesktopWindow {
                    process_name: process_name.trim().to_lowercase(),
                    window_title_contains: window_title_contains.trim().to_lowercase(),
                }
            }
        };

        let now = Utc::now();
        let clamped_ttl = ttl_seconds.clamp(15, 600);
        let handle = format!("noda_sec_{}", Uuid::new_v4().simple());
        let meta = HandleMetadata {
            handle: handle.clone(),
            kind,
            binding: normalized_binding,
            created_at: now,
            expires_at: now + Duration::seconds(clamped_ttl),
            source_channel: source_channel.into(),
            telegram_message_deleted,
        };

        let record = SecretRecord {
            secret: Zeroizing::new(raw_secret),
            meta: meta.clone(),
        };

        let mut guard = self.records.lock().expect("vault mutex poisoned");
        Self::sweep_expired_locked(&mut guard, now);
        guard.insert(handle, record);
        Ok(meta)
    }

    /// Consume the secret strictly for a verified web URL, immediately zeroing & removing it from RAM.
    ///
    /// Notice the caller receives a `Zeroizing<String>` only inside trusted host fill code;
    /// it is never serialized back to the LLM.
    pub fn consume_for_web_url(
        &self,
        handle: &str,
        current_url: &str,
    ) -> Result<Zeroizing<String>, VaultError> {
        let parsed = Url::parse(current_url)
            .map_err(|_| VaultError::InvalidBinding(format!("Invalid URL: {}", current_url)))?;
        if parsed.scheme() != "https" && parsed.host_str() != Some("localhost") && parsed.host_str() != Some("127.0.0.1") {
            return Err(VaultError::TargetMismatch {
                expected: "https://<bound-domain>".into(),
                actual: current_url.into(),
            });
        }
        let actual_host = parsed
            .host_str()
            .ok_or_else(|| VaultError::InvalidBinding("URL missing host".into()))?
            .to_lowercase();

        let mut guard = self.records.lock().expect("vault mutex poisoned");
        let now = Utc::now();
        Self::sweep_expired_locked(&mut guard, now);

        let record = guard.get(handle).ok_or(VaultError::NotFound)?;
        if now > record.meta.expires_at {
            guard.remove(handle);
            return Err(VaultError::Expired);
        }

        match &record.meta.binding {
            TargetBinding::WebDomain { domain } => {
                if &actual_host != domain {
                    return Err(VaultError::TargetMismatch {
                        expected: domain.clone(),
                        actual: actual_host,
                    });
                }
            }
            TargetBinding::DesktopWindow { process_name, .. } => {
                return Err(VaultError::TargetMismatch {
                    expected: format!("desktop:{}", process_name),
                    actual: format!("web:{}", actual_host),
                });
            }
        }

        let removed = guard.remove(handle).ok_or(VaultError::NotFound)?;
        Ok(removed.secret)
    }

    /// Consume the secret strictly for a verified desktop window, immediately wiping it from RAM.
    pub fn consume_for_window(
        &self,
        handle: &str,
        actual_process_name: &str,
        actual_window_title: &str,
    ) -> Result<Zeroizing<String>, VaultError> {
        let proc_norm = actual_process_name.trim().to_lowercase();
        let title_norm = actual_window_title.trim().to_lowercase();

        let mut guard = self.records.lock().expect("vault mutex poisoned");
        let now = Utc::now();
        Self::sweep_expired_locked(&mut guard, now);

        let record = guard.get(handle).ok_or(VaultError::NotFound)?;
        if now > record.meta.expires_at {
            guard.remove(handle);
            return Err(VaultError::Expired);
        }

        match &record.meta.binding {
            TargetBinding::DesktopWindow {
                process_name,
                window_title_contains,
            } => {
                let title_ok =
                    window_title_contains.is_empty() || title_norm.contains(window_title_contains);
                if &proc_norm != process_name || !title_ok {
                    return Err(VaultError::TargetMismatch {
                        expected: format!("{} ({})", process_name, window_title_contains),
                        actual: format!("{} ({})", proc_norm, title_norm),
                    });
                }
            }
            TargetBinding::WebDomain { domain } => {
                return Err(VaultError::TargetMismatch {
                    expected: format!("web:{}", domain),
                    actual: format!("desktop:{}", proc_norm),
                });
            }
        }

        let removed = guard.remove(handle).ok_or(VaultError::NotFound)?;
        Ok(removed.secret)
    }

    /// Explicitly revoke and wipe a single handle from RAM.
    pub fn revoke(&self, handle: &str) -> bool {
        let mut guard = self.records.lock().expect("vault mutex poisoned");
        guard.remove(handle).is_some()
    }

    /// Emergency kill-switch wipe: immediately zeroizes every active ephemeral credential.
    pub fn wipe_all(&self) -> usize {
        let mut guard = self.records.lock().expect("vault mutex poisoned");
        let count = guard.len();
        guard.clear();
        count
    }

    /// List active handles (metadata only — never returns secret values).
    pub fn list_active_metadata(&self) -> Vec<HandleMetadata> {
        let mut guard = self.records.lock().expect("vault mutex poisoned");
        Self::sweep_expired_locked(&mut guard, Utc::now());
        guard.values().map(|r| r.meta.clone()).collect()
    }

    /// Scrub any currently active ephemeral secret from text before logging, tracing, or persisting.
    pub fn redact_text(&self, text: &str) -> String {
        let guard = self.records.lock().expect("vault mutex poisoned");
        let mut sanitized = text.to_string();
        for rec in guard.values() {
            if !rec.secret.is_empty() && sanitized.contains(rec.secret.as_str()) {
                sanitized = sanitized.replace(rec.secret.as_str(), "[REDACTED_EPHEMERAL_SECRET]");
            }
        }
        sanitized
    }

    fn sweep_expired_locked(map: &mut HashMap<String, SecretRecord>, now: DateTime<Utc>) {
        map.retain(|_, rec| now <= rec.meta.expires_at);
    }

    fn normalize_domain(raw: &str) -> Result<String, VaultError> {
        let trimmed = raw.trim().to_lowercase();
        if trimmed.is_empty() {
            return Err(VaultError::InvalidBinding("Domain cannot be empty".into()));
        }
        let candidate = if trimmed.contains("://") {
            trimmed
        } else {
            format!("https://{}", trimmed)
        };
        let parsed = Url::parse(&candidate)
            .map_err(|_| VaultError::InvalidBinding(format!("Invalid domain: {}", raw)))?;
        parsed
            .host_str()
            .map(|h| h.to_lowercase())
            .ok_or_else(|| VaultError::InvalidBinding(format!("Missing host in domain: {}", raw)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binds_strictly_to_domain_and_wipes_after_single_use() {
        let vault = EphemeralVault::new();
        let meta = vault
            .store_ephemeral(
                "SuperSecret!123".into(),
                SecretKind::Password,
                TargetBinding::WebDomain {
                    domain: "github.com".into(),
                },
                120,
                "telegram",
                true,
            )
            .unwrap();

        assert!(meta.handle.starts_with("noda_sec_"));
        assert_eq!(vault.list_active_metadata().len(), 1);

        // Wrong domain is strictly blocked (and handle remains intact until revoked or matched)
        let mismatch = vault.consume_for_web_url(&meta.handle, "https://evil-github.com/login");
        assert!(matches!(mismatch, Err(VaultError::TargetMismatch { .. })));

        // Non-HTTPS is strictly blocked
        let http_err = vault.consume_for_web_url(&meta.handle, "http://github.com/login");
        assert!(matches!(http_err, Err(VaultError::TargetMismatch { .. })));

        // Exact HTTPS domain succeeds and wipes immediately
        let secret = vault
            .consume_for_web_url(&meta.handle, "https://github.com/login")
            .unwrap();
        assert_eq!(secret.as_str(), "SuperSecret!123");

        // Second use fails because secret is permanently wiped from RAM
        let second = vault.consume_for_web_url(&meta.handle, "https://github.com/login");
        assert_eq!(second, Err(VaultError::NotFound));
        assert!(vault.list_active_metadata().is_empty());
    }

    #[test]
    fn redacts_active_secrets_from_logs_and_traces() {
        let vault = EphemeralVault::new();
        let meta = vault
            .store_ephemeral(
                "948201".into(),
                SecretKind::TwoFactorCode,
                TargetBinding::DesktopWindow {
                    process_name: "Antigravity.exe".into(),
                    window_title_contains: "Sign in".into(),
                },
                60,
                "in_app",
                false,
            )
            .unwrap();

        let scrubbed = vault.redact_text("User typed code 948201 into dialog");
        assert_eq!(scrubbed, "User typed code [REDACTED_EPHEMERAL_SECRET] into dialog");

        // Window match works
        let val = vault
            .consume_for_window(&meta.handle, "antigravity.exe", "Antigravity - Sign in")
            .unwrap();
        assert_eq!(val.as_str(), "948201");
    }
}
