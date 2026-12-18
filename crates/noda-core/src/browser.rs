//! Real Native Chrome DevTools Protocol (CDP) Browser Automation Engine.
//!
//! Controls the user's real installed Microsoft Edge or Google Chrome (zero extra 300 MB
//! Chromium download required) over local CDP WebSocket (`127.0.0.1:<port>`).
//!
//! - On Windows desktop: launches a **visible** browser window with a persistent Noda profile
//!   (`%APPDATA%\Noda\browser-profile`) so tabs STAY OPEN for the user to see and use!
//! - Automatically enforces `SafeBrowsingFilter` before every navigation.
//! - Wraps untrusted page text through `web_security::isolate_untrusted_content`.

use crate::web_security::{isolate_untrusted_content, SafeBrowsingFilter};
use anyhow::{anyhow, Context};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::time::sleep;
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserPageSummary {
    pub url: String,
    pub title: String,
    pub consent_wall_detected: bool,
    pub links: Vec<BrowserLink>,
    pub buttons: Vec<String>,
    pub text_preview: String,
    pub isolated_notice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserLink {
    pub text: String,
    pub href: String,
}

#[derive(Debug, Clone)]
pub struct CdpBrowser {
    debug_port: u16,
    profile_dir: PathBuf,
    headless: bool,
    http: reqwest::Client,
    safe_browsing: SafeBrowsingFilter,
    next_id: std::sync::Arc<AtomicU64>,
}

impl CdpBrowser {
    pub fn new(profile_dir: impl AsRef<Path>, debug_port: u16, headless: bool) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(20))
            .build()
            .expect("reqwest client");
        Self {
            debug_port,
            profile_dir: profile_dir.as_ref().to_path_buf(),
            headless,
            http,
            safe_browsing: SafeBrowsingFilter::new(),
            next_id: std::sync::Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn debug_port(&self) -> u16 {
        self.debug_port
    }

    /// Locate an installed Chromium-based browser (Edge, Chrome, Brave) on Windows/Linux/macOS.
    pub fn find_browser_executable() -> Option<PathBuf> {
        if let Ok(custom) = std::env::var("NODA_BROWSER_BIN") {
            let p = PathBuf::from(custom);
            if p.exists() {
                return Some(p);
            }
        }

        #[cfg(target_os = "windows")]
        {
            let local_app = std::env::var("LOCALAPPDATA").unwrap_or_default();
            let candidates = [
                r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".to_string(),
                r"C:\Program Files\Microsoft\Edge\Application\msedge.exe".to_string(),
                r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
                r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe".to_string(),
                format!(r"{}\Google\Chrome\Application\chrome.exe", local_app),
                format!(r"{}\BraveSoftware\Brave-Browser\Application\brave.exe", local_app),
            ];
            for c in candidates {
                let p = PathBuf::from(&c);
                if p.exists() {
                    return Some(p);
                }
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            for c in [
                "/usr/bin/google-chrome",
                "/usr/bin/google-chrome-stable",
                "/usr/bin/chromium",
                "/usr/bin/chromium-browser",
                "/usr/bin/microsoft-edge",
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
                "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            ] {
                let p = PathBuf::from(c);
                if p.exists() {
                    return Some(p);
                }
            }
        }
        None
    }

    /// Ensure a CDP-enabled browser instance is running on `self.debug_port`, launching one if needed.
    pub async fn ensure_launched(&self) -> anyhow::Result<()> {
        if self.is_cdp_ready().await {
            return Ok(());
        }

        let exe = Self::find_browser_executable().ok_or_else(|| {
            anyhow!(
                "No Chromium browser (Microsoft Edge or Google Chrome) found. Install Edge or Chrome, or set NODA_BROWSER_BIN."
            )
        })?;

        std::fs::create_dir_all(&self.profile_dir)?;

        let mut cmd = Command::new(&exe);
        cmd.arg(format!("--remote-debugging-port={}", self.debug_port))
            .arg(format!("--user-data-dir={}", self.profile_dir.display()))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-background-timer-throttling")
            .arg("--window-size=1366,900");

        if self.headless {
            cmd.arg("--headless=new")
                .arg("--disable-gpu")
                .arg("--no-sandbox");
        }

        cmd.arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        cmd.spawn()
            .with_context(|| format!("Failed to launch browser {:?}", exe))?;

        for _ in 0..40 {
            if self.is_cdp_ready().await {
                return Ok(());
            }
            sleep(Duration::from_millis(250)).await;
        }
        Err(anyhow!(
            "Browser launched ({:?}) but CDP port {} did not become ready in time.",
            exe,
            self.debug_port
        ))
    }

    async fn is_cdp_ready(&self) -> bool {
        self.http
            .get(format!("http://127.0.0.1:{}/json/version", self.debug_port))
            .timeout(Duration::from_millis(600))
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    }

    /// Return the WebSocket debugger URL of the active page tab (creating a new tab if none exists).
    async fn active_page_ws_url(&self) -> anyhow::Result<String> {
        self.ensure_launched().await?;
        let targets: Vec<Value> = self
            .http
            .get(format!("http://127.0.0.1:{}/json/list", self.debug_port))
            .send()
            .await?
            .json()
            .await?;

        if let Some(ws) = targets
            .iter()
            .find(|t| t.get("type").and_then(|v| v.as_str()) == Some("page"))
            .and_then(|t| t.get("webSocketDebuggerUrl").and_then(|v| v.as_str()))
        {
            return Ok(ws.to_string());
        }

        // Create a fresh tab if none exist
        let created: Value = self
            .http
            .put(format!(
                "http://127.0.0.1:{}/json/new?about:blank",
                self.debug_port
            ))
            .send()
            .await?
            .json()
            .await?;
        created
            .get("webSocketDebuggerUrl")
            .and_then(|v| v.as_str())
            .map(String::from)
            .ok_or_else(|| anyhow!("CDP target missing webSocketDebuggerUrl"))
    }

    /// Send a single CDP JSON-RPC command over WebSocket and await its matching response.
    async fn cdp_call(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        let ws_url = self.active_page_ws_url().await?;
        let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url)
            .await
            .with_context(|| format!("Failed to connect CDP WebSocket {}", ws_url))?;

        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let req = json!({
            "id": id,
            "method": method,
            "params": params
        });
        ws.send(Message::Text(req.to_string().into())).await?;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_secs(15), ws.next()).await {
                Ok(Some(Ok(Message::Text(txt)))) => {
                    if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                        if v.get("id").and_then(|i| i.as_u64()) == Some(id) {
                            let _ = ws.close(None).await;
                            if let Some(err) = v.get("error") {
                                anyhow::bail!("CDP {} error: {}", method, err);
                            }
                            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
                        }
                    }
                }
                Ok(Some(Ok(_))) => continue,
                Ok(Some(Err(e))) => anyhow::bail!("CDP websocket error: {}", e),
                Ok(None) => anyhow::bail!("CDP websocket closed unexpectedly"),
                Err(_) => anyhow::bail!("CDP {} timed out", method),
            }
        }
        anyhow::bail!("CDP {} exceeded deadline", method)
    }

    /// Evaluate JavaScript in the live active browser tab (supports `async` / Promises).
    pub async fn eval_js(&self, expression: &str) -> anyhow::Result<Value> {
        let wrapped = format!(
            "(async () => {{ {} }})()",
            expression
        );
        let res = self
            .cdp_call(
                "Runtime.evaluate",
                json!({
                    "expression": wrapped,
                    "awaitPromise": true,
                    "returnByValue": true
                }),
            )
            .await?;

        if let Some(exc) = res.get("exceptionDetails") {
            let desc = exc
                .pointer("/exception/description")
                .and_then(|s| s.as_str())
                .or_else(|| exc.get("text").and_then(|s| s.as_str()))
                .unwrap_or("JS evaluation exception");
            anyhow::bail!("JavaScript error: {}", desc);
        }

        Ok(res
            .pointer("/result/value")
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// Navigate the live visible tab to `url`, enforce Safe Browsing, wait for hydration, and return summary.
    pub async fn open_url(&self, raw_url: &str) -> anyhow::Result<BrowserPageSummary> {
        let normalized = if raw_url.contains("://") {
            raw_url.trim().to_string()
        } else {
            format!("https://{}", raw_url.trim())
        };

        let safety = self.safe_browsing.check_url(&normalized, false);
        if !safety.allowed {
            anyhow::bail!(
                "{}",
                safety
                    .reason
                    .unwrap_or_else(|| "Blocked by Noda Safe Browsing Filter.".into())
            );
        }

        let _ = self.cdp_call("Page.enable", json!({})).await;
        let _ = self.cdp_call("Page.bringToFront", json!({})).await;
        let _ = self
            .cdp_call("Page.navigate", json!({ "url": safety.normalized_url }))
            .await?;

        // Wait for document readyState === complete + SPA settle (e.g. YouTube Polymer/Lit rendering)
        for _ in 0..30 {
            sleep(Duration::from_millis(300)).await;
            if let Ok(state) = self
                .eval_js("return document.readyState;")
                .await
            {
                if state.as_str() == Some("complete") {
                    break;
                }
            }
        }
        // Give dynamic JS apps (YouTube, GitHub, etc.) 1.2s to render cards
        sleep(Duration::from_millis(1200)).await;

        self.get_page_summary().await
    }

    /// Click an element by CSS selector OR visible text / aria-label in the active tab.
    pub async fn click(&self, selector_or_text: &str) -> anyhow::Result<Value> {
        let target_json = serde_json::to_string(selector_or_text)?;
        let script = format!(
            r#"
            const target = {target_json};
            let el = null;
            try {{ el = document.querySelector(target); }} catch (_) {{}}
            if (!el) {{
                const needle = target.toLowerCase().trim();
                const candidates = Array.from(document.querySelectorAll('button, a, [role="button"], input[type="submit"]'));
                el = candidates.find(node => {{
                    const txt = (node.innerText || node.textContent || '').toLowerCase().trim();
                    const aria = (node.getAttribute('aria-label') || '').toLowerCase().trim();
                    return txt === needle || aria === needle || txt.includes(needle) || aria.includes(needle);
                }});
            }}
            if (!el) return {{ clicked: false, error: 'Element not found: ' + target }};
            el.scrollIntoView({{ block: 'center' }});
            el.click();
            return {{
                clicked: true,
                tag: el.tagName,
                text: (el.innerText || el.getAttribute('aria-label') || '').trim().slice(0, 120),
                url: location.href
            }};
            "#
        );
        let res = self.eval_js(&script).await?;
        sleep(Duration::from_millis(1000)).await;
        Ok(res)
    }

    /// Type text into an input field matching CSS selector.
    pub async fn type_text(&self, selector: &str, text: &str, press_enter: bool) -> anyhow::Result<Value> {
        let sel_json = serde_json::to_string(selector)?;
        let txt_json = serde_json::to_string(text)?;
        let script = format!(
            r#"
            const el = document.querySelector({sel_json});
            if (!el) return {{ ok: false, error: 'Input not found: ' + {sel_json} }};
            el.focus();
            el.value = {txt_json};
            el.dispatchEvent(new Event('input', {{ bubbles: true }}));
            el.dispatchEvent(new Event('change', {{ bubbles: true }}));
            if ({press_enter}) {{
                el.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Enter', code: 'Enter', keyCode: 13, bubbles: true }}));
                if (el.form) el.form.submit();
            }}
            return {{ ok: true, tag: el.tagName }};
            "#
        );
        let res = self.eval_js(&script).await?;
        if press_enter {
            sleep(Duration::from_millis(1000)).await;
        }
        Ok(res)
    }

    /// Extract structured URL, title, links, buttons, and safe isolated text preview of current tab.
    pub async fn get_page_summary(&self) -> anyhow::Result<BrowserPageSummary> {
        let script = r#"
            const url = location.href;
            const title = document.title || '';
            const consentWall =
                url.includes('consent.youtube.com') ||
                url.includes('consent.google.com') ||
                /before you continue to youtube/i.test(document.body?.innerText || '');

            const seenHref = new Set();
            const links = [];
            for (const a of Array.from(document.querySelectorAll('a[href]'))) {
                const href = a.href;
                if (!href || href.startsWith('javascript:') || seenHref.has(href)) continue;
                const text = (a.innerText || a.getAttribute('title') || a.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim();
                if (!text && !href.includes('/watch?v=')) continue;
                seenHref.add(href);
                links.push({ text: text.slice(0, 120), href });
                if (links.length >= 30) break;
            }

            const buttons = Array.from(document.querySelectorAll('button, [role="button"], input[type="submit"]'))
                .map(b => (b.innerText || b.getAttribute('aria-label') || b.value || '').replace(/\s+/g, ' ').trim())
                .filter(Boolean)
                .slice(0, 20);

            const textPreview = (document.body?.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 2500);
            return { url, title, consentWall, links, buttons, textPreview };
        "#;

        let val = self.eval_js(script).await?;
        let url = val.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let title = val.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let consent_wall_detected = val
            .get("consentWall")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let links: Vec<BrowserLink> = val
            .get("links")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let buttons: Vec<String> = val
            .get("buttons")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let raw_text = val
            .get("textPreview")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        // Isolate untrusted external webpage content against indirect prompt injection
        let isolated = isolate_untrusted_content(&url, raw_text);

        Ok(BrowserPageSummary {
            url,
            title,
            consent_wall_detected,
            links,
            buttons,
            text_preview: isolated.wrapped_payload,
            isolated_notice: if isolated.suspicious {
                format!(
                    "Prompt-injection signals neutralized: {:?}",
                    isolated.injection_signals_detected
                )
            } else {
                "Page content isolated as untrusted data.".into()
            },
        })
    }
}
