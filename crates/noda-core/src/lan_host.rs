//! Zero-Password WLAN Live-View & Remote Control Server (`/host`).
//!
//! Spins up a lightweight local Wi-Fi HTTP server (bound to `0.0.0.0:<port>`, default `18890`)
//! with NO password required so phones (iOS/Android), MacBooks, and other PCs on the same WLAN
//! can view the PC screen live and take over mouse & keyboard control — featuring a prominent
//! ChatGPT-style **"Take Over Control" / "Give Back Control"** button.
//!
//! Built strictly on existing permissive dependencies (`tokio`, `serde`, `serde_json`, `base64`).

use crate::agent::RunControl;
use crate::desktop;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

pub const DEFAULT_LAN_HOST_PORT: u16 = 18890;

/// Minimal valid 1x1 dark JPEG fallback used when no native screen capture is available (e.g. headless Linux CI).
const FALLBACK_JPEG_1X1: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06, 0x05, 0x08,
    0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14, 0x0D, 0x0C, 0x0B, 0x0B, 0x0C, 0x19, 0x12,
    0x13, 0x0F, 0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A, 0x1C, 0x1C, 0x20, 0x24, 0x2E, 0x27, 0x20,
    0x22, 0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C, 0x30, 0x31, 0x34, 0x34, 0x34, 0x1F, 0x27,
    0x39, 0x3D, 0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01,
    0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00, 0x1F, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01,
    0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04,
    0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F,
    0x00, 0x7B, 0x94, 0x11, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xD9,
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LanHostStatus {
    pub running: bool,
    pub port: u16,
    pub urls: Vec<String>,
    pub primary_url: String,
    pub viewer_count: usize,
    pub user_takeover: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct LanAgentSummary {
    pub status: String,
    pub label: String,
}

struct CachedFrame {
    bytes: Vec<u8>,
    captured_at: Instant,
}

struct ViewerGuard(Arc<AtomicUsize>);
impl Drop for ViewerGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub type SummaryProvider = Arc<dyn Fn() -> LanAgentSummary + Send + Sync>;
pub type TakeoverCallback = Arc<dyn Fn(bool) + Send + Sync>;

#[derive(Clone)]
pub struct LanHostManager {
    running: Arc<AtomicBool>,
    user_takeover: Arc<AtomicBool>,
    port: Arc<AtomicU16>,
    viewer_count: Arc<AtomicUsize>,
    primary_url: Arc<Mutex<String>>,
    last_error: Arc<Mutex<Option<String>>>,
    stop_notify: Arc<Notify>,
    latest_frame: Arc<Mutex<Option<CachedFrame>>>,
    screen_size: Arc<Mutex<(u32, u32)>>,
}

impl Default for LanHostManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LanHostManager {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            user_takeover: Arc::new(AtomicBool::new(false)),
            port: Arc::new(AtomicU16::new(DEFAULT_LAN_HOST_PORT)),
            viewer_count: Arc::new(AtomicUsize::new(0)),
            primary_url: Arc::new(Mutex::new(String::new())),
            last_error: Arc::new(Mutex::new(None)),
            stop_notify: Arc::new(Notify::new()),
            latest_frame: Arc::new(Mutex::new(None)),
            screen_size: Arc::new(Mutex::new((1920, 1080))),
        }
    }

    pub fn status(&self) -> LanHostStatus {
        let running = self.running.load(Ordering::SeqCst);
        let port = self.port.load(Ordering::SeqCst);
        let primary = self
            .primary_url
            .lock()
            .ok()
            .map(|g| g.clone())
            .unwrap_or_default();
        let urls = if running && !primary.is_empty() {
            let local_url = format!("http://127.0.0.1:{port}");
            if primary == local_url {
                vec![primary.clone()]
            } else {
                vec![primary.clone(), local_url]
            }
        } else {
            Vec::new()
        };
        let error = self.last_error.lock().ok().and_then(|g| g.clone());
        LanHostStatus {
            running,
            port,
            urls,
            primary_url: primary,
            viewer_count: self.viewer_count.load(Ordering::SeqCst),
            user_takeover: self.user_takeover.load(Ordering::SeqCst),
            error,
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn stop(&self) -> LanHostStatus {
        if self.running.swap(false, Ordering::SeqCst) {
            self.user_takeover.store(false, Ordering::SeqCst);
            self.stop_notify.notify_waiters();
        }
        self.status()
    }

    /// Start the zero-password WLAN live-view & remote control server on `0.0.0.0:<port>`.
    pub async fn start(
        &self,
        requested_port: u16,
        control: RunControl,
        summary_provider: SummaryProvider,
        on_takeover: TakeoverCallback,
    ) -> anyhow::Result<LanHostStatus> {
        if self.running.load(Ordering::SeqCst) {
            return Ok(self.status());
        }

        let bind_addr = format!("0.0.0.0:{requested_port}");
        let listener = match TcpListener::bind(&bind_addr).await {
            Ok(l) => l,
            Err(_) if requested_port != 0 => {
                // Fall back to any free ephemeral port cleanly
                TcpListener::bind("0.0.0.0:0").await?
            }
            Err(e) => return Err(e.into()),
        };

        let actual_port = listener.local_addr()?.port();
        let lan_ip = detect_lan_ipv4();
        let primary = format!("http://{lan_ip}:{actual_port}");

        // Best-effort Windows Private Firewall rule so phones/MacBooks on same Wi-Fi connect immediately
        #[cfg(target_os = "windows")]
        try_allow_windows_private_firewall(actual_port);

        self.port.store(actual_port, Ordering::SeqCst);
        self.user_takeover.store(false, Ordering::SeqCst);
        self.running.store(true, Ordering::SeqCst);
        if let Ok(mut p) = self.primary_url.lock() {
            *p = primary;
        }
        if let Ok(mut e) = self.last_error.lock() {
            *e = None;
        }

        let mgr = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = mgr.stop_notify.notified() => {
                        break;
                    }
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, _peer)) => {
                                let m = mgr.clone();
                                let c = control.clone();
                                let sp = summary_provider.clone();
                                let ot = on_takeover.clone();
                                tokio::spawn(async move {
                                    let _ = handle_connection(stream, m, c, sp, ot).await;
                                });
                            }
                            Err(err) => {
                                if let Ok(mut e) = mgr.last_error.lock() {
                                    *e = Some(err.to_string());
                                }
                                break;
                            }
                        }
                    }
                }
            }
            mgr.running.store(false, Ordering::SeqCst);
        });

        Ok(self.status())
    }

    async fn get_or_capture_jpeg(&self) -> Vec<u8> {
        {
            if let Ok(guard) = self.latest_frame.lock() {
                if let Some(ref frame) = *guard {
                    if frame.captured_at.elapsed() < Duration::from_millis(320) {
                        return frame.bytes.clone();
                    }
                }
            }
        }

        let captured = tokio::task::spawn_blocking(desktop::capture_desktop_screenshot)
            .await
            .ok()
            .and_then(|r| r.ok());

        if let Some(shot) = captured {
            if shot.screen_width > 0 && shot.screen_height > 0 {
                if let Ok(mut sz) = self.screen_size.lock() {
                    *sz = (shot.screen_width, shot.screen_height);
                }
            }
            if !shot.base64_jpeg.is_empty() {
                if let Ok(bytes) =
                    base64::engine::general_purpose::STANDARD.decode(shot.base64_jpeg.trim())
                {
                    if let Ok(mut guard) = self.latest_frame.lock() {
                        *guard = Some(CachedFrame {
                            bytes: bytes.clone(),
                            captured_at: Instant::now(),
                        });
                    }
                    return bytes;
                }
            }
        }

        FALLBACK_JPEG_1X1.to_vec()
    }

    fn current_screen_size(&self) -> (u32, u32) {
        self.screen_size
            .lock()
            .map(|g| *g)
            .unwrap_or((1920, 1080))
    }
}

