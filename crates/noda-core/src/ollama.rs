//! Real Native Ollama HTTP Client (`http://127.0.0.1:11434`, strictly NO `/v1`).
//!
//! Supports live health checks, installed/running model queries, streaming model pulls,
//! VRAM unload (`keep_alive: 0`), and native `/api/chat` tool-calling for local models
//! like `qwen3.5:9b`, `qwen3.5:4b`, `qwen3:8b`, etc.

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaStatus {
    pub reachable: bool,
    pub base_url: String,
    pub version: Option<String>,
    pub installed_models: Vec<String>,
    pub running_models: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaPullProgress {
    pub model: String,
    pub status: String,
    pub completed: u64,
    pub total: u64,
    pub percent: f32,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaToolFunctionCall {
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaToolCall {
    pub function: OllamaToolFunctionCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaChatMessage {
    pub role: String,
    #[serde(default)]
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<OllamaToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaChatResponse {
    pub model: String,
    pub message: OllamaChatMessage,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub eval_count: Option<u64>,
    #[serde(default)]
    pub eval_duration: Option<u64>,
}

#[derive(Clone)]
pub struct OllamaClient {
    base_url: String,
    http: reqwest::Client,
}

impl OllamaClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        let cleaned = base_url
            .into()
            .trim()
            .trim_end_matches('/')
            .trim_end_matches("/v1")
            .trim_end_matches("/V1")
            .to_string();
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(300))
            .build()
            .expect("reqwest client build");
        Self {
            base_url: if cleaned.is_empty() {
                "http://127.0.0.1:11434".into()
            } else {
                cleaned
            },
            http,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Query real Ollama health, version, installed models (`/api/tags`), and loaded models (`/api/ps`).
    pub async fn status(&self) -> OllamaStatus {
        let ver_resp = self
            .http
            .get(format!("{}/api/version", self.base_url))
            .timeout(Duration::from_secs(3))
            .send()
            .await;

        let version = match ver_resp {
            Ok(r) if r.status().is_success() => r
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("version").and_then(|s| s.as_str()).map(String::from)),
            Ok(r) => {
                return OllamaStatus {
                    reachable: false,
                    base_url: self.base_url.clone(),
                    version: None,
                    installed_models: vec![],
                    running_models: vec![],
                    error: Some(format!("Ollama returned HTTP {}", r.status())),
                }
            }
            Err(e) => {
                return OllamaStatus {
                    reachable: false,
                    base_url: self.base_url.clone(),
                    version: None,
                    installed_models: vec![],
                    running_models: vec![],
                    error: Some(format!("Cannot reach Ollama at {}: {}", self.base_url, e)),
                }
            }
        };

        let installed_models = match self
            .http
            .get(format!("{}/api/tags", self.base_url))
            .timeout(Duration::from_secs(4))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("models").and_then(|m| m.as_array()).cloned())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|m| m.get("name").and_then(|n| n.as_str()).map(String::from))
                .collect(),
            _ => vec![],
        };

        let running_models = match self
            .http
            .get(format!("{}/api/ps", self.base_url))
            .timeout(Duration::from_secs(4))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("models").and_then(|m| m.as_array()).cloned())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|m| m.get("name").and_then(|n| n.as_str()).map(String::from))
                .collect(),
            _ => vec![],
        };

        OllamaStatus {
            reachable: true,
            base_url: self.base_url.clone(),
            version,
            installed_models,
            running_models,
            error: None,
        }
    }

    /// Check if `requested_model` is installed (matches exact tag or `:latest` alias).
    pub fn has_model(installed: &[String], requested: &str) -> bool {
        let req = requested.trim().to_lowercase();
        installed.iter().any(|m| {
            let ml = m.to_lowercase();
            ml == req || ml == format!("{}:latest", req) || format!("{}:latest", ml) == req
        })
    }

    /// Stream-pull an Ollama model (`POST /api/pull`), invoking `on_progress` on each chunk.
    pub async fn pull_model<F>(&self, model: &str, mut on_progress: F) -> anyhow::Result<()>
    where
        F: FnMut(OllamaPullProgress),
    {
        let resp = self
            .http
            .post(format!("{}/api/pull", self.base_url))
            .timeout(Duration::from_secs(3600))
            .json(&json!({ "name": model, "stream": true }))
            .send()
            .await?;

        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("Ollama pull failed: {}", body);
        }

        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk?;
            buf.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(nl) = buf.find('\n') {
                let line = buf[..nl].trim().to_string();
                buf.drain(..=nl);
                if line.is_empty() {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
                        anyhow::bail!("Ollama pull error: {}", err);
                    }
                    let status = v
                        .get("status")
                        .and_then(|s| s.as_str())
                        .unwrap_or("downloading")
                        .to_string();
                    let completed = v.get("completed").and_then(|n| n.as_u64()).unwrap_or(0);
                    let total = v.get("total").and_then(|n| n.as_u64()).unwrap_or(0);
                    let percent = if total > 0 {
                        ((completed as f32) / (total as f32) * 100.0).min(100.0)
                    } else if status == "success" {
                        100.0
                    } else {
                        0.0
                    };
                    on_progress(OllamaPullProgress {
                        model: model.to_string(),
                        done: status == "success",
                        status,
                        completed,
                        total,
                        percent,
                    });
                }
            }
        }
        Ok(())
    }

    /// Unload a model from VRAM immediately (`keep_alive: 0`).
    pub async fn unload_model(&self, model: &str) -> anyhow::Result<()> {
        let _ = self
            .http
            .post(format!("{}/api/generate", self.base_url))
            .json(&json!({ "model": model, "prompt": "", "keep_alive": 0 }))
            .send()
            .await?;
        Ok(())
    }

    /// Execute one real native Ollama `/api/chat` turn with structured JSON tool definitions.
    pub async fn chat_with_tools(
        &self,
        model: &str,
        messages: &[OllamaChatMessage],
        tools: &[Value],
        keep_alive: &str,
    ) -> anyhow::Result<OllamaChatResponse> {
        let body = json!({
            "model": model,
            "messages": messages,
            "tools": tools,
            "stream": false,
            "think": false,
            "keep_alive": keep_alive,
            "options": {
                "temperature": 0.1,
                "num_ctx": 16384
            }
        });

        let resp = self
            .http
            .post(format!("{}/api/chat", self.base_url))
            .json(&body)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            anyhow::bail!("Ollama /api/chat failed (HTTP {}): {}", status, err_text);
        }

        let mut parsed: OllamaChatResponse = resp.json().await?;
        // Fallback: if model returned raw JSON tool call inside content instead of structured tool_calls
        if parsed
            .message
            .tool_calls
            .as_ref()
            .map(|t| t.is_empty())
            .unwrap_or(true)
        {
            if let Some(recovered) = try_extract_text_tool_calls(&parsed.message.content) {
                parsed.message.tool_calls = Some(recovered);
            }
        }
        Ok(parsed)
    }

    /// Execute one native Ollama `/api/chat` turn returning structured JSON (`format: "json"`).
    pub async fn chat_json(
        &self,
        model: &str,
        messages: &[OllamaChatMessage],
        keep_alive: &str,
    ) -> anyhow::Result<Value> {
        let body = json!({
            "model": model,
            "messages": messages,
            "format": "json",
            "stream": false,
            "think": false,
            "keep_alive": keep_alive,
            "options": {
                "temperature": 0.1,
                "num_ctx": 8192
            }
        });

        let resp = self
            .http
            .post(format!("{}/api/chat", self.base_url))
            .json(&body)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            anyhow::bail!("Ollama /api/chat (json) failed (HTTP {}): {}", status, err_text);
        }

        let parsed: OllamaChatResponse = resp.json().await?;
        let raw = parsed.message.content.trim();
        let cleaned = raw
            .strip_prefix("```json")
            .or_else(|| raw.strip_prefix("```"))
            .map(|s| s.trim_start())
            .unwrap_or(raw);
        let cleaned = cleaned
            .strip_suffix("```")
            .map(|s| s.trim_end())
            .unwrap_or(cleaned)
            .trim();
        let val: Value = serde_json::from_str(cleaned)?;
        Ok(val)
    }
}

