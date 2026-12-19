//! End-to-End Integration Test for Real CDP Chrome Automation + Real Ollama Wire Protocol.
//!
//! Spins up:
//!   1. A realistic 12-video YouTube-like web server (complete with a GDPR consent gate
//!      and per-video like counts where Video #6 among the first 9 has the most likes, while
//!      Video #11 has even more likes to verify the "only look at the first 9 videos" rule!).
//!   2. A local mock Ollama `/api/version` + `/api/tags` + `/api/ps` + `/api/chat` server
//!      driving real multi-turn tool calls.
//!   3. Real headless Chrome via `CdpBrowser` (when Chrome/Edge is available on the host).

use noda_core::agent::{
    execute_agent_turn, execute_agent_turn_with_events, AgentEvent, AgentRunRequest,
    AgentRuntimeContext, ChatHistoryMessage, RunControl,
};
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
            history: vec![],
            model: "qwen3.5:9b".into(),
            ollama_base_url: format!("http://127.0.0.1:{}", ollama_port),
            keep_alive: "5m".into(),
            memory_context: String::new(),
            dry_run: false,
            max_steps: 10,
            step_isolation: false,
            ignore_user_mouse: true,
            max_plan_steps: 40,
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

    let final_page = browser.get_page_summary().await.unwrap();
    assert!(
        final_page.url.ends_with("/watch?v=vid6"),
        "Expected Chrome to stay on /watch?v=vid6, got {}",
        final_page.url
    );
    assert!(final_page.title.contains("OpenClaw Multi-Agent Demo"));
}

#[tokio::test]
async fn real_chrome_auto_accepts_german_shadow_dom_cookie_banner() {
    if CdpBrowser::find_browser_executable().is_none() {
        eprintln!("Skipping live CDP cookie test: no Chrome/Edge binary installed");
        return;
    }

    let port = spawn_http_server(|_path, _body| {
        let html = r#"<!doctype html><html><head><title>German News</title></head><body>
        <div id="cmp-host"></div>
        <main id="article" style="display:none"><h1>Echter Artikel sichtbar nach Cookie-Akzeptanz</h1></main>
        <script>
            const host = document.getElementById('cmp-host');
            const shadow = host.attachShadow({ mode: 'open' });
            shadow.innerHTML = `
                <div style="padding:20px;background:#222;color:#fff">
                    <p>Bevor Sie weitergehen, akzeptieren Sie bitte Cookies.</p>
                    <button id="btn-accept" style="width:160px;height:40px">Alle akzeptieren</button>
                </div>
            `;
            shadow.getElementById('btn-accept').addEventListener('click', () => {
                host.remove();
                document.getElementById('article').style.display = 'block';
            });
        </script>
        </body></html>"#;
        ("text/html; charset=utf-8".into(), html.into())
    })
    .await;

    let tmp = tempdir().unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let cdp_port = l.local_addr().unwrap().port();
    drop(l);

    let browser = CdpBrowser::new(tmp.path().join("chrome-cookie-profile"), cdp_port, true);
    let summary = browser
        .open_url(&format!("http://127.0.0.1:{}/", port))
        .await
        .unwrap();

    assert!(
        summary.cookies_auto_accepted,
        "Expected German Shadow-DOM 'Alle akzeptieren' button to be auto-accepted"
    );
    assert!(
        summary.text_preview.contains("Echter Artikel sichtbar"),
        "Expected main article to become visible after cookie acceptance, got: {}",
        summary.text_preview
    );
}