/// Detect the machine's primary WLAN/LAN IPv4 address using a non-transmitting UDP route probe.
pub fn detect_lan_ipv4() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip();
                if ip.is_ipv4() && !ip.is_loopback() {
                    return ip.to_string();
                }
            }
        }
    }
    "127.0.0.1".into()
}

#[cfg(target_os = "windows")]
fn try_allow_windows_private_firewall(port: u16) {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let rule = format!("Noda WLAN Live-View ({port})");
    let _ = Command::new("netsh")
        .args([
            "advfirewall",
            "firewall",
            "add",
            "rule",
            &format!("name={rule}"),
            "dir=in",
            "action=allow",
            "protocol=TCP",
            &format!("localport={port}"),
            "profile=private",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

async fn read_http_request(stream: &mut TcpStream) -> anyhow::Result<(String, String, Vec<u8>)> {
    let mut buf = Vec::with_capacity(4096);
    let mut temp = [0u8; 4096];
    let header_end;
    loop {
        let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut temp)).await??;
        if n == 0 {
            anyhow::bail!("EOF");
        }
        buf.extend_from_slice(&temp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 32_768 {
            anyhow::bail!("Headers too large");
        }
    }

    let header_str = String::from_utf8_lossy(&buf[..header_end]);
    let first_line = header_str.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_uppercase();
    let raw_target = parts.next().unwrap_or("/");
    let path = raw_target
        .split('?')
        .next()
        .unwrap_or("/")
        .to_string();

    let mut content_len = 0usize;
    for line in header_str.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse::<usize>().unwrap_or(0).min(65_536);
            }
        }
    }

    let mut body = buf[header_end..].to_vec();
    while body.len() < content_len {
        let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut temp)).await??;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&temp[..n]);
    }
    body.truncate(content_len);
    Ok((method, path, body))
}

async fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> anyhow::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await?;
    Ok(())
}

async fn write_json(stream: &mut TcpStream, status: &str, v: &Value) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec(v)?;
    write_response(stream, status, "application/json; charset=utf-8", &bytes).await
}

fn can_accept_remote_input(mgr: &LanHostManager, summary: &LanAgentSummary) -> bool {
    if mgr.user_takeover.load(Ordering::SeqCst) {
        return true;
    }
    matches!(summary.status.as_str(), "idle" | "completed" | "" | "paused")
}

async fn handle_connection(
    mut stream: TcpStream,
    mgr: LanHostManager,
    control: RunControl,
    summary_provider: SummaryProvider,
    on_takeover: TakeoverCallback,
) -> anyhow::Result<()> {
    let (method, path, body) = read_http_request(&mut stream).await?;

    if method == "OPTIONS" {
        return write_response(&mut stream, "204 No Content", "text/plain", b"").await;
    }

    match (method.as_str(), path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                LAN_HOST_HTML.as_bytes(),
            )
            .await
        }
        ("GET", "/api/state") => {
            let st = mgr.status();
            let summary = summary_provider();
            let (sw, sh) = mgr.current_screen_size();
            write_json(
                &mut stream,
                "200 OK",
                &json!({
                    "running": st.running,
                    "primary_url": st.primary_url,
                    "viewer_count": st.viewer_count,
                    "screen_w": sw,
                    "screen_h": sh,
                    "user_takeover": st.user_takeover,
                    "agent_paused": control.paused.load(Ordering::SeqCst),
                    "agent_status": summary.status,
                    "current_step_label": summary.label
                }),
            )
            .await
        }
        ("GET", "/api/frame") => {
            let bytes = mgr.get_or_capture_jpeg().await;
            write_response(&mut stream, "200 OK", "image/jpeg", &bytes).await
        }
        ("GET", "/stream") => {
            mgr.viewer_count.fetch_add(1, Ordering::SeqCst);
            let _guard = ViewerGuard(mgr.viewer_count.clone());
            let head = b"HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=frame\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
            stream.write_all(head).await?;

            while mgr.running.load(Ordering::SeqCst) {
                let bytes = mgr.get_or_capture_jpeg().await;
                let part_head = format!(
                    "--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
                    bytes.len()
                );
                if stream.write_all(part_head.as_bytes()).await.is_err() {
                    break;
                }
                if stream.write_all(&bytes).await.is_err() {
                    break;
                }
                if stream.write_all(b"\r\n").await.is_err() {
                    break;
                }
                let _ = stream.flush().await;
                tokio::select! {
                    _ = mgr.stop_notify.notified() => break,
                    _ = tokio::time::sleep(Duration::from_millis(400)) => {}
                }
            }
            Ok(())
        }
        ("POST", "/api/takeover") => {
            let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
            let want_takeover = payload
                .get("takeover")
                .and_then(|b| b.as_bool())
                .unwrap_or(!mgr.user_takeover.load(Ordering::SeqCst));
            mgr.user_takeover.store(want_takeover, Ordering::SeqCst);
            control.paused.store(want_takeover, Ordering::SeqCst);
            on_takeover(want_takeover);
            write_json(
                &mut stream,
                "200 OK",
                &json!({
                    "ok": true,
                    "user_takeover": want_takeover,
                    "agent_paused": control.paused.load(Ordering::SeqCst)
                }),
            )
            .await
        }
        ("POST", "/api/stop") => {
            control.request_abort();
            mgr.user_takeover.store(false, Ordering::SeqCst);
            on_takeover(false);
            write_json(&mut stream, "200 OK", &json!({ "ok": true, "stopped": true })).await
        }
        ("POST", "/api/steer") => {
            let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
            let msg = payload
                .get("message")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if msg.is_empty() {
                return write_json(&mut stream, "400 Bad Request", &json!({ "ok": false, "error": "Empty message" })).await;
            }
            control.push_steering(msg.clone());
            mgr.user_takeover.store(false, Ordering::SeqCst);
            on_takeover(false);
            write_json(&mut stream, "200 OK", &json!({ "ok": true, "message": msg })).await
        }
        ("POST", "/api/input/click") => {
            let summary = summary_provider();
            if !can_accept_remote_input(&mgr, &summary) {
                return write_json(
                    &mut stream,
                    "200 OK",
                    &json!({ "ok": false, "error": "Tap 'Take Over Control' first while Noda is running." }),
                )
                .await;
            }
            let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
            let nx = payload.get("nx").and_then(|v| v.as_f64()).unwrap_or(0.5).clamp(0.0, 1.0);
            let ny = payload.get("ny").and_then(|v| v.as_f64()).unwrap_or(0.5).clamp(0.0, 1.0);
            let right = payload.get("right").and_then(|v| v.as_bool()).unwrap_or(false);
            let dbl = payload.get("double").and_then(|v| v.as_bool()).unwrap_or(false);
            let (sw, sh) = mgr.current_screen_size();
            let px = (nx * sw as f64).round() as i32;
            let py = (ny * sh as f64).round() as i32;
            let res = tokio::task::spawn_blocking(move || desktop::desktop_click(px, py, right, dbl, false))
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_else(|| json!({ "clicked": false }));
            write_json(&mut stream, "200 OK", &json!({ "ok": true, "result": res })).await
        }
        ("POST", "/api/input/move") => {
            if !mgr.user_takeover.load(Ordering::SeqCst) {
                return write_json(&mut stream, "200 OK", &json!({ "ok": false })).await;
            }
            let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
            let nx = payload.get("nx").and_then(|v| v.as_f64()).unwrap_or(0.5).clamp(0.0, 1.0);
            let ny = payload.get("ny").and_then(|v| v.as_f64()).unwrap_or(0.5).clamp(0.0, 1.0);
            let (sw, sh) = mgr.current_screen_size();
            let px = (nx * sw as f64).round() as i32;
            let py = (ny * sh as f64).round() as i32;
            let _ = tokio::task::spawn_blocking(move || desktop::desktop_move_mouse(px, py)).await;
            write_json(&mut stream, "200 OK", &json!({ "ok": true })).await
        }
        ("POST", "/api/input/scroll") => {
            let summary = summary_provider();
            if !can_accept_remote_input(&mgr, &summary) {
                return write_json(&mut stream, "200 OK", &json!({ "ok": false })).await;
            }
            let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
            let delta = payload.get("delta_y").and_then(|v| v.as_i64()).unwrap_or(-240) as i32;
            let _ = tokio::task::spawn_blocking(move || desktop::desktop_scroll(delta)).await;
            write_json(&mut stream, "200 OK", &json!({ "ok": true })).await
        }
        ("POST", "/api/input/type") => {
            let summary = summary_provider();
            if !can_accept_remote_input(&mgr, &summary) {
                return write_json(
                    &mut stream,
                    "200 OK",
                    &json!({ "ok": false, "error": "Tap 'Take Over Control' first." }),
                )
                .await;
            }
            let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
            let text = payload
                .get("text")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();
            let enter = payload
                .get("press_enter")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if text.is_empty() && enter {
                let _ = tokio::task::spawn_blocking(|| desktop::desktop_hotkey("Enter")).await;
            } else if !text.is_empty() {
                let _ = tokio::task::spawn_blocking(move || desktop::desktop_type(&text, enter)).await;
            }
            write_json(&mut stream, "200 OK", &json!({ "ok": true })).await
        }
        ("POST", "/api/input/hotkey") => {
            let summary = summary_provider();
            if !can_accept_remote_input(&mgr, &summary) {
                return write_json(&mut stream, "200 OK", &json!({ "ok": false })).await;
            }
            let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
            let keys = payload
                .get("keys")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();
            if !keys.is_empty() {
                let _ = tokio::task::spawn_blocking(move || desktop::desktop_hotkey(&keys)).await;
            }
            write_json(&mut stream, "200 OK", &json!({ "ok": true })).await
        }
        _ => write_response(&mut stream, "404 Not Found", "text/plain", b"Not Found").await,
    }
}