/// Fallback parser when a compact local model emits `<tool_call>{...}</tool_call>` or bare JSON tool call text.
pub fn try_extract_text_tool_calls(content: &str) -> Option<Vec<OllamaToolCall>> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut calls = Vec::new();
    // 1. Check Qwen-style <tool_call>...</tool_call> blocks
    let mut rest = trimmed;
    while let Some(start) = rest.find("<tool_call>") {
        let after = &rest[start + "<tool_call>".len()..];
        if let Some(end) = after.find("</tool_call>") {
            let inner = after[..end].trim();
            if let Ok(v) = serde_json::from_str::<Value>(inner) {
                if let Some(tc) = value_to_tool_call(&v) {
                    calls.push(tc);
                }
            }
            rest = &after[end + "</tool_call>".len()..];
        } else {
            break;
        }
    }
    if !calls.is_empty() {
        return Some(calls);
    }

    // 2. Check bare JSON object `{"name": "...", "arguments": {...}}`
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            if let Some(tc) = value_to_tool_call(&v) {
                return Some(vec![tc]);
            }
        }
    }
    None
}

fn value_to_tool_call(v: &Value) -> Option<OllamaToolCall> {
    let name = v.get("name")?.as_str()?.to_string();
    let args = v
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    Some(OllamaToolCall {
        function: OllamaToolFunctionCall {
            name,
            arguments: args,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_qwen_text_tool_call_fallback_cleanly() {
        let raw = r#"<tool_call>{"name": "browser_open_url", "arguments": {"url": "https://www.youtube.com/"}}</tool_call>"#;
        let parsed = try_extract_text_tool_calls(raw).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].function.name, "browser_open_url");
        assert_eq!(parsed[0].function.arguments["url"], "https://www.youtube.com/");
    }

    #[test]
    fn matches_ollama_model_tags_with_and_without_latest() {
        let list = vec!["qwen3.5:9b".into(), "qwen3:latest".into()];
        assert!(OllamaClient::has_model(&list, "qwen3.5:9b"));
        assert!(OllamaClient::has_model(&list, "qwen3"));
        assert!(!OllamaClient::has_model(&list, "qwen3.5:27b"));
    }
}