#[tokio::test]
async fn anti_give_up_loop_nudges_model_and_preserves_conversation_history() {
    let saw_history = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let saw_history_clone = saw_history.clone();
    let step_counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let sc = step_counter.clone();

    let ollama_port = spawn_http_server(move |path, body| {
        if path == "/api/version" {
            return ("application/json".into(), r#"{"version":"0.9.4"}"#.into());
        }
        if path == "/api/tags" {
            return ("application/json".into(), r#"{"models":[{"name":"qwen3.5:9b"}]}"#.into());
        }
        if path == "/api/ps" {
            return ("application/json".into(), r#"{"models":[]}"#.into());
        }
        if path == "/api/chat" {
            let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
            if let Some(msgs) = parsed["messages"].as_array() {
                if msgs
                    .iter()
                    .any(|m| m["content"].as_str().unwrap_or("").contains("Open discord send SMT"))
                {
                    saw_history_clone.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
            let step = sc.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let resp = match step {
                // Step 0: Simulate passive refusal (like v0.2.0 bug!) -> Anti-Give-Up loop MUST nudge!
                0 => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "None of the provided tools can directly open the Discord installed Windows app."
                    }
                }),
                // Step 1: After nudge, model actually calls desktop_launch_app("Discord")
                1 => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "desktop_launch_app",
                                "arguments": { "app_name": "Discord" }
                            }
                        }]
                    }
                }),
                // Step 2: Model uses Ctrl+K Quick Switcher
                2 => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "desktop_hotkey",
                                "arguments": { "keys": "Ctrl+K" }
                            }
                        }]
                    }
                }),
                _ => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "Opened Discord and jumped to SMT via Ctrl+K."
                    }
                }),
            };
            return ("application/json".into(), resp.to_string());
        }
        ("text/plain".into(), "404".into())
    })
    .await;

    let tmp = tempdir().unwrap();
    let ctx = AgentRuntimeContext {
        user_data_dir: tmp.path().join("appdata"),
        browser: CdpBrowser::new(tmp.path().join("p"), 19333, true),
        guard: SecurityGuard::new(),
        vault: Arc::new(EphemeralVault::new()),
        control: RunControl::default(),
    };

    let result = execute_agent_turn(
        &ctx,
        AgentRunRequest {
            chat_id: "discord-history-test".into(),
            prompt: "I give you permission".into(),
            history: vec![
                ChatHistoryMessage {
                    role: "user".into(),
                    content: "Open discord send SMT a happy birthday message".into(),
                },
                ChatHistoryMessage {
                    role: "assistant".into(),
                    content: "Please confirm you want me to send that message.".into(),
                },
            ],
            model: "qwen3.5:9b".into(),
            ollama_base_url: format!("http://127.0.0.1:{}", ollama_port),
            keep_alive: "5m".into(),
            memory_context: String::new(),
            dry_run: false,
            max_steps: 8,
            step_isolation: false,
            ignore_user_mouse: true,
            max_plan_steps: 40,
        },
        |_| {},
    )
    .await;

    assert!(result.ok);
    assert!(
        saw_history.load(std::sync::atomic::Ordering::SeqCst),
        "Expected previous chat history to be sent to Ollama"
    );
    assert!(
        result.traces.iter().any(|t| t.tool_name == "noda_recovery_loop"),
        "Expected Anti-Give-Up nudge trace when model passively refused"
    );
    assert!(
        result.traces.iter().any(|t| t.tool_name == "desktop_launch_app"),
        "Expected model to invoke desktop_launch_app after recovery nudge"
    );
    assert!(result.reply.contains("Opened Discord"));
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
            history: vec![],
            model: "qwen3.5:9b".into(),
            ollama_base_url: "http://127.0.0.1:19999".into(),
            keep_alive: "5m".into(),
            memory_context: String::new(),
            dry_run: false,
            max_steps: 5,
            step_isolation: false,
            ignore_user_mouse: true,
            max_plan_steps: 40,
        },
        |_| {},
    )
    .await;

    assert!(!result.ok);
    assert!(result.ollama_offline);
    assert!(result.reply.contains("Ollama Is Not Running"));
}