/// Self-contained, responsive zero-password Web UI supporting iPhone/Android, MacBook, and desktop browsers.
pub const LAN_HOST_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no,viewport-fit=cover">
<title>Noda Live-View — WLAN Remote Control</title>
<style>
  :root {
    --bg: #0f1110;
    --panel: #181b19;
    --border: rgba(255,255,255,0.12);
    --green: #10b981;
    --amber: #f59e0b;
    --red: #ef4444;
    --text: #f3f4f6;
    --muted: #9ca3af;
  }
  * { box-sizing: border-box; -webkit-tap-highlight-color: transparent; }
  html, body {
    margin: 0; padding: 0; width: 100%; height: 100%;
    background: var(--bg); color: var(--text);
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
    overflow: hidden;
  }
  .app { display: flex; flex-direction: column; height: 100dvh; }
  .topbar {
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
    padding: 8px 12px; background: var(--panel); border-bottom: 1px solid var(--border);
    flex-wrap: wrap;
  }
  .brand { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .dot { width: 10px; height: 10px; border-radius: 999px; background: var(--green); flex-shrink: 0; }
  .dot.takeover { background: var(--amber); box-shadow: 0 0 10px var(--amber); }
  .dot.idle { background: #6b7280; }
  .title { font-weight: 600; font-size: 13px; white-space: nowrap; }
  .sub { font-size: 11px; color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 180px; }
  .actions { display: flex; align-items: center; gap: 6px; }
  button {
    border: 1px solid var(--border); background: #262a27; color: var(--text);
    padding: 7px 11px; border-radius: 999px; font-size: 12px; font-weight: 600;
    cursor: pointer; touch-action: manipulation; white-space: nowrap;
  }
  button:active { transform: scale(0.97); }
  .btn-takeover { background: #10a37f; border-color: #34d399; color: #fff; }
  .btn-takeover.active { background: #d97706; border-color: #fbbf24; color: #fff; }
  .btn-stop { background: #dc2626; border-color: #f87171; color: #fff; }
  .stage {
    flex: 1; display: flex; align-items: center; justify-content: center;
    background: #060707; position: relative; overflow: hidden; padding: 6px;
  }
  .frame-wrap {
    position: relative; max-width: 100%; max-height: 100%;
    border-radius: 10px; overflow: hidden;
    box-shadow: 0 0 0 2px rgba(16,185,129,0.5);
  }
  .frame-wrap.takeover { box-shadow: 0 0 0 3px var(--amber), 0 0 30px rgba(245,158,11,0.35); }
  #screen {
    display: block; max-width: 100%; max-height: calc(100dvh - 185px);
    width: auto; height: auto; user-select: none; -webkit-user-drag: none;
    touch-action: manipulation; cursor: crosshair;
  }
  .hint {
    position: absolute; top: 8px; left: 50%; transform: translateX(-50%);
    background: rgba(15,17,16,0.82); border: 1px solid var(--border);
    padding: 4px 10px; border-radius: 999px; font-size: 11px; color: #e5e7eb;
    pointer-events: none; backdrop-filter: blur(8px); white-space: nowrap;
  }
  .ripple {
    position: absolute; width: 22px; height: 22px; border-radius: 999px;
    border: 2px solid var(--amber); pointer-events: none;
    transform: translate(-50%, -50%); animation: pop 420ms ease-out forwards;
  }
  @keyframes pop { from { opacity: 1; scale: 0.5; } to { opacity: 0; scale: 2.1; } }
  .controls {
    background: var(--panel); border-top: 1px solid var(--border);
    padding: 8px 10px calc(8px + env(safe-area-inset-bottom));
    display: flex; flex-direction: column; gap: 6px;
  }
  .row { display: flex; gap: 6px; align-items: center; overflow-x: auto; }
  .chip { padding: 5px 10px; font-size: 11px; border-radius: 8px; flex-shrink: 0; }
  .chip.on { background: var(--amber); color: #111; border-color: #fbbf24; }
  input[type="text"] {
    flex: 1; min-width: 120px; padding: 8px 11px; border-radius: 10px;
    border: 1px solid var(--border); background: #101211; color: var(--text);
    font-size: 13px; outline: none;
  }
  input[type="text"]:focus { border-color: var(--green); }
  .toast { font-size: 11px; color: var(--amber); text-align: center; min-height: 14px; }
</style>
</head>
<body>
<div class="app">
  <header class="topbar">
    <div class="brand">
      <div id="dot" class="dot"></div>
      <div>
        <div class="title">Noda WLAN Live-View</div>
        <div id="statusText" class="sub">Connecting to PC...</div>
      </div>
    </div>
    <div class="actions">
      <button id="takeoverBtn" class="btn-takeover">Take Over Control</button>
      <button id="stopBtn" class="btn-stop">Stop</button>
    </div>
  </header>

  <main class="stage">
    <div id="frameWrap" class="frame-wrap">
      <div id="hint" class="hint">Live view · Tap Take Over Control to drive mouse &amp; keyboard</div>
      <img id="screen" alt="PC Live Screen" src="/stream">
    </div>
  </main>

  <footer class="controls">
    <div class="row">
      <button class="chip on" data-mode="left">Left Click</button>
      <button class="chip" data-mode="double">Double</button>
      <button class="chip" data-mode="right">Right</button>
      <button class="chip" id="scrollUp">Scroll ↑</button>
      <button class="chip" id="scrollDown">Scroll ↓</button>
      <button class="chip" data-hk="Escape">Esc</button>
      <button class="chip" data-hk="Enter">Enter</button>
      <button class="chip" data-hk="Backspace">Bksp</button>
      <button class="chip" data-hk="Tab">Tab</button>
      <button class="chip" data-hk="Ctrl+C">Ctrl+C</button>
      <button class="chip" data-hk="Ctrl+V">Ctrl+V</button>
      <button class="chip" data-hk="Alt+Tab">Alt+Tab</button>
    </div>
    <div class="row">
      <input id="kbInput" type="text" placeholder="Type onto PC (phone/MacBook keyboard)...">
      <button id="sendTypeBtn" class="chip">Type</button>
      <button id="sendEnterBtn" class="chip btn-takeover">Type+Enter</button>
    </div>
    <div class="row">
      <input id="steerInput" type="text" placeholder="Ask Noda to change or redirect task...">
      <button id="steerBtn" class="chip">Redirect</button>
    </div>
    <div id="toast" class="toast"></div>
  </footer>
</div>
<script>
(() => {
  let userTakeover = false;
  let clickMode = 'left';
  let polling = false;
  let lastMove = 0;

  const screenEl = document.getElementById('screen');
  const wrapEl = document.getElementById('frameWrap');
  const dotEl = document.getElementById('dot');
  const statusEl = document.getElementById('statusText');
  const hintEl = document.getElementById('hint');
  const takeoverBtn = document.getElementById('takeoverBtn');
  const toastEl = document.getElementById('toast');

  function flash(msg) {
    toastEl.textContent = msg;
    setTimeout(() => { if (toastEl.textContent === msg) toastEl.textContent = ''; }, 2400);
  }

  // Fallback polling for mobile Safari if MJPEG stream errors
  screenEl.onerror = () => {
    if (polling) return;
    polling = true;
    setInterval(() => {
      screenEl.src = '/api/frame?t=' + Date.now();
    }, 550);
  };

  async function post(url, data) {
    try {
      const r = await fetch(url, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(data || {})
      });
      return await r.json();
    } catch (e) {
      flash('Connection interrupted');
      return { ok: false };
    }
  }

  async function refreshState() {
    try {
      const r = await fetch('/api/state', { cache: 'no-store' });
      const s = await r.json();
      userTakeover = Boolean(s.user_takeover);
      takeoverBtn.textContent = userTakeover ? 'Give Back Control' : 'Take Over Control';
      takeoverBtn.classList.toggle('active', userTakeover);
      wrapEl.classList.toggle('takeover', userTakeover);
      dotEl.className = 'dot ' + (userTakeover ? 'takeover' : s.agent_status === 'running' ? '' : 'idle');
      statusEl.textContent = userTakeover
        ? 'You have control (Noda paused)'
        : (s.current_step_label || ('Agent: ' + (s.agent_status || 'idle')));
      hintEl.textContent = userTakeover
        ? 'You are controlling the PC · Tap Give Back Control when done'
        : 'Live view · Tap Take Over Control to drive mouse & keyboard';
    } catch (_) {
      statusEl.textContent = 'Reconnecting...';
    }
  }
  refreshState();
  setInterval(refreshState, 1500);

  takeoverBtn.onclick = async () => {
    const res = await post('/api/takeover', { takeover: !userTakeover });
    if (res.ok) refreshState();
  };

  document.getElementById('stopBtn').onclick = async () => {
    await post('/api/stop');
    flash('Stop signal sent to PC');
    refreshState();
  };

  document.querySelectorAll('[data-mode]').forEach(btn => {
    btn.onclick = () => {
      clickMode = btn.dataset.mode;
      document.querySelectorAll('[data-mode]').forEach(b => b.classList.toggle('on', b === btn));
    };
  });

  document.getElementById('scrollUp').onclick = () => post('/api/input/scroll', { delta_y: 360 });
  document.getElementById('scrollDown').onclick = () => post('/api/input/scroll', { delta_y: -360 });

  document.querySelectorAll('[data-hk]').forEach(btn => {
    btn.onclick = async () => {
      const r = await post('/api/input/hotkey', { keys: btn.dataset.hk });
      if (!r.ok) flash(r.error || 'Tap Take Over Control first');
    };
  });

  function showRipple(clientX, clientY) {
    const rect = wrapEl.getBoundingClientRect();
    const d = document.createElement('div');
    d.className = 'ripple';
    d.style.left = (clientX - rect.left) + 'px';
    d.style.top = (clientY - rect.top) + 'px';
    wrapEl.appendChild(d);
    setTimeout(() => d.remove(), 450);
  }

  screenEl.addEventListener('click', async (e) => {
    const rect = screenEl.getBoundingClientRect();
    const nx = (e.clientX - rect.left) / rect.width;
    const ny = (e.clientY - rect.top) / rect.height;
    showRipple(e.clientX, e.clientY);
    const res = await post('/api/input/click', {
      nx, ny,
      right: clickMode === 'right',
      double: clickMode === 'double'
    });
    if (!res.ok) flash(res.error || 'Tap Take Over Control first');
  });

  screenEl.addEventListener('contextmenu', async (e) => {
    e.preventDefault();
    const rect = screenEl.getBoundingClientRect();
    await post('/api/input/click', {
      nx: (e.clientX - rect.left) / rect.width,
      ny: (e.clientY - rect.top) / rect.height,
      right: true, double: false
    });
  });

  screenEl.addEventListener('mousemove', (e) => {
    if (!userTakeover) return;
    const now = Date.now();
    if (now - lastMove < 180) return;
    lastMove = now;
    const rect = screenEl.getBoundingClientRect();
    post('/api/input/move', {
      nx: (e.clientX - rect.left) / rect.width,
      ny: (e.clientY - rect.top) / rect.height
    });
  });

  screenEl.addEventListener('wheel', (e) => {
    e.preventDefault();
    post('/api/input/scroll', { delta_y: e.deltaY > 0 ? -240 : 240 });
  }, { passive: false });

  // Direct MacBook / Desktop keyboard forwarding while Take Over Control is ON
  window.addEventListener('keydown', (e) => {
    if (!userTakeover) return;
    const tag = (e.target && e.target.tagName || '').toLowerCase();
    if (tag === 'input' || tag === 'textarea') return;
    if ((e.metaKey || e.ctrlKey) && ['c','v','a','z','x'].includes(e.key.toLowerCase())) {
      e.preventDefault();
      post('/api/input/hotkey', { keys: 'Ctrl+' + e.key.toUpperCase() });
      return;
    }
    const special = { Enter: 'Enter', Escape: 'Escape', Backspace: 'Backspace', Tab: 'Tab', ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right' };
    if (special[e.key]) {
      e.preventDefault();
      post('/api/input/hotkey', { keys: special[e.key] });
      return;
    }
    if (e.key.length === 1 && !e.metaKey && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      post('/api/input/type', { text: e.key, press_enter: false });
    }
  });

  const kb = document.getElementById('kbInput');
  document.getElementById('sendTypeBtn').onclick = async () => {
    if (!kb.value) return;
    await post('/api/input/type', { text: kb.value, press_enter: false });
    kb.value = '';
  };
  document.getElementById('sendEnterBtn').onclick = async () => {
    await post('/api/input/type', { text: kb.value, press_enter: true });
    kb.value = '';
  };

  const st = document.getElementById('steerInput');
  document.getElementById('steerBtn').onclick = async () => {
    if (!st.value.trim()) return;
    const r = await post('/api/steer', { message: st.value.trim() });
    if (r.ok) { flash('Redirect sent & control returned'); st.value = ''; refreshState(); }
  };
})();
</script>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    async fn http_req_bytes(port: u16, method: &str, path: &str, body: &str) -> Vec<u8> {
        let mut sock = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        sock.write_all(req.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        sock.read_to_end(&mut resp).await.unwrap();
        resp
    }

    async fn http_req(port: u16, method: &str, path: &str, body: &str) -> String {
        let bytes = http_req_bytes(port, method, path, body).await;
        String::from_utf8(bytes).unwrap()
    }

    #[tokio::test]
    async fn lan_host_serves_ui_toggles_takeover_steers_and_stops_cleanly() {
        let mgr = LanHostManager::new();
        let control = RunControl::default();
        let takeover_seen = Arc::new(AtomicBool::new(false));
        let ts = takeover_seen.clone();

        let status = mgr
            .start(
                0,
                control.clone(),
                Arc::new(|| LanAgentSummary {
                    status: "running".into(),
                    label: "Opening Discord".into(),
                }),
                Arc::new(move |val| ts.store(val, Ordering::SeqCst)),
            )
            .await
            .unwrap();
        assert!(status.running);
        assert!(status.port > 0);

        // 1. Serves responsive zero-password Live-View HTML
        let html = http_req(status.port, "GET", "/", "").await;
        assert!(html.contains("Take Over Control"));
        assert!(html.contains("Give Back Control"));

        // 2. State JSON endpoint works
        let st_json = http_req(status.port, "GET", "/api/state", "").await;
        assert!(st_json.contains("Opening Discord"));

        // 3. Take Over Control pauses agent & flips takeover flag
        let to_on = http_req(status.port, "POST", "/api/takeover", r#"{"takeover":true}"#).await;
        assert!(to_on.contains(r#""user_takeover":true"#));
        assert!(control.paused.load(Ordering::SeqCst));
        assert!(takeover_seen.load(Ordering::SeqCst));

        // 4. Give Back Control resumes agent
        let to_off = http_req(status.port, "POST", "/api/takeover", r#"{"takeover":false}"#).await;
        assert!(to_off.contains(r#""user_takeover":false"#));
        assert!(!control.paused.load(Ordering::SeqCst));

        // 5. Steer pushes live redirect
        let steer = http_req(status.port, "POST", "/api/steer", r#"{"message":"Click blue button"}"#).await;
        assert!(steer.contains("Click blue button"));
        assert_eq!(control.drain_steering(), vec!["Click blue button".to_string()]);

        // 6. Stop triggers kill-switch abort
        let _ = http_req(status.port, "POST", "/api/stop", "").await;
        assert!(control.aborted.load(Ordering::SeqCst));

        // 7. Clean JPEG frame fallback
        let frame_resp = http_req_bytes(status.port, "GET", "/api/frame", "").await;
        let sep = frame_resp
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("HTTP header separator");
        let headers = String::from_utf8_lossy(&frame_resp[..sep]);
        assert!(headers.contains("image/jpeg"));
        let body = &frame_resp[sep + 4..];
        assert!(body.len() >= 2 && body[0] == 0xFF && body[1] == 0xD8);

        let stopped = mgr.stop();
        assert!(!stopped.running);
    }
}
