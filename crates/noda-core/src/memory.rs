//! Compressed Local Memory Manager.
//!
//! Persists "remember this" items into `%APPDATA%\Noda\memory\MEMORY.md` (compatible with
//! OpenClaw workspace memory) while enforcing deduplication and aggressive token-budget
//! compaction so local 8B–9B models stay fast.

use crate::pipeline::estimate_tokens;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryItem {
    pub id: String,
    pub fact: String,
    pub tags: Vec<String>,
    pub priority: u8, // 1..=5
    pub created_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryStats {
    pub total_items: usize,
    pub estimated_tokens: usize,
    pub token_budget: usize,
    pub pruned_count: usize,
}

pub struct CompressedMemoryStore {
    memory_dir: PathBuf,
    token_budget: usize,
    items: Vec<MemoryItem>,
}

impl CompressedMemoryStore {
    pub fn open(memory_dir: impl AsRef<Path>, token_budget: usize) -> anyhow::Result<Self> {
        let dir = memory_dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        let json_path = dir.join("memory_index.json");
        let items = if json_path.exists() {
            let raw = fs::read_to_string(&json_path)?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            Vec::new()
        };
        Ok(Self {
            memory_dir: dir,
            token_budget: token_budget.max(128),
            items,
        })
    }

    /// Detect if a user message contains an explicit "remember this" instruction.
    pub fn extract_remember_request(user_message: &str) -> Option<String> {
        let lower = user_message.to_lowercase();
        for trigger in ["remember this:", "remember that ", "remember: ", "remember this "] {
            if let Some(idx) = lower.find(trigger) {
                let extracted = user_message[idx + trigger.len()..].trim();
                if !extracted.is_empty() {
                    return Some(extracted.to_string());
                }
            }
        }
        None
    }

    /// Add a new fact (deduplicating normalized duplicates), compact to token budget, and sync `MEMORY.md`.
    pub fn remember(&mut self, fact: impl Into<String>, tags: Vec<String>, priority: u8) -> anyhow::Result<MemoryStats> {
        let clean = fact.into().split_whitespace().collect::<Vec<_>>().join(" ");
        let norm_new = clean.to_lowercase();
        let now = Utc::now();

        if let Some(existing) = self.items.iter_mut().find(|i| i.fact.to_lowercase() == norm_new) {
            existing.last_used_at = now;
            existing.priority = existing.priority.max(priority.clamp(1, 5));
        } else {
            self.items.push(MemoryItem {
                id: format!("mem_{}", Uuid::new_v4().simple()),
                fact: clean,
                tags,
                priority: priority.clamp(1, 5),
                created_at: now,
                last_used_at: now,
            });
        }

        let pruned = self.compact();
        self.persist()?;
        Ok(self.stats(pruned))
    }

    pub fn remove(&mut self, id: &str) -> anyhow::Result<bool> {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        let removed = self.items.len() < before;
        if removed {
            self.persist()?;
        }
        Ok(removed)
    }

    pub fn list(&self) -> &[MemoryItem] {
        &self.items
    }

    /// Render compact memory block ready to inject before every prompt.
    pub fn render_prompt_context(&self) -> String {
        if self.items.is_empty() {
            return String::new();
        }
        let mut out = String::from("# Local Memory (Compressed)\n");
        for item in &self.items {
            out.push_str("- ");
            out.push_str(&item.fact);
            out.push('\n');
        }
        out
    }

    /// Aggressively prune lowest-priority / oldest entries until within `token_budget`.
    pub fn compact(&mut self) -> usize {
        // Keep highest priority and most recently used first
        self.items.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| b.last_used_at.cmp(&a.last_used_at))
        });

        let mut pruned = 0usize;
        while self.items.len() > 1 && estimate_tokens(&self.render_prompt_context()) > self.token_budget {
            self.items.pop();
            pruned += 1;
        }
        pruned
    }

    pub fn stats(&self, pruned_count: usize) -> MemoryStats {
        MemoryStats {
            total_items: self.items.len(),
            estimated_tokens: estimate_tokens(&self.render_prompt_context()),
            token_budget: self.token_budget,
            pruned_count,
        }
    }

    fn persist(&self) -> anyhow::Result<()> {
        let json_path = self.memory_dir.join("memory_index.json");
        fs::write(json_path, serde_json::to_string_pretty(&self.items)?)?;

        // Sync OpenClaw-compatible MEMORY.md
        let md_path = self.memory_dir.join("MEMORY.md");
        fs::write(md_path, self.render_prompt_context())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn extracts_deduplicates_and_compacts_to_token_budget() {
        let dir = tempdir().unwrap();
        let mut store = CompressedMemoryStore::open(dir.path(), 140).unwrap();

        let extracted = CompressedMemoryStore::extract_remember_request(
            "Remember this: always use pnpm instead of npm in my repos",
        );
        assert_eq!(
            extracted.as_deref(),
            Some("always use pnpm instead of npm in my repos")
        );

        // Insert many facts; compaction must keep estimated tokens <= budget
        for i in 0..20 {
            let prio = if i == 0 { 5 } else { 1 };
            store
                .remember(
                    format!("User preference number {} with extra descriptive details about workflow", i),
                    vec!["pref".into()],
                    prio,
                )
                .unwrap();
        }

        let stats = store.stats(0);
        assert!(stats.estimated_tokens <= 140);
        // Priority-5 fact must survive compaction
        assert!(store.list().iter().any(|m| m.fact.contains("number 0")));
        assert!(dir.path().join("MEMORY.md").exists());
    }
}