#[tokio::test]
async fn long_task_step_isolated_execution_resets_context_between_steps() {
    let step2_saw_ledger = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let step2_leaked_bulky_raw = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let s2_ledger = step2_saw_ledger.clone();
    let s2_leak = step2_leaked_bulky_raw.clone();
    let call_idx = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let ci = call_idx.clone();

    let ollama_port = spawn_http_server(move |path, body| {
        if path == "/api/version" {
            return ("application/json".into(), r#"{"version":"0.9.4"}"#.into());
        }
        if path == "/api/tags" {
            return ("application/json".into(), r#"{"models":[{"name":"qwen3.5:9b"}]}"#.into());
        }
        if path == "/api/ps" {
            return ("application/json".into(), r#"{"models":[]}"#.into());
        }
        if path == "/api/chat" {
            let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
            // Planner call uses format == "json"
            if parsed.get("format").and_then(|v| v.as_str()) == Some("json") {
                let plan_json = json!({
                    "needs_clarification": false,
                    "question": "",
                    "options": [],
                    "steps": [
                        { "title": "Inspect workspace", "goal": "List workspace files", "done_criteria": "Files listed" },
                        { "title": "Confirm result", "goal": "Verify summary", "done_criteria": "Verified" }
                    ]
                });
                return (
                    "application/json".into(),
                    json!({
                        "model": "qwen3.5:9b",
                        "done": true,
                        "message": { "role": "assistant", "content": plan_json.to_string() }
                    })
                    .to_string(),
                );
            }

            let step = ci.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let resp = match step {
                // Step 1, turn 0: run shell command returning bulky raw payload
                0 => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "shell_run",
                                "arguments": { "command": "printf 'BULKY_STEP1_RAW_DATA_%.0s' $(seq 1 80)" }
                            }
                        }]
                    }
                }),
                // Step 1, turn 1: complete step 1 with concise summary
                1 => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "complete_step",
                                "arguments": { "summary": "Opened workspace cleanly", "ok": true }
                            }
                        }]
                    }
                }),
                // Step 2, turn 0: inspect incoming context to verify isolation!
                _ => {
                    let blob = body.to_string();
                    if blob.contains("Opened workspace cleanly") {
                        s2_ledger.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    if blob.contains("BULKY_STEP1_RAW_DATA") {
                        s2_leak.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    json!({
                        "model": "qwen3.5:9b",
                        "done": true,
                        "message": {
                            "role": "assistant",
                            "content": "",
                            "tool_calls": [{
                                "function": {
                                    "name": "complete_step",
                                    "arguments": { "summary": "Verified cleanly in isolated context", "ok": true }
                                }
                            }]
                        }
                    })
                }
            };
            return ("application/json".into(), resp.to_string());
        }
        ("text/plain".into(), "404".into())
    })
    .await;

    let tmp = tempdir().unwrap();
    let ctx = AgentRuntimeContext {
        user_data_dir: tmp.path().join("appdata"),
        browser: CdpBrowser::new(tmp.path().join("p"), 19444, true),
        guard: SecurityGuard::new(),
        vault: Arc::new(EphemeralVault::new()),
        control: RunControl::default(),
    };

    let mut saw_plan_event = false;
    let res = execute_agent_turn_with_events(
        &ctx,
        AgentRunRequest {
            chat_id: "isolated-long-task".into(),
            prompt: "Inspect workspace files, then verify summary".into(),
            history: vec![],
            model: "qwen3.5:9b".into(),
            ollama_base_url: format!("http://127.0.0.1:{ollama_port}"),
            keep_alive: "5m".into(),
            memory_context: String::new(),
            dry_run: false,
            max_steps: 10,
            step_isolation: true,
            ignore_user_mouse: true,
            max_plan_steps: 40,
        },
        |ev| {
            if let AgentEvent::PlanUpdate(steps) = ev {
                if steps.len() == 2 {
                    saw_plan_event = true;
                }
            }
        },
    )
    .await;

    assert!(res.ok);
    assert!(saw_plan_event, "Expected PlanUpdate event for 2-step plan");
    assert!(
        step2_saw_ledger.load(std::sync::atomic::Ordering::SeqCst),
        "Expected Step 2 to see Step 1's concise summary ledger"
    );
    assert!(
        !step2_leaked_bulky_raw.load(std::sync::atomic::Ordering::SeqCst),
        "Expected Step 2 NOT to receive Step 1's bulky raw tool output"
    );
    assert!(res.reply.contains("Completed 2 Isolated Steps"));
}

