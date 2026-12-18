//! Prompt Efficiency Pipeline.
//!
//! Optimizes prompts for compact local models (8B–9B):
//! 1. Strips conversational filler while preserving code blocks, file paths, and identifiers verbatim.
//! 2. Breaks complex multi-step requests into atomic JSON sub-steps.
//! 3. Estimates token cost & execution duration on the current local model (for Prompt Preview).
//! 4. Selects only the highest-relevance context snippets within a tight token budget.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedStep {
    pub step: usize,
    pub goal: String,
    pub tool: String,
    pub estimated_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptPlan {
    pub original_prompt: String,
    pub optimized_prompt: String,
    pub filler_chars_removed: usize,
    pub steps: Vec<PlannedStep>,
    pub estimated_input_tokens: usize,
    pub estimated_output_tokens: usize,
    pub estimated_seconds: f32,
    pub requires_preview: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextSnippet {
    pub source: String,
    pub content: String,
    pub relevance_score: f32,
}

fn filler_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(?:hey\s+noda|hi\s+noda|hello\s+noda|please\s+can\s+you|could\s+you\s+please|would\s+you\s+mind|i\s+was\s+wondering\s+if\s+you\s+could|basically|actually|kind\s+of|sort\s+of|just\s+wanted\s+to\s+ask\s+you\s+to|if\s+that\s+makes\s+sense|thank\s+you\s+so\s+much|thanks\s+in\s+advance)\b[,!.\s]*",
        )
        .unwrap()
    })
}

/// Rough token estimate (~4 chars/token for English/code mix).
pub fn estimate_tokens(text: &str) -> usize {
    let chars = text.chars().count();
    (chars + 3) / 4
}

/// Strip conversational filler outside of fenced code blocks while preserving exact intent.
pub fn compress_prompt(raw: &str) -> (String, usize) {
    let mut result = String::with_capacity(raw.len());
    let mut in_code_fence = false;

    for segment in raw.split("```") {
        if in_code_fence {
            result.push_str("```");
            result.push_str(segment);
            result.push_str("```");
        } else {
            let cleaned = filler_regex().replace_all(segment, " ");
            // Collapse redundant whitespace while keeping newlines meaningful
            let collapsed: Vec<&str> = cleaned
                .lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .collect();
            let joined = collapsed.join("\n");
            let single_spaced = joined.split_whitespace().collect::<Vec<_>>().join(" ");
            if !single_spaced.is_empty() {
                if !result.is_empty() && !result.ends_with('\n') {
                    result.push('\n');
                }
                result.push_str(&single_spaced);
            }
        }
        in_code_fence = !in_code_fence;
    }

    let final_str = if result.trim().is_empty() {
        raw.trim().to_string()
    } else {
        result.trim().to_string()
    };
    let saved = raw.len().saturating_sub(final_str.len());
    (final_str, saved)
}

fn infer_tool_for_step(step_text: &str) -> &'static str {
    let lower = step_text.to_lowercase();
    if lower.contains("browser")
        || lower.contains("website")
        || lower.contains("http")
        || lower.contains("search")
        || lower.contains("docs")
        || lower.contains("github")
    {
        "browser"
    } else if lower.contains("telegram") || lower.contains("send file") {
        "telegram"
    } else if lower.contains("mcp") {
        "mcp"
    } else if lower.contains("open ")
        || lower.contains("click")
        || lower.contains("paste")
        || lower.contains("blender")
        || lower.contains("roblox")
        || lower.contains("antigravity")
    {
        "desktop_uia"
    } else if lower.contains("run ")
        || lower.contains("build")
        || lower.contains("test")
        || lower.contains("install")
        || lower.contains("powershell")
        || lower.contains("terminal")
    {
        "shell"
    } else if lower.contains("file")
        || lower.contains("edit")
        || lower.contains("patch")
        || lower.contains("write")
        || lower.contains("refactor")
    {
        "apply_patch"
    } else {
        "reasoning"
    }
}

