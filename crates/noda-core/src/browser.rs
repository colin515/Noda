//! Real Native Chrome DevTools Protocol (CDP) Browser Automation Engine.
//!
//! - Prefers an already-open Chromium browser (Chrome / Brave / Edge) or defaults to
//!   **Google Chrome FIRST** (`chrome.exe`) when no browser is open (falling back to Brave/Edge
//!   only if Chrome is not installed).
//! - Automatically accepts multi-language cookie banners (German + English: "Alle akzeptieren",
//!   "Accept all", "Akzeptieren", "Zustimmen", "Einverstanden", "I agree", etc.) across top
//!   document, open Shadow DOM, same-origin iframes, AND cross-origin consent iframes via CDP
//!   `Page.getFrameTree` + `Page.createIsolatedWorld`!
//! - Enforces `SafeBrowsingFilter` before every navigation and isolates untrusted page text.

use crate::desktop;
use crate::web_security::{isolate_untrusted_content, SafeBrowsingFilter};
use anyhow::{anyhow, Context};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::time::sleep;
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserPageSummary {
    pub url: String,
    pub title: String,
    pub consent_wall_detected: bool,
    pub cookies_auto_accepted: bool,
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
    use_isolated_profile: std::sync::Arc<AtomicBool>,
    http: reqwest::Client,
    safe_browsing: SafeBrowsingFilter,
    next_id: std::sync::Arc<AtomicU64>,
}

/// Build Google Chrome launch arguments.
/// - When `use_isolated_profile == false` (default for desktop app): opens the user's REAL private
///   Google Chrome profile (never passes `--user-data-dir`!) with all logins, bookmarks & tabs intact.
/// - When `use_isolated_profile == true`: launches an isolated debug profile with CDP enabled.
pub fn build_chrome_launch_args(
    use_isolated_profile: bool,
    debug_port: u16,
    profile_dir: &Path,
    headless: bool,
    initial_url: &str,
) -> Vec<String> {
    if !use_isolated_profile {
        return vec![
            "--force-renderer-accessibility".to_string(),
            initial_url.to_string(),
        ];
    }

    let mut args = vec![
        format!("--remote-debugging-port={}", debug_port),
        format!("--user-data-dir={}", profile_dir.display()),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
        "--disable-background-timer-throttling".to_string(),
        "--window-size=1366,900".to_string(),
    ];
    if headless {
        args.push("--headless=new".to_string());
        args.push("--disable-gpu".to_string());
        args.push("--no-sandbox".to_string());
    }
    args.push(initial_url.to_string());
    args
}