#[tokio::test]
async fn ask_user_tool_pauses_until_answered_and_continues_task() {
    let saw_answer_in_ollama = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let saw_ans = saw_answer_in_ollama.clone();
    let call_idx = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let ci = call_idx.clone();

    let ollama_port = spawn_http_server(move |path, body| {
        if path == "/api/version" {
            return ("application/json".into(), r#"{"version":"0.9.4"}"#.into());
        }
        if path == "/api/tags" {
            return ("application/json".into(), r#"{"models":[{"name":"qwen3.5:9b"}]}"#.into());
        }
        if path == "/api/ps" {
            return ("application/json".into(), r#"{"models":[]}"#.into());
        }
        if path == "/api/chat" {
            let step = ci.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let resp = match step {
                0 => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "ask_user",
                                "arguments": {
                                    "question": "Which friend should I message?",
                                    "options": ["SMT", "Alex"]
                                }
                            }
                        }]
                    }
                }),
                _ => {
                    if body.contains("Alex") && body.contains("user_answer") {
                        saw_ans.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    json!({
                        "model": "qwen3.5:9b",
                        "done": true,
                        "message": { "role": "assistant", "content": "Messaging Alex as requested!" }
                    })
                }
            };
            return ("application/json".into(), resp.to_string());
        }
        ("text/plain".into(), "404".into())
    })
    .await;

    let tmp = tempdir().unwrap();
    let control = RunControl::default();
    let control_for_answer = control.clone();
    let ctx = AgentRuntimeContext {
        user_data_dir: tmp.path().join("appdata"),
        browser: CdpBrowser::new(tmp.path().join("p"), 19555, true),
        guard: SecurityGuard::new(),
        vault: Arc::new(EphemeralVault::new()),
        control,
    };

    let res = execute_agent_turn_with_events(
        &ctx,
        AgentRunRequest {
            chat_id: "ask-user-test".into(),
            prompt: "Message my friend on Discord".into(),
            history: vec![],
            model: "qwen3.5:9b".into(),
            ollama_base_url: format!("http://127.0.0.1:{ollama_port}"),
            keep_alive: "5m".into(),
            memory_context: String::new(),
            dry_run: false,
            max_steps: 5,
            step_isolation: false,
            ignore_user_mouse: true,
            max_plan_steps: 40,
        },
        move |ev| {
            if let AgentEvent::AskUser(req) = ev {
                let c = control_for_answer.clone();
                let rid = req.request_id.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    c.submit_question_answer(&rid, "Alex".into());
                });
            }
        },
    )
    .await;

    assert!(res.ok);
    assert!(saw_answer_in_ollama.load(std::sync::atomic::Ordering::SeqCst));
    assert!(res.reply.contains("Alex"));
}

#[tokio::test]
async fn live_steering_redirects_running_agent_mid_task() {
    let saw_redirect = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let sr = saw_redirect.clone();
    let call_idx = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let ci = call_idx.clone();

    let ollama_port = spawn_http_server(move |path, body| {
        if path == "/api/version" {
            return ("application/json".into(), r#"{"version":"0.9.4"}"#.into());
        }
        if path == "/api/tags" {
            return ("application/json".into(), r#"{"models":[{"name":"qwen3.5:9b"}]}"#.into());
        }
        if path == "/api/ps" {
            return ("application/json".into(), r#"{"models":[]}"#.into());
        }
        if path == "/api/chat" {
            let step = ci.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let resp = match step {
                0 => json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "desktop_list_windows",
                                "arguments": {}
                            }
                        }]
                    }
                }),
                _ => {
                    if body.contains("[LIVE USER REDIRECT]: Use blue instead of red") {
                        sr.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    json!({
                        "model": "qwen3.5:9b",
                        "done": true,
                        "message": { "role": "assistant", "content": "Switched to blue as redirected!" }
                    })
                }
            };
            return ("application/json".into(), resp.to_string());
        }
        ("text/plain".into(), "404".into())
    })
    .await;

    let tmp = tempdir().unwrap();
    let control = RunControl::default();
    let control_for_steer = control.clone();
    let ctx = AgentRuntimeContext {
        user_data_dir: tmp.path().join("appdata"),
        browser: CdpBrowser::new(tmp.path().join("p"), 19666, true),
        guard: SecurityGuard::new(),
        vault: Arc::new(EphemeralVault::new()),
        control,
    };

    let res = execute_agent_turn_with_events(
        &ctx,
        AgentRunRequest {
            chat_id: "steer-test".into(),
            prompt: "Paint button red".into(),
            history: vec![],
            model: "qwen3.5:9b".into(),
            ollama_base_url: format!("http://127.0.0.1:{ollama_port}"),
            keep_alive: "5m".into(),
            memory_context: String::new(),
            dry_run: false,
            max_steps: 5,
            step_isolation: false,
            ignore_user_mouse: true,
            max_plan_steps: 40,
        },
        move |ev| {
            if let AgentEvent::Trace(tr) = ev {
                if tr.tool_name == "desktop_list_windows" {
                    control_for_steer.push_steering("Use blue instead of red".into());
                }
            }
        },
    )
    .await;

    assert!(res.ok);
    assert!(saw_redirect.load(std::sync::atomic::Ordering::SeqCst));
    assert!(res.reply.contains("blue"));
}