/// Decompose a user prompt into atomic JSON sub-steps and estimate local execution time.
pub fn build_prompt_plan(
    raw_prompt: &str,
    tokens_per_sec: f32,
    always_run_immediately: bool,
) -> PromptPlan {
    let (optimized, filler_removed) = compress_prompt(raw_prompt);

    // Split multi-step instructions on explicit connectors (", then ", " and then ", numbered lines, "; ")
    let splitter = Regex::new(r"(?i)(?:\s*(?:,\s*then|;\s*then|\band\s+then\b|->|;)\s*|\n\s*\d+[\.\)]\s*)").unwrap();
    let parts: Vec<String> = splitter
        .split(&optimized)
        .map(|s| s.trim().trim_start_matches("then ").trim().to_string())
        .filter(|s| s.len() > 2)
        .collect();

    let raw_steps = if parts.is_empty() {
        vec![optimized.clone()]
    } else {
        parts
    };

    let steps: Vec<PlannedStep> = raw_steps
        .into_iter()
        .enumerate()
        .map(|(i, goal)| {
            let tool = infer_tool_for_step(&goal).to_string();
            let est_out = if tool == "reasoning" { 180 } else { 140 };
            PlannedStep {
                step: i + 1,
                goal,
                tool,
                estimated_tokens: est_out,
            }
        })
        .collect();

    let estimated_input_tokens = estimate_tokens(&optimized).max(16);
    let estimated_output_tokens: usize = steps.iter().map(|s| s.estimated_tokens).sum();
    let tps = tokens_per_sec.max(5.0);
    // Include small per-step tool latency (0.8s) + local generation time
    let estimated_seconds =
        ((estimated_output_tokens as f32) / tps) + (steps.len() as f32 * 0.8);

    let requires_preview = !always_run_immediately && (steps.len() >= 2 || estimated_input_tokens > 180);

    PromptPlan {
        original_prompt: raw_prompt.to_string(),
        optimized_prompt: optimized,
        filler_chars_removed: filler_removed,
        steps,
        estimated_input_tokens,
        estimated_output_tokens,
        estimated_seconds: (estimated_seconds * 10.0).round() / 10.0,
        requires_preview,
    }
}

/// Inject only the most relevant context snippets within a tight token budget.
pub fn select_context_snippets(
    mut snippets: Vec<ContextSnippet>,
    token_budget: usize,
) -> Vec<ContextSnippet> {
    snippets.sort_by(|a, b| {
        b.relevance_score
            .partial_cmp(&a.relevance_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut used = 0usize;
    let mut selected = Vec::new();
    for mut s in snippets {
        let cost = estimate_tokens(&s.content);
        if used + cost <= token_budget {
            used += cost;
            selected.push(s);
        } else if token_budget.saturating_sub(used) >= 32 {
            let remaining_chars = (token_budget - used) * 4;
            s.content = s.content.chars().take(remaining_chars).collect();
            selected.push(s);
            break;
        }
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compresses_filler_and_decomposes_multistep_prompt() {
        let prompt = "Hey Noda, could you please open Antigravity, then paste the build prompt, and then verify MCP connection, thank you so much!";
        let plan = build_prompt_plan(prompt, 35.0, false);

        assert!(plan.filler_chars_removed > 20);
        assert_eq!(plan.steps.len(), 3);
        assert_eq!(plan.steps[0].tool, "desktop_uia");
        assert_eq!(plan.steps[1].tool, "desktop_uia");
        assert_eq!(plan.steps[2].tool, "mcp");
        assert!(plan.requires_preview);
        assert!(plan.estimated_seconds > 0.0);
    }

    #[test]
    fn respects_always_run_immediately_setting() {
        let plan = build_prompt_plan("open blender, then render scene", 40.0, true);
        assert!(!plan.requires_preview);
    }

    #[test]
    fn budgets_context_snippets_by_relevance() {
        let snippets = vec![
            ContextSnippet {
                source: "old.txt".into(),
                content: "a".repeat(2000),
                relevance_score: 0.2,
            },
            ContextSnippet {
                source: "hot.rs".into(),
                content: "fn important() {}".into(),
                relevance_score: 0.95,
            },
        ];
        let picked = select_context_snippets(snippets, 50);
        assert_eq!(picked[0].source, "hot.rs");
    }
}
