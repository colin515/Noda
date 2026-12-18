//! Dual Auto-Updater Compatibility Gate (`compat.json`).
//!
//! 1. Noda App Updater: watches GitHub Releases (`colin515/Noda`) while preserving `%APPDATA%\Noda`.
//! 2. OpenClaw Engine Updater: gated by `compat.json` so upstream OpenClaw updates only apply
//!    when marked compatible with the installed Noda release.

use semver::Version;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatManifest {
    pub schema_version: u32,
    pub noda_version: String,
    pub min_supported_open_claw_version: String,
    pub max_supported_open_claw_version: String,
    pub recommended_open_claw_version: String,
    pub required_node_range: String,
    pub release_notes: String,
    #[serde(default)]
    pub breaking_changes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenClawUpdateVerdict {
    UpToDate,
    UpdateAvailableCompatible,
    BlockedIncompatibleWithCurrentNoda,
    InvalidVersion,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenClawUpdateCheck {
    pub verdict: OpenClawUpdateVerdict,
    pub current_version: String,
    pub candidate_version: String,
    pub min_supported: String,
    pub max_supported: String,
    pub message: String,
}

fn parse_flexible_version(raw: &str) -> Option<Version> {
    let trimmed = raw.trim().trim_start_matches('v');
    Version::parse(trimmed).ok()
}

/// Evaluate whether an upstream OpenClaw version is safe and compatible to install.
pub fn evaluate_openclaw_update(
    current_openclaw_version: &str,
    upstream_candidate_version: &str,
    manifest: &CompatManifest,
) -> OpenClawUpdateCheck {
    let Some(cur) = parse_flexible_version(current_openclaw_version) else {
        return OpenClawUpdateCheck {
            verdict: OpenClawUpdateVerdict::InvalidVersion,
            current_version: current_openclaw_version.into(),
            candidate_version: upstream_candidate_version.into(),
            min_supported: manifest.min_supported_open_claw_version.clone(),
            max_supported: manifest.max_supported_open_claw_version.clone(),
            message: format!("Invalid installed OpenClaw version '{}'.", current_openclaw_version),
        };
    };

    let Some(cand) = parse_flexible_version(upstream_candidate_version) else {
        return OpenClawUpdateCheck {
            verdict: OpenClawUpdateVerdict::InvalidVersion,
            current_version: current_openclaw_version.into(),
            candidate_version: upstream_candidate_version.into(),
            min_supported: manifest.min_supported_open_claw_version.clone(),
            max_supported: manifest.max_supported_open_claw_version.clone(),
            message: format!("Invalid candidate OpenClaw version '{}'.", upstream_candidate_version),
        };
    };

    let Some(min_v) = parse_flexible_version(&manifest.min_supported_open_claw_version) else {
        return OpenClawUpdateCheck {
            verdict: OpenClawUpdateVerdict::InvalidVersion,
            current_version: cur.to_string(),
            candidate_version: cand.to_string(),
            min_supported: manifest.min_supported_open_claw_version.clone(),
            max_supported: manifest.max_supported_open_claw_version.clone(),
            message: "Invalid minSupportedOpenClawVersion in compat.json.".into(),
        };
    };

    let Some(max_v) = parse_flexible_version(&manifest.max_supported_open_claw_version) else {
        return OpenClawUpdateCheck {
            verdict: OpenClawUpdateVerdict::InvalidVersion,
            current_version: cur.to_string(),
            candidate_version: cand.to_string(),
            min_supported: manifest.min_supported_open_claw_version.clone(),
            max_supported: manifest.max_supported_open_claw_version.clone(),
            message: "Invalid maxSupportedOpenClawVersion in compat.json.".into(),
        };
    };

    if cand <= cur {
        return OpenClawUpdateCheck {
            verdict: OpenClawUpdateVerdict::UpToDate,
            current_version: cur.to_string(),
            candidate_version: cand.to_string(),
            min_supported: min_v.to_string(),
            max_supported: max_v.to_string(),
            message: format!("OpenClaw {} is already up to date.", cur),
        };
    }

    if cand < min_v || cand > max_v {
        return OpenClawUpdateCheck {
            verdict: OpenClawUpdateVerdict::BlockedIncompatibleWithCurrentNoda,
            current_version: cur.to_string(),
            candidate_version: cand.to_string(),
            min_supported: min_v.to_string(),
            max_supported: max_v.to_string(),
            message: format!(
                "OpenClaw {} is outside Noda {}'s verified range ({} – {}). Update Noda first to protect UI & Security Guards.",
                cand, manifest.noda_version, min_v, max_v
            ),
        };
    }

    OpenClawUpdateCheck {
        verdict: OpenClawUpdateVerdict::UpdateAvailableCompatible,
        current_version: cur.to_string(),
        candidate_version: cand.to_string(),
        min_supported: min_v.to_string(),
        max_supported: max_v.to_string(),
        message: format!(
            "Compatible OpenClaw update {} is verified for Noda {}. {}",
            cand, manifest.noda_version, manifest.release_notes
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest() -> CompatManifest {
        CompatManifest {
            schema_version: 1,
            noda_version: "0.1.0".into(),
            min_supported_open_claw_version: "2026.12.14".into(),
            max_supported_open_claw_version: "2026.12.99".into(),
            recommended_open_claw_version: "2026.12.15".into(),
            required_node_range: ">=24.16.0 <25 || >=26.1.0".into(),
            release_notes: "Verified.".into(),
            breaking_changes: vec![],
        }
    }

    #[test]
    fn permits_compatible_openclaw_update_and_blocks_breaking_upstream() {
        let m = sample_manifest();

        let ok = evaluate_openclaw_update("2026.12.14", "v2026.12.15", &m);
        assert_eq!(ok.verdict, OpenClawUpdateVerdict::UpdateAvailableCompatible);

        let blocked = evaluate_openclaw_update("2026.12.15", "2027.1.0", &m);
        assert_eq!(
            blocked.verdict,
            OpenClawUpdateVerdict::BlockedIncompatibleWithCurrentNoda
        );

        let same = evaluate_openclaw_update("2026.12.15", "2026.12.15", &m);
        assert_eq!(same.verdict, OpenClawUpdateVerdict::UpToDate);
    }
}