/// Ordered candidate browser paths on Windows: Google Chrome FIRST, then Brave, then Edge.
pub fn windows_browser_candidates(local_app_data: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "chrome",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
        ),
        (
            "chrome",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe".to_string(),
        ),
        (
            "chrome",
            format!(r"{}\Google\Chrome\Application\chrome.exe", local_app_data),
        ),
        (
            "brave",
            r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe".to_string(),
        ),
        (
            "brave",
            format!(
                r"{}\BraveSoftware\Brave-Browser\Application\brave.exe",
                local_app_data
            ),
        ),
        (
            "msedge",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".to_string(),
        ),
        (
            "msedge",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe".to_string(),
        ),
    ]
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
            // Desktop app passes headless=false -> defaults to FALSE (user's real private Chrome profile!).
            // Automated headless E2E tests pass headless=true -> uses isolated temp profile cleanly.
            use_isolated_profile: std::sync::Arc::new(AtomicBool::new(headless)),
            http,
            safe_browsing: SafeBrowsingFilter::new(),
            next_id: std::sync::Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn set_use_isolated_profile(&self, isolated: bool) {
        self.use_isolated_profile.store(isolated, Ordering::SeqCst);
    }

    pub fn uses_isolated_profile(&self) -> bool {
        self.use_isolated_profile.load(Ordering::SeqCst)
    }

    pub async fn is_cdp_connected(&self) -> bool {
        self.is_cdp_ready().await
    }

    pub fn debug_port(&self) -> u16 {
        self.debug_port
    }

    /// Locate the best installed Chromium browser:
    /// - Respects `NODA_BROWSER_BIN` override.
    /// - On Windows: prefers an already-running browser (Chrome > Brave > Edge); if none is
    ///   running, defaults to **Google Chrome FIRST**, falling back to Brave then Edge.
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
            let candidates = windows_browser_candidates(&local_app);

            // Check if a supported browser is already open and match it first
            if let Ok(out) = Command::new("tasklist").args(["/FO", "CSV", "/NH"]).output() {
                let txt = String::from_utf8_lossy(&out.stdout).to_lowercase();
                for preferred in ["chrome.exe", "brave.exe", "msedge.exe"] {
                    if txt.contains(preferred) {
                        let key = preferred.trim_end_matches(".exe");
                        for (kind, path) in &candidates {
                            if *kind == key {
                                let p = PathBuf::from(path);
                                if p.exists() {
                                    return Some(p);
                                }
                            }
                        }
                    }
                }
            }

            // Default: Google Chrome FIRST, then Brave, then Edge
            for (_kind, path) in candidates {
                let p = PathBuf::from(&path);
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
                "/usr/bin/brave-browser",
                "/usr/bin/microsoft-edge",
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
                "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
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
                "No Chromium browser (Google Chrome, Brave, or Microsoft Edge) found. Install Google Chrome or set NODA_BROWSER_BIN."
            )
        })?;

        std::fs::create_dir_all(&self.profile_dir)?;

        let mut cmd = Command::new(&exe);
        for arg in build_chrome_launch_args(
            true,
            self.debug_port,
            &self.profile_dir,
            self.headless,
            "about:blank",
        ) {
            cmd.arg(arg);
        }
        cmd.stdin(Stdio::null())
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

    async fn should_use_cdp(&self) -> bool {
        self.uses_isolated_profile() || self.is_cdp_ready().await
    }

    async fn open_url_in_private_chrome(&self, url: &str) -> anyhow::Result<BrowserPageSummary> {
        let exe = Self::find_browser_executable().ok_or_else(|| {
            anyhow!(
                "No Chromium browser (Google Chrome, Brave, or Microsoft Edge) found. Install Google Chrome or set NODA_BROWSER_BIN."
            )
        })?;

        let mut cmd = Command::new(&exe);
        for arg in build_chrome_launch_args(false, self.debug_port, &self.profile_dir, false, url) {
            cmd.arg(arg);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        cmd.spawn()
            .with_context(|| format!("Failed to open URL in real private Chrome {:?}", exe))?;

        sleep(Duration::from_millis(1800)).await;
        let _ = desktop::focus_window("Chrome");
        let cookie_res = desktop::browser_uia_accept_cookies(true)
            .unwrap_or_else(|_| json!({ "accepted": false }));
        let cookies_auto_accepted = cookie_res
            .get("accepted")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if cookies_auto_accepted {
            sleep(Duration::from_millis(700)).await;
        }

        let mut summary = self.get_page_summary_via_uia(url);
        summary.cookies_auto_accepted = cookies_auto_accepted;
        Ok(summary)
    }

    fn get_page_summary_via_uia(&self, fallback_url: &str) -> BrowserPageSummary {
        let raw = desktop::browser_uia_page_summary().unwrap_or_else(|_| json!({}));
        let url = raw
            .get("url")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback_url)
            .to_string();
        let title = raw
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("Google Chrome")
            .to_string();
        let buttons: Vec<String> = raw
            .get("buttons")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let raw_text = raw
            .get("text_preview")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let lower_txt = raw_text.to_lowercase();
        let consent_wall_detected =
            lower_txt.contains("alle akzeptieren") || lower_txt.contains("accept all cookies");
        let isolated = isolate_untrusted_content(&url, raw_text);

        BrowserPageSummary {
            url,
            title,
            consent_wall_detected,
            cookies_auto_accepted: false,
            links: vec![],
            buttons,
            text_preview: isolated.wrapped_payload,
            isolated_notice: "Using your real private Google Chrome profile (no separate debug profile).".into(),
        }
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

    /// Evaluate JavaScript in the main frame (supports `async` / Promises).
    pub async fn eval_js(&self, expression: &str) -> anyhow::Result<Value> {
        if !self.should_use_cdp().await {
            return Ok(json!({
                "ok": false,
                "mode": "real_private_chrome",
                "note": "Using your real private Google Chrome profile (no separate debug profile). Use browser_click, browser_type, browser_get_page, desktop_inspect_ui, or desktop_screenshot — or turn on 'Use separate isolated Chrome debug profile' in Settings if you need raw JS injection."
            }));
        }
        self.eval_js_in_context(expression, None).await
    }

    async fn eval_js_in_context(
        &self,
        expression: &str,
        context_id: Option<u64>,
    ) -> anyhow::Result<Value> {
        let wrapped = format!("(async () => {{ {} }})()", expression);
        let mut params = json!({
            "expression": wrapped,
            "awaitPromise": true,
            "returnByValue": true
        });
        if let Some(cid) = context_id {
            params["contextId"] = json!(cid);
        }

        let res = self.cdp_call("Runtime.evaluate", params).await?;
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

    /// Collect all frame IDs (including cross-origin iframes) from CDP `Page.getFrameTree`.
    async fn list_all_frame_ids(&self) -> Vec<String> {
        let Ok(tree) = self.cdp_call("Page.getFrameTree", json!({})).await else {
            return vec![];
        };
        let mut out = Vec::new();
        fn walk(node: &Value, acc: &mut Vec<String>) {
            if let Some(id) = node.pointer("/frame/id").and_then(|v| v.as_str()) {
                acc.push(id.to_string());
            }
            if let Some(children) = node.get("childFrames").and_then(|v| v.as_array()) {
                for ch in children {
                    walk(ch, acc);
                }
            }
        }
        if let Some(root) = tree.get("frameTree") {
            walk(root, &mut out);
        }
        out
    }

    /// Automatically detect and click German & English cookie consent accept buttons across
    /// the main document, open Shadow DOM roots, same-origin iframes, AND cross-origin iframes!
    pub async fn accept_cookies(&self) -> anyhow::Result<Value> {
        if !self.should_use_cdp().await {
            return desktop::browser_uia_accept_cookies(true);
        }
        let cookie_js = r#"
            const ACCEPT_EXACT = [
                'alle akzeptieren', 'accept all', 'akzeptieren', 'zustimmen', 'einverstanden',
                'alle cookies akzeptieren', 'accept all cookies', 'i agree', 'agree',
                'allow all', 'allow all cookies', 'accept', 'ja, ich stimme zu',
                'ich stimme zu', 'alles akzeptieren', 'accept & continue', 'agree & continue',
                'ok, verstanden', 'got it'
            ];
            const DIRECT_SELECTORS = [
                '#onetrust-accept-btn-handler',
                '#CybotCookiebotDialogBodyLevelButtonLevelOptinAllowAll',
                'button[data-testid="uc-accept-all-button"]',
                'button[aria-label*="Accept all" i]',
                'button[aria-label*="Alle akzeptieren" i]',
                'button[title*="Accept all" i]',
                'button[title*="Alle akzeptieren" i]',
                'form[action*="consent"] button[type="submit"]',
                'form[action*="consent"] input[type="submit"]'
            ];

            function collectAllClickable(root, acc) {
                if (!root) return;
                const nodes = root.querySelectorAll
                    ? root.querySelectorAll('button, [role="button"], input[type="submit"], input[type="button"], a[role="button"]')
                    : [];
                for (const n of nodes) acc.push(n);
                const all = root.querySelectorAll ? root.querySelectorAll('*') : [];
                for (const el of all) {
                    if (el.shadowRoot) collectAllClickable(el.shadowRoot, acc);
                    if (el.tagName === 'IFRAME') {
                        try {
                            if (el.contentDocument) collectAllClickable(el.contentDocument, acc);
                        } catch (_) {}
                    }
                }
            }

            function isVisible(el) {
                const r = el.getBoundingClientRect();
                const style = window.getComputedStyle(el);
                return r.width > 8 && r.height > 8 && style.visibility !== 'hidden' && style.display !== 'none';
            }

            // 1. Direct well-known CMP selectors
            for (const sel of DIRECT_SELECTORS) {
                const el = document.querySelector(sel);
                if (el && isVisible(el)) {
                    el.click();
                    return { accepted: true, matched: sel, text: (el.innerText || el.value || '').trim().slice(0, 80) };
                }
            }

            // 2. Deep text / aria-label scan across main DOM + Shadow DOM + same-origin iframes
            const clickables = [];
            collectAllClickable(document, clickables);
            for (const el of clickables) {
                if (!isVisible(el)) continue;
                const label = (el.innerText || el.textContent || el.value || el.getAttribute('aria-label') || '')
                    .replace(/\s+/g, ' ').trim().toLowerCase();
                if (!label || label.length > 50) continue;
                if (ACCEPT_EXACT.some(tok => label === tok || label.startsWith(tok + ' ') || label.includes('alle akzeptieren') || label.includes('accept all'))) {
                    el.scrollIntoView({ block: 'center' });
                    el.click();
                    return { accepted: true, matched: 'text', text: label.slice(0, 80) };
                }
            }
            return { accepted: false };
        "#;

        // Try top frame first (covers top doc + shadow DOM + same-origin iframes)
        if let Ok(res) = self.eval_js(cookie_js).await {
            if res.get("accepted").and_then(|v| v.as_bool()) == Some(true) {
                sleep(Duration::from_millis(900)).await;
                return Ok(res);
            }
        }

        // Try cross-origin child frames (e.g., Sourcepoint / OneTrust / Consent iframes) via CDP isolated world
        let frame_ids = self.list_all_frame_ids().await;
        for fid in frame_ids.into_iter().skip(1) {
            if let Ok(world) = self
                .cdp_call(
                    "Page.createIsolatedWorld",
                    json!({ "frameId": fid, "worldName": "noda_cookie_world" }),
                )
                .await
            {
                if let Some(cid) = world.get("executionContextId").and_then(|v| v.as_u64()) {
                    if let Ok(res) = self.eval_js_in_context(cookie_js, Some(cid)).await {
                        if res.get("accepted").and_then(|v| v.as_bool()) == Some(true) {
                            sleep(Duration::from_millis(900)).await;
                            return Ok(res);
                        }
                    }
                }
            }
        }

        Ok(json!({ "accepted": false }))
    }

    /// Navigate the live visible tab to `url`, enforce Safe Browsing, wait for hydration,
    /// automatically accept cookie banners, and return a structured summary.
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

        if !self.should_use_cdp().await {
            return self.open_url_in_private_chrome(&safety.normalized_url).await;
        }

        let _ = self.cdp_call("Page.enable", json!({})).await;
        let _ = self.cdp_call("Page.bringToFront", json!({})).await;
        let _ = self
            .cdp_call("Page.navigate", json!({ "url": safety.normalized_url }))
            .await?;

        for _ in 0..30 {
            sleep(Duration::from_millis(250)).await;
            if let Ok(state) = self.eval_js("return document.readyState;").await {
                if state.as_str() == Some("complete") {
                    break;
                }
            }
        }
        sleep(Duration::from_millis(1000)).await;

        // Auto-accept multi-language cookie banners (German & English, including Shadow DOM & iframes)
        let cookie_res = self.accept_cookies().await.unwrap_or_else(|_| json!({ "accepted": false }));
        let cookies_auto_accepted = cookie_res
            .get("accepted")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        if cookies_auto_accepted {
            // Wait briefly for redirect / page reload after consent acceptance
            sleep(Duration::from_millis(900)).await;
        }

        let mut summary = self.get_page_summary().await?;
        summary.cookies_auto_accepted = cookies_auto_accepted;
        Ok(summary)
    }

    /// Click an element by CSS selector OR visible text / aria-label across main DOM, Shadow DOM, and iframes.
    pub async fn click(&self, selector_or_text: &str) -> anyhow::Result<Value> {
        if !self.should_use_cdp().await {
            return desktop::browser_uia_click(selector_or_text, true);
        }
        let target_json = serde_json::to_string(selector_or_text)?;
        let script = format!(
            r#"
            const target = {target_json};
            function searchRoot(root) {{
                if (!root) return null;
                try {{
                    const direct = root.querySelector ? root.querySelector(target) : null;
                    if (direct) return direct;
                }} catch (_) {{}}
                const needle = target.toLowerCase().trim();
                const candidates = root.querySelectorAll
                    ? Array.from(root.querySelectorAll('button, a, [role="button"], input[type="submit"], input[type="button"], [tabindex]'))
                    : [];
                const hit = candidates.find(node => {{
                    const txt = (node.innerText || node.textContent || node.value || '').replace(/\s+/g, ' ').toLowerCase().trim();
                    const aria = (node.getAttribute('aria-label') || node.getAttribute('title') || '').toLowerCase().trim();
                    return txt === needle || aria === needle || txt.includes(needle) || aria.includes(needle);
                }});
                if (hit) return hit;
                const all = root.querySelectorAll ? root.querySelectorAll('*') : [];
                for (const el of all) {{
                    if (el.shadowRoot) {{
                        const found = searchRoot(el.shadowRoot);
                        if (found) return found;
                    }}
                    if (el.tagName === 'IFRAME') {{
                        try {{
                            if (el.contentDocument) {{
                                const found = searchRoot(el.contentDocument);
                                if (found) return found;
                            }}
                        }} catch (_) {{}}
                    }}
                }}
                return null;
            }}

            const el = searchRoot(document);
            if (!el) return {{ clicked: false, error: 'Element not found: ' + target }};
            el.scrollIntoView({{ block: 'center' }});
            el.click();
            return {{
                clicked: true,
                tag: el.tagName,
                text: (el.innerText || el.getAttribute('aria-label') || el.value || '').trim().slice(0, 120),
                url: location.href
            }};
            "#
        );
        let res = self.eval_js(&script).await?;
        sleep(Duration::from_millis(900)).await;
        Ok(res)
    }

    /// Type text into an input field matching CSS selector OR placeholder/aria-label/name/type.
    pub async fn type_text(&self, selector: &str, text: &str, press_enter: bool) -> anyhow::Result<Value> {
        if !self.should_use_cdp().await {
            return desktop::browser_uia_type(selector, text, press_enter, true);
        }
        let sel_json = serde_json::to_string(selector)?;
        let txt_json = serde_json::to_string(text)?;
        let script = format!(
            r#"
            const sel = {sel_json};
            let el = null;
            try {{ el = document.querySelector(sel); }} catch (_) {{}}
            if (!el) {{
                const needle = sel.toLowerCase().trim();
                const inputs = Array.from(document.querySelectorAll('input, textarea, [contenteditable="true"]'));
                el = inputs.find(n => {{
                    const ph = (n.getAttribute('placeholder') || '').toLowerCase();
                    const ar = (n.getAttribute('aria-label') || '').toLowerCase();
                    const nm = (n.getAttribute('name') || '').toLowerCase();
                    const tp = (n.getAttribute('type') || '').toLowerCase();
                    return ph.includes(needle) || ar.includes(needle) || nm.includes(needle) || tp === needle;
                }});
            }}
            if (!el) return {{ ok: false, error: 'Input not found: ' + sel }};
            el.focus();
            if (el.isContentEditable) {{
                el.textContent = {txt_json};
            }} else {{
                const proto = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value')
                    || Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, 'value');
                if (proto && proto.set) proto.set.call(el, {txt_json});
                else el.value = {txt_json};
            }}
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
            sleep(Duration::from_millis(900)).await;
        }
        Ok(res)
    }

    /// Extract structured URL, title, links, buttons, and safe isolated text preview of current tab.
    pub async fn get_page_summary(&self) -> anyhow::Result<BrowserPageSummary> {
        if !self.should_use_cdp().await {
            return Ok(self.get_page_summary_via_uia(""));
        }
        let script = r#"
            const url = location.href;
            const title = document.title || '';
            const bodyTxt = (document.body?.innerText || '');
            const consentWall =
                url.includes('consent.youtube.com') ||
                url.includes('consent.google.com') ||
                /before you continue to youtube|bevor sie zu youtube weitergehen|alle akzeptieren|accept all cookies/i.test(bodyTxt);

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

            const textPreview = bodyTxt.replace(/\s+/g, ' ').trim().slice(0, 2500);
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

        let isolated = isolate_untrusted_content(&url, raw_text);

        Ok(BrowserPageSummary {
            url,
            title,
            consent_wall_detected,
            cookies_auto_accepted: false,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_browser_priority_prefers_google_chrome_over_edge() {
        let list = windows_browser_candidates(r"C:\Users\User\AppData\Local");
        assert_eq!(list[0].0, "chrome");
        assert!(list[0].1.to_lowercase().contains("chrome.exe"));
        let chrome_idx = list.iter().position(|(k, _)| *k == "chrome").unwrap();
        let edge_idx = list.iter().position(|(k, _)| *k == "msedge").unwrap();
        assert!(chrome_idx < edge_idx);
    }

    #[test]
    fn real_private_chrome_mode_never_passes_separate_user_data_dir() {
        let profile = PathBuf::from("/tmp/noda-browser-profile");
        let real_args = build_chrome_launch_args(false, 9222, &profile, false, "https://www.youtube.com");
        assert!(
            !real_args.iter().any(|a| a.starts_with("--user-data-dir")),
            "Private Chrome mode must NEVER pass --user-data-dir, got: {:?}",
            real_args
        );
        assert!(
            !real_args.iter().any(|a| a.starts_with("--remote-debugging-port")),
            "Private Chrome mode must not force isolated debug port"
        );
        assert!(real_args.contains(&"https://www.youtube.com".to_string()));

        let iso_args = build_chrome_launch_args(true, 9222, &profile, false, "about:blank");
        assert!(iso_args.iter().any(|a| a.starts_with("--user-data-dir=")));
        assert!(iso_args.iter().any(|a| a == "--remote-debugging-port=9222"));
    }

    #[test]
    fn new_cdp_browser_defaults_to_real_private_profile_for_desktop_app() {
        let b = CdpBrowser::new("/tmp/p", 9222, false);
        assert!(!b.uses_isolated_profile());
        b.set_use_isolated_profile(true);
        assert!(b.uses_isolated_profile());

        let headless_test = CdpBrowser::new("/tmp/p", 9223, true);
        assert!(headless_test.uses_isolated_profile());
    }
}
