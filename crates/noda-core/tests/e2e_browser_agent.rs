//! End-to-End Integration Test for Real CDP Chrome Automation + Real Ollama Wire Protocol.
//!
//! Spins up:
//!   1. A realistic 12-video YouTube-like web server (complete with a GDPR consent gate
//!      and per-video like counts where Video #6 among the first 9 has the most likes, while
//!      Video #11 has even more likes to verify the "only look at the first 9 videos" rule!).
//!   2. A local mock Ollama `/api/version` + `/api/tags` + `/api/ps` + `/api/chat` server
//!      driving real multi-turn tool calls.
//!   3. Real headless Chrome via `CdpBrowser` (when Chrome/Edge is available on the host).

use noda_core::agent::{execute_agent_turn, AgentRunRequest, AgentRuntimeContext, RunControl};
use noda_core::browser::CdpBrowser;
use noda_core::guard::SecurityGuard;
use noda_core::vault::EphemeralVault;
use serde_json::{json, Value};
use std::sync::Arc;
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_http_server(
    handler: impl Fn(String, String) -> (String, String) + Send + Sync + 'static,
) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handler = Arc::new(handler);

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let h = handler.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65536];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let raw = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = raw.lines().next().unwrap_or("");
                let path = first_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .to_string();
                let body = raw
                    .split_once("\r\n\r\n")
                    .map(|(_, b)| b.to_string())
                    .unwrap_or_default();

                let (content_type, resp_body) = h(path, body);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    content_type,
                    resp_body.len(),
                    resp_body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });

    port
}

