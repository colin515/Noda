//! Strict User-Data Separation (`%APPDATA%\Noda`) and 1-Click Local Backup/Export.
//!
//! Guarantees that app updates in `%LOCALAPPDATA%\Noda` never touch user data, and that
//! 1-click Backup/Export strictly excludes ephemeral secrets and bot credentials.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodaPaths {
    pub user_data_dir: PathBuf,
    pub chats_dir: PathBuf,
    pub dots_dir: PathBuf,
    pub memory_dir: PathBuf,
    pub skills_dir: PathBuf,
    pub schedules_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub config_file: PathBuf,
    pub known_good_config_file: PathBuf,
    pub runtime_dir: PathBuf,
}

impl NodaPaths {
    /// Resolve strict user-data vs binary/runtime separation.
    pub fn resolve(override_user_data: Option<PathBuf>, override_runtime: Option<PathBuf>) -> Self {
        let user_data_dir = override_user_data.unwrap_or_else(|| {
            if let Ok(appdata) = std::env::var("APPDATA") {
                PathBuf::from(appdata).join("Noda")
            } else if let Ok(home) = std::env::var("HOME") {
                PathBuf::from(home).join(".config").join("Noda")
            } else {
                PathBuf::from(".noda-data")
            }
        });

        let runtime_dir = override_runtime.unwrap_or_else(|| {
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                PathBuf::from(local).join("Noda").join("runtime")
            } else if let Ok(home) = std::env::var("HOME") {
                PathBuf::from(home).join(".local").join("share").join("Noda").join("runtime")
            } else {
                PathBuf::from(".noda-runtime")
            }
        });

        Self {
            chats_dir: user_data_dir.join("chats"),
            dots_dir: user_data_dir.join("dots"),
            memory_dir: user_data_dir.join("memory"),
            skills_dir: user_data_dir.join("skills"),
            schedules_dir: user_data_dir.join("schedules"),
            backups_dir: user_data_dir.join("backups"),
            config_file: user_data_dir.join("settings.json"),
            known_good_config_file: user_data_dir.join("settings.last-known-good.json"),
            user_data_dir,
            runtime_dir,
        }
    }

    pub fn ensure_dirs(&self) -> anyhow::Result<()> {
        for dir in [
            &self.user_data_dir,
            &self.chats_dir,
            &self.dots_dir,
            &self.memory_dir,
            &self.skills_dir,
            &self.schedules_dir,
            &self.backups_dir,
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportBundle {
    pub exported_at: String,
    pub noda_version: String,
    pub excludes_secrets: bool,
    pub files: BTreeMap<String, String>,
}

/// Export user data (chats, Dots, memory, skills, schedules, sanitized settings) to a JSON bundle.
/// Strictly strips any `vault/`, `.key`, `token`, or secret fields.
pub fn export_user_backup(paths: &NodaPaths, destination: impl AsRef<Path>) -> anyhow::Result<ExportBundle> {
    let mut files = BTreeMap::new();
    let exportable_dirs = [
        ("chats", &paths.chats_dir),
        ("dots", &paths.dots_dir),
        ("memory", &paths.memory_dir),
        ("skills", &paths.skills_dir),
        ("schedules", &paths.schedules_dir),
    ];

    for (prefix, dir) in exportable_dirs {
        if dir.exists() {
            collect_safe_files(dir, prefix, &mut files)?;
        }
    }

    if paths.config_file.exists() {
        if let Ok(raw) = fs::read_to_string(&paths.config_file) {
            let sanitized = strip_secret_fields(&raw);
            files.insert("settings.json".into(), sanitized);
        }
    }

    let bundle = ExportBundle {
        exported_at: Utc::now().to_rfc3339(),
        noda_version: env!("CARGO_PKG_VERSION").into(),
        excludes_secrets: true,
        files,
    };

    if let Some(parent) = destination.as_ref().parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(destination, serde_json::to_string_pretty(&bundle)?)?;
    Ok(bundle)
}

fn collect_safe_files(
    dir: &Path,
    prefix: &str,
    out: &mut BTreeMap<String, String>,
) -> anyhow::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();
        if lower.contains("secret") || lower.contains("vault") || lower.ends_with(".key") {
            continue;
        }
        let rel = format!("{}/{}", prefix, name);
        if path.is_dir() {
            collect_safe_files(&path, &rel, out)?;
        } else if let Ok(text) = fs::read_to_string(&path) {
            out.insert(rel, text);
        }
    }
    Ok(())
}

fn strip_secret_fields(raw_json: &str) -> String {
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(raw_json) else {
        return "{}".into();
    };
    redact_json_value(&mut val);
    serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".into())
}

fn redact_json_value(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                let lk = k.to_lowercase();
                if lk.contains("token") || lk.contains("secret") || lk.contains("password") || lk.contains("api_key") {
                    *val = serde_json::Value::String("[EXCLUDED_FROM_BACKUP]".into());
                } else {
                    redact_json_value(val);
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr.iter_mut() {
                redact_json_value(item);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn backup_exports_user_data_and_redacts_tokens() {
        let dir = tempdir().unwrap();
        let paths = NodaPaths::resolve(Some(dir.path().join("appdata")), Some(dir.path().join("runtime")));
        paths.ensure_dirs().unwrap();
        fs::write(paths.memory_dir.join("MEMORY.md"), "- Prefers dark mode\n").unwrap();
        fs::write(
            &paths.config_file,
            r#"{"theme":"dark","telegramBotToken":"123456:SECRET_TOKEN","profile":"balanced"}"#,
        )
        .unwrap();

        let dest = dir.path().join("noda-backup.json");
        let bundle = export_user_backup(&paths, &dest).unwrap();
        assert!(bundle.excludes_secrets);
        assert!(bundle.files.contains_key("memory/MEMORY.md"));
        let settings = bundle.files.get("settings.json").unwrap();
        assert!(!settings.contains("SECRET_TOKEN"));
        assert!(settings.contains("[EXCLUDED_FROM_BACKUP]"));
    }
}