#[tokio::test]
async fn unlimited_steps_runs_past_30_tool_turns_with_context_compaction() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let chat_idx = Arc::new(AtomicUsize::new(0));
    let max_msgs_seen = Arc::new(AtomicUsize::new(0));
    let saw_compacted = Arc::new(std::sync::atomic::AtomicBool::new(false));

    let ci = chat_idx.clone();
    let mms = max_msgs_seen.clone();
    let sc = saw_compacted.clone();

    let ollama_port = spawn_http_server(move |path, body| {
        if path == "/api/version" {
            return ("application/json".into(), json!({ "version": "0.18.0" }).to_string());
        }
        if path == "/api/tags" {
            return (
                "application/json".into(),
                json!({ "models": [{ "name": "qwen3.5:9b" }] }).to_string(),
            );
        }
        if path == "/api/ps" {
            return ("application/json".into(), json!({ "models": [] }).to_string());
        }
        if path == "/api/chat" {
            if let Ok(req_json) = serde_json::from_str::<serde_json::Value>(&body) {
                if let Some(arr) = req_json.get("messages").and_then(|v| v.as_array()) {
                    mms.fetch_max(arr.len(), Ordering::SeqCst);
                }
            }
            if body.contains("[AUTO-COMPACTED PROGRESS LEDGER") {
                sc.store(true, Ordering::SeqCst);
            }
            let step = ci.fetch_add(1, Ordering::SeqCst);
            let resp = if step == 0 {
                json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "desktop_launch_app",
                                "arguments": { "app_name": "Settings" }
                            }
                        }]
                    }
                })
            } else if step < 32 {
                let (name, args) = if step % 2 == 0 {
                    ("desktop_scroll", json!({ "delta_y": -((step as i32) * 10) }))
                } else {
                    ("desktop_list_windows", json!({ "turn": step }))
                };
                json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": name,
                                "arguments": args
                            }
                        }]
                    }
                })
            } else {
                json!({
                    "model": "qwen3.5:9b",
                    "done": true,
                    "message": {
                        "role": "assistant",
                        "content": "All 32 steps completed cleanly!"
                    }
                })
            };
            return ("application/json".into(), resp.to_string());
        }
        ("text/plain".into(), "404".into())
    })
    .await;

    let tmp = tempdir().unwrap();
    let ctx = AgentRuntimeContext {
        user_data_dir: tmp.path().join("appdata"),
        browser: CdpBrowser::new(tmp.path().join("p"), 19777, true),
        guard: SecurityGuard::new(),
        vault: Arc::new(EphemeralVault::new()),
        control: RunControl::default(),
    };

    let res = execute_agent_turn_with_events(
        &ctx,
        AgentRunRequest {
            chat_id: "unlimited-test".into(),
            prompt: "Open Settings and inspect all power options".into(),
            history: vec![],
            model: "qwen3.5:9b".into(),
            ollama_base_url: format!("http://127.0.0.1:{ollama_port}"),
            keep_alive: "5m".into(),
            memory_context: String::new(),
            dry_run: false,
            max_steps: 0,
            step_isolation: false,
            ignore_user_mouse: true,
            max_plan_steps: 0,
        },
        |_| {},
    )
    .await;

    assert!(res.ok);
    assert_eq!(res.traces.len(), 32);
    assert!(res.reply.contains("All 32 steps completed cleanly!"));
    assert!(
        saw_compacted.load(Ordering::SeqCst),
        "Expected automatic sliding context compaction to trigger on long run"
    );
    assert!(
        max_msgs_seen.load(Ordering::SeqCst) <= 28,
        "Expected bounded context window, got max_msgs_seen={}",
        max_msgs_seen.load(Ordering::SeqCst)
    );
}