#[tokio::test]
async fn real_cdp_browser_solves_first_9_youtube_videos_most_likes_and_stays_on_winner() {
    if CdpBrowser::find_browser_executable().is_none() {
        eprintln!("Skipping live CDP test: no Chrome/Edge binary installed on runner");
        return;
    }

    // 1. Spawn realistic YouTube-like site with consent wall + 12 videos (Video #6 = 482,100 likes = winner among first 9; Video #11 = 999,999 likes = outside first 9!)
    let likes_by_id: Vec<(&str, &str, u64)> = vec![
        ("vid1", "Rust Async Deep Dive", 12_400),
        ("vid2", "Blender 5.0 Stylized Scene", 54_200),
        ("vid3", "Roblox Studio Pathfinding", 89_000),
        ("vid4", "Local LLMs on 8GB VRAM", 132_500),
        ("vid5", "Building Windows Agents", 41_800),
        ("vid6", "OpenClaw Multi-Agent Demo", 482_100), // WINNER IN FIRST 9
        ("vid7", "Tauri v2 Performance", 73_900),
        ("vid8", "Mechanical Keyboards 2026", 19_300),
        ("vid9", "Quick TypeScript Tricks", 28_600),
        ("vid10", "Video Ten Ignored", 510_000),
        ("vid11", "Video Eleven Ignored", 999_999),
        ("vid12", "Video Twelve Ignored", 800_000),
    ];
    let videos_clone = likes_by_id.clone();

    let yt_port = spawn_http_server(move |path, _body| {
        if path == "/" {
            let cards: String = videos_clone
                .iter()
                .map(|(id, title, _)| {
                    format!(
                        r#"<div class="yt-card"><a id="video-title" href="/watch?v={id}">{title}</a></div>"#
                    )
                })
                .collect();
            let html = format!(
                r#"<!doctype html><html><head><title>YouTube</title></head><body>
                <div id="consent-modal">
                    <p>Before you continue to YouTube</p>
                    <button id="reject-btn" onclick="document.getElementById('consent-modal').remove(); document.getElementById('feed').style.display='block';">Reject all</button>
                </div>
                <main id="feed" style="display:none">{cards}</main>
                </body></html>"#
            );
            ("text/html; charset=utf-8".into(), html)
        } else if let Some(vid) = path.strip_prefix("/watch?v=") {
            let (title, likes) = videos_clone
                .iter()
                .find(|(id, _, _)| *id == vid)
                .map(|(_, t, l)| (*t, *l))
                .unwrap_or(("Unknown", 0));
            let html = format!(
                r#"<!doctype html><html><head><title>{title} - YouTube</title></head><body>
                <h1>{title}</h1>
                <button aria-label="like this video along with {likes} other people">{likes}</button>
                <script>window.ytInitialData = {{ videoId: "{vid}", title: "{title}", likeCount: {likes} }};</script>
                </body></html>"#
            );
            ("text/html; charset=utf-8".into(), html)
        } else {
            ("text/plain".into(), "not found".into())
        }
    })
    .await;

    let yt_home = format!("http://127.0.0.1:{}/", yt_port);
    let yt_home_for_ollama = yt_home.clone();

    // 2. Spawn local Ollama wire-protocol server driving real tool calls against our CDP browser
    let turn_counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let tc = turn_counter.clone();
    let ollama_port = spawn_http_server(move |path, body| {
        if path == "/api/version" {
            return ("application/json".into(), r#"{"version":"0.9.4"}"#.into());
        }
        if path == "/api/tags" {
            return (
                "application/json".into(),
                r#"{"models":[{"name":"qwen3.5:9b"}]}"#.into(),
            );
        }
        if path == "/api/ps" {
            return ("application/json".into(), r#"{"models":[]}"#.into());
        }
        if path == "/api/chat" {
            let step = tc.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let parsed_req: Value = serde_json::from_str(&body).unwrap_or_default();
            let last_tool_msg = parsed_req["messages"]
                .as_array()
                .and_then(|arr| arr.last())
                .and_then(|m| m["content"].as_str())
                .unwrap_or("");

            let resp = match step {
                0 => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "browser_open_url",
                                "arguments": { "url": yt_home_for_ollama }
                            }
                        }]
                    }
                }),
                1 => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "browser_click",
                                "arguments": { "target": "Reject all" }
                            }
                        }]
                    }
                }),
                2 => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "browser_eval_js",
                                "arguments": {
                                    "script": r#"
                                        const links = Array.from(document.querySelectorAll('a[href*="/watch?v="]')).slice(0, 9);
                                        const results = [];
                                        for (const a of links) {
                                            const html = await (await fetch(a.href)).text();
                                            const m = html.match(/likeCount:\s*(\d+)/);
                                            results.push({ title: a.textContent.trim(), url: a.href, likes: m ? Number(m[1]) : 0 });
                                        }
                                        results.sort((a, b) => b.likes - a.likes);
                                        return { inspectedCount: results.length, winner: results[0], all: results };
                                    "#
                                }
                            }
                        }]
                    }
                }),
                3 => {
                    let tool_val: Value = serde_json::from_str(last_tool_msg).unwrap_or_default();
                    let winner_url = tool_val["winner"]["url"]
                        .as_str()
                        .unwrap_or("")
                        .to_string();
                    json!({
                        "model": "qwen3.5:9b",
                        "done": true,
                        "message": {
                            "role": "assistant",
                            "content": "",
                            "tool_calls": [{
                                "function": {
                                    "name": "browser_open_url",
                                    "arguments": { "url": winner_url }
                                }
                            }]
                        }
                    })
                }
                _ => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "Inspected the first 9 homepage videos and stayed on the video with the most likes: **OpenClaw Multi-Agent Demo** (`vid6`, 482,100 likes)."
                    }
                }),
            };
            return ("application/json".into(), resp.to_string());
        }
        ("text/plain".into(), "404".into())
    })
    .await;

    // 3. Execute real agent turn against real Chrome CDP!
    let tmp = tempdir().unwrap();
    // Pick a dedicated random free port for test Chrome CDP
    let cdp_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let cdp_port = cdp_listener.local_addr().unwrap().port();
    drop(cdp_listener);

    let browser = CdpBrowser::new(tmp.path().join("chrome-profile"), cdp_port, true);
    let ctx = AgentRuntimeContext {
        user_data_dir: tmp.path().join("appdata"),
        browser: browser.clone(),
        guard: SecurityGuard::new(),
        vault: Arc::new(EphemeralVault::new()),
        control: RunControl::default(),
    };

    let result = execute_agent_turn(
        &ctx,
        AgentRunRequest {
            chat_id: "test-yt-chat".into(),
            prompt: "Open a new youtube page and look for the video with the most likes on the homepage of youtube only look at the first 9 videos and stay on the video with the most likes".into(),
            model: "qwen3.5:9b".into(),
            ollama_base_url: format!("http://127.0.0.1:{}", ollama_port),
            keep_alive: "5m".into(),
            memory_context: String::new(),
            dry_run: false,
            max_steps: 10,
        },
        |_| {},
    )
    .await;

    assert!(result.ok, "Expected real agent execution to succeed: {:?}", result);
    assert_eq!(result.traces.len(), 4);
    assert_eq!(result.traces[0].tool_name, "browser_open_url");
    assert_eq!(result.traces[1].tool_name, "browser_click");
    assert_eq!(result.traces[2].tool_name, "browser_eval_js");
    assert_eq!(result.traces[3].tool_name, "browser_open_url");

    // Verify the REAL Chrome browser is currently staying on vid6 (482,100 likes), NOT vid11 (999,999 likes)!
    let final_page = browser.get_page_summary().await.unwrap();
    assert!(
        final_page.url.ends_with("/watch?v=vid6"),
        "Expected Chrome to stay on /watch?v=vid6, got {}",
        final_page.url
    );
    assert!(final_page.title.contains("OpenClaw Multi-Agent Demo"));
}

#[tokio::test]
async fn agent_never_fakes_success_when_ollama_is_offline() {
    let tmp = tempdir().unwrap();
    let ctx = AgentRuntimeContext {
        user_data_dir: tmp.path().join("appdata"),
        browser: CdpBrowser::new(tmp.path().join("p"), 19222, true),
        guard: SecurityGuard::new(),
        vault: Arc::new(EphemeralVault::new()),
        control: RunControl::default(),
    };

    let result = execute_agent_turn(
        &ctx,
        AgentRunRequest {
            chat_id: "offline-test".into(),
            prompt: "Open YouTube".into(),
            model: "qwen3.5:9b".into(),
            ollama_base_url: "http://127.0.0.1:19999".into(),
            keep_alive: "5m".into(),
            memory_context: String::new(),
            dry_run: false,
            max_steps: 5,
        },
        |_| {},
    )
    .await;

    assert!(!result.ok);
    assert!(result.ollama_offline);
    assert!(result.reply.contains("Ollama Is Not Running"));
}
