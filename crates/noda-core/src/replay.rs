//! Live-Trace & Action-Replay / File Rollback Engine.
//!
//! Stores plain-text Live-Trace entries (`Goal -> Chosen Step -> Tool/Command -> Result`)
//! and pre-modification file snapshots in SQLite (`%APPDATA%\Noda\noda.db`), enabling
//! 1-click file rollback with unified diffs.

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use similar::TextDiff;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceEntry {
    pub id: String,
    pub chat_id: String,
    pub turn_id: String,
    pub goal: String,
    pub chosen_step: String,
    pub tool_name: String,
    pub command_or_args: String,
    pub result_summary: String,
    pub status: String, // "running" | "ok" | "blocked" | "error" | "rolled_back"
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileSnapshotRecord {
    pub id: String,
    pub trace_id: String,
    pub file_path: String,
    pub existed_before: bool,
    pub unified_diff: String,
    pub rolled_back: bool,
    pub created_at: DateTime<Utc>,
}

pub struct ReplayStore {
    conn: Connection,
    snapshots_dir: PathBuf,
}

impl ReplayStore {
    pub fn open(data_dir: impl AsRef<Path>) -> anyhow::Result<Self> {
        let base = data_dir.as_ref();
        fs::create_dir_all(base)?;
        let snapshots_dir = base.join("snapshots");
        fs::create_dir_all(&snapshots_dir)?;

        let conn = Connection::open(base.join("noda.db"))?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS trace_entries (
                id TEXT PRIMARY KEY,
                chat_id TEXT NOT NULL,
                turn_id TEXT NOT NULL,
                goal TEXT NOT NULL,
                chosen_step TEXT NOT NULL,
                tool_name TEXT NOT NULL,
                command_or_args TEXT NOT NULL,
                result_summary TEXT NOT NULL,
                status TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS file_snapshots (
                id TEXT PRIMARY KEY,
                trace_id TEXT NOT NULL,
                file_path TEXT NOT NULL,
                existed_before INTEGER NOT NULL,
                backup_file TEXT,
                unified_diff TEXT NOT NULL,
                rolled_back INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );
            ",
        )?;

        Ok(Self {
            conn,
            snapshots_dir,
        })
    }

    pub fn record_trace(&self, entry: &TraceEntry) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO trace_entries
             (id, chat_id, turn_id, goal, chosen_step, tool_name, command_or_args, result_summary, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                entry.id,
                entry.chat_id,
                entry.turn_id,
                entry.goal,
                entry.chosen_step,
                entry.tool_name,
                entry.command_or_args,
                entry.result_summary,
                entry.status,
                entry.created_at.to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn list_traces_for_chat(&self, chat_id: &str) -> anyhow::Result<Vec<TraceEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, chat_id, turn_id, goal, chosen_step, tool_name, command_or_args, result_summary, status, created_at
             FROM trace_entries WHERE chat_id = ?1 ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![chat_id], |row| {
            let ts: String = row.get(9)?;
            Ok(TraceEntry {
                id: row.get(0)?,
                chat_id: row.get(1)?,
                turn_id: row.get(2)?,
                goal: row.get(3)?,
                chosen_step: row.get(4)?,
                tool_name: row.get(5)?,
                command_or_args: row.get(6)?,
                result_summary: row.get(7)?,
                status: row.get(8)?,
                created_at: DateTime::parse_from_rfc3339(&ts)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
            })
        })?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Snapshot a file before modification, write `new_content`, compute unified diff, and store rollback record.
    pub fn snapshot_and_apply_write(
        &self,
        trace_id: &str,
        target_path: impl AsRef<Path>,
        new_content: &str,
    ) -> anyhow::Result<FileSnapshotRecord> {
        let path = target_path.as_ref();
        let snap_id = format!("snap_{}", Uuid::new_v4().simple());
        let existed_before = path.exists();
        let old_content = if existed_before {
            fs::read_to_string(path).unwrap_or_default()
        } else {
            String::new()
        };

        let backup_file = if existed_before {
            let bpath = self.snapshots_dir.join(format!("{}.bak", snap_id));
            fs::copy(path, &bpath)?;
            Some(bpath.to_string_lossy().to_string())
        } else {
            None
        };

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, new_content)?;

        let diff = TextDiff::from_lines(old_content.as_str(), new_content)
            .unified_diff()
            .header("before", "after")
            .to_string();

        let now = Utc::now();
        self.conn.execute(
            "INSERT INTO file_snapshots
             (id, trace_id, file_path, existed_before, backup_file, unified_diff, rolled_back, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)",
            params![
                snap_id,
                trace_id,
                path.to_string_lossy().to_string(),
                if existed_before { 1 } else { 0 },
                backup_file,
                diff,
                now.to_rfc3339(),
            ],
        )?;

        Ok(FileSnapshotRecord {
            id: snap_id,
            trace_id: trace_id.to_string(),
            file_path: path.to_string_lossy().to_string(),
            existed_before,
            unified_diff: diff,
            rolled_back: false,
            created_at: now,
        })
    }

    /// Rollback a recorded file change back to its exact pre-edit state.
    pub fn rollback_snapshot(&self, snapshot_id: &str) -> anyhow::Result<String> {
        let (file_path, existed_before, backup_file, rolled_back): (String, i32, Option<String>, i32) =
            self.conn.query_row(
                "SELECT file_path, existed_before, backup_file, rolled_back FROM file_snapshots WHERE id = ?1",
                params![snapshot_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;

        if rolled_back != 0 {
            return Ok(file_path);
        }

        let target = PathBuf::from(&file_path);
        if existed_before != 0 {
            if let Some(bak) = backup_file {
                fs::copy(bak, &target)?;
            }
        } else if target.exists() {
            fs::remove_file(&target)?;
        }

        self.conn.execute(
            "UPDATE file_snapshots SET rolled_back = 1 WHERE id = ?1",
            params![snapshot_id],
        )?;
        Ok(file_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn snapshots_computes_diff_and_rolls_back_file_cleanly() {
        let dir = tempdir().unwrap();
        let store = ReplayStore::open(dir.path().join("appdata")).unwrap();
        let sample = dir.path().join("workspace").join("hello.txt");
        fs::create_dir_all(sample.parent().unwrap()).unwrap();
        fs::write(&sample, "line1\nline2\n").unwrap();

        let rec = store
            .snapshot_and_apply_write("trace_1", &sample, "line1\nline2_modified\n")
            .unwrap();
        assert!(rec.existed_before);
        assert!(rec.unified_diff.contains("-line2"));
        assert!(rec.unified_diff.contains("+line2_modified"));
        assert_eq!(fs::read_to_string(&sample).unwrap(), "line1\nline2_modified\n");

        store.rollback_snapshot(&rec.id).unwrap();
        assert_eq!(fs::read_to_string(&sample).unwrap(), "line1\nline2\n");
    }

    #[test]
    fn rollback_removes_newly_created_file() {
        let dir = tempdir().unwrap();
        let store = ReplayStore::open(dir.path().join("appdata")).unwrap();
        let created = dir.path().join("new_file.txt");

        let rec = store
            .snapshot_and_apply_write("trace_2", &created, "brand new")
            .unwrap();
        assert!(!rec.existed_before);
        assert!(created.exists());

        store.rollback_snapshot(&rec.id).unwrap();
        assert!(!created.exists());
    }
}
