//! Tests for opt-in loopback Streamable HTTP transport and client config snippets (#7036).

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use obs_mcp::{
    config::{
        ClientSnippetContext, McpSettings, claude_code_config, cursor_config,
        opencode_local_config, opencode_remote_config, vscode_config,
    },
    http::{
        DEFAULT_HTTP_PORT, HttpConfig, HttpServer, constant_time_eq, generate_token,
        is_allowed_origin, is_loopback_host,
    },
    server::Server,
};
use serde_json::{Value, json};

struct RunningHttp {
    addr: SocketAddr,
    token: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl RunningHttp {
    fn start() -> Self {
        let token = generate_token().expect("generate token");
        let server = HttpServer::bind(&HttpConfig {
            enabled: true,
            port: 0,
            token: token.clone(),
        })
        .expect("bind loopback http server");
        let addr = server.local_addr();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            server.run(&flag, Server::new).expect("run http server");
        });
        Self {
            addr,
            token,
            stop,
            thread: Some(thread),
        }
    }

    fn send_raw(&self, raw: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(self.addr).expect("connect loopback");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .expect("write timeout");
        stream.write_all(raw.as_bytes()).expect("write request");
        stream.flush().expect("flush request");
        let mut response = String::new();
        stream.read_to_string(&mut response).expect("read response");
        let status = response
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .expect("HTTP status code");
        let body = response
            .split_once("\r\n\r\n")
            .map_or_else(String::new, |(_, b)| b.to_owned());
        (status, body)
    }

    fn post_mcp(
        &self,
        host: &str,
        origin: Option<&str>,
        auth: Option<&str>,
        body: &str,
    ) -> (u16, String) {
        let mut req = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(origin) = origin {
            req.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(auth) = auth {
            req.push_str(&format!("Authorization: {auth}\r\n"));
        }
        req.push_str("\r\n");
        req.push_str(body);
        self.send_raw(&req)
    }
}

impl Drop for RunningHttp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.join().expect("join http thread");
        }
    }
}

#[test]
fn http_transport_disabled_by_default_and_refuses_bind_when_disabled() {
    let default = HttpConfig::default();
    assert!(!default.enabled);
    assert_eq!(default.port, DEFAULT_HTTP_PORT);
    assert!(default.token.is_empty());

    let disabled_err = HttpServer::bind(&HttpConfig {
        enabled: false,
        port: 0,
        token: "secret".to_owned(),
    })
    .err()
    .expect("disabled server must refuse bind");
    assert_eq!(disabled_err.kind(), std::io::ErrorKind::PermissionDenied);

    let empty_token_err = HttpServer::bind(&HttpConfig {
        enabled: true,
        port: 0,
        token: String::new(),
    })
    .err()
    .expect("empty token must refuse bind");
    assert_eq!(empty_token_err.kind(), std::io::ErrorKind::InvalidInput);
}

#[test]
fn http_security_helpers_validate_tokens_hosts_and_origins() {
    let token_a = generate_token().expect("token a");
    let token_b = generate_token().expect("token b");
    assert_eq!(token_a.len(), 64);
    assert!(token_a.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(token_a, token_b);
    assert!(constant_time_eq(token_a.as_bytes(), token_a.as_bytes()));
    assert!(!constant_time_eq(token_a.as_bytes(), token_b.as_bytes()));

    assert!(is_loopback_host("127.0.0.1:4456", 4456));
    assert!(is_loopback_host("localhost:4456", 4456));
    assert!(is_loopback_host("[::1]:4456", 4456));
    assert!(!is_loopback_host("evil.example:4456", 4456));
    assert!(!is_loopback_host("localhost.evil.example:4456", 4456));
    assert!(!is_loopback_host("127.0.0.1:9999", 4456));

    assert!(is_allowed_origin("http://127.0.0.1:3000"));
    assert!(is_allowed_origin("http://localhost:5173"));
    assert!(is_allowed_origin("http://[::1]:4456"));
    assert!(!is_allowed_origin("https://evil.example"));
    assert!(!is_allowed_origin("http://localhost.evil.example"));
}

#[test]
fn http_transport_serves_initialize_notification_and_tools_list() {
    let running = RunningHttp::start();
    let host = format!("127.0.0.1:{}", running.addr.port());
    let auth = format!("Bearer {}", running.token);

    let (status, body) = running.post_mcp(
        &host,
        None,
        Some(&auth),
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"opencode","version":"1.0"}}}"#,
    );
    assert_eq!(status, 200, "body={body}");
    let init: Value = serde_json::from_str(&body).expect("json init");
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");

    let (status, body) = running.post_mcp(
        &host,
        None,
        Some(&auth),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    );
    assert_eq!(status, 202, "body={body}");
    assert!(body.is_empty());

    let (status, body) = running.post_mcp(
        &host,
        Some("http://localhost:3000"),
        Some(&auth),
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    );
    assert_eq!(status, 200, "body={body}");
    let tools: Value = serde_json::from_str(&body).expect("json tools");
    assert_eq!(tools["id"], 2);
    assert!(tools["result"]["tools"].is_array());
}

#[test]
fn http_transport_rejects_missing_and_wrong_bearer_token() {
    let running = RunningHttp::start();
    let host = format!("127.0.0.1:{}", running.addr.port());

    let (status, _) = running.post_mcp(
        &host,
        None,
        None,
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
    );
    assert_eq!(status, 401);

    let (status, _) = running.post_mcp(
        &host,
        None,
        Some("Bearer wrong-token"),
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
    );
    assert_eq!(status, 401);
}

#[test]
fn http_transport_rejects_non_loopback_host_and_origin() {
    let running = RunningHttp::start();
    let host = format!("127.0.0.1:{}", running.addr.port());
    let auth = format!("Bearer {}", running.token);

    let (status, _) = running.post_mcp(
        "attacker.example:4456",
        None,
        Some(&auth),
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
    );
    assert_eq!(status, 403);

    let (status, _) = running.post_mcp(
        &host,
        Some("https://attacker.example"),
        Some(&auth),
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
    );
    assert_eq!(status, 403);
}

#[test]
fn settings_default_ipc_on_http_off_and_roundtrip_save_load() {
    let mut settings = McpSettings::default();
    assert!(settings.ipc_enabled);
    assert!(!settings.http_enabled);
    assert_eq!(settings.http_port, DEFAULT_HTTP_PORT);
    let token = settings.ensure_token().expect("ensure token").to_owned();
    assert_eq!(token.len(), 64);

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("mcp-settings.json");
    settings.http_enabled = true;
    settings.http_port = 4477;
    settings.save(&path).expect("save settings");
    let loaded = McpSettings::load(&path);
    assert_eq!(loaded, settings);
}

#[test]
fn config_generates_valid_opencode_local_and_remote_snippets() {
    let ctx = ClientSnippetContext {
        bridge_command: "/usr/bin/obs-studio-rust".to_owned(),
        bridge_args: Vec::new(),
        http_url: "http://127.0.0.1:4456/mcp".to_owned(),
        http_token: "deadbeef".to_owned(),
    };

    let local: Value = serde_json::from_str(&opencode_local_config(&ctx)).expect("opencode local");
    assert_eq!(local["mcp"]["obs"]["type"], "local");
    assert_eq!(
        local["mcp"]["obs"]["command"],
        json!(["/usr/bin/obs-studio-rust", "--mcp-attach"])
    );

    let remote: Value =
        serde_json::from_str(&opencode_remote_config(&ctx)).expect("opencode remote");
    assert_eq!(remote["mcp"]["obs"]["type"], "remote");
    assert_eq!(remote["mcp"]["obs"]["url"], "http://127.0.0.1:4456/mcp");
    assert_eq!(
        remote["mcp"]["obs"]["headers"]["Authorization"],
        "Bearer deadbeef"
    );

    let claude: Value = serde_json::from_str(&claude_code_config(&ctx)).expect("claude code");
    assert_eq!(
        claude["mcpServers"]["obs"]["command"],
        "/usr/bin/obs-studio-rust"
    );
    assert_eq!(claude["mcpServers"]["obs"]["args"], json!(["--mcp-attach"]));

    let cursor: Value = serde_json::from_str(&cursor_config(&ctx)).expect("cursor");
    assert_eq!(cursor["mcpServers"]["obs"]["args"], json!(["--mcp-attach"]));

    let vscode: Value = serde_json::from_str(&vscode_config(&ctx)).expect("vscode");
    assert_eq!(vscode["servers"]["obs"]["type"], "stdio");
    assert_eq!(vscode["servers"]["obs"]["args"], json!(["--mcp-attach"]));
}

/// Every generated snippet names the server `obs`, the name the repository's
/// `.mcp.json` and the obs-rust.com/mcp/ guide use, so documented
/// `mcp__obs__*` permission rules match a config copied from the app.
#[test]
fn config_snippets_use_the_documented_server_name() {
    let repo: Value = serde_json::from_slice(
        &std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.mcp.json"))
            .expect("repository .mcp.json"),
    )
    .expect("valid .mcp.json");
    let documented: Vec<&String> = repo["mcpServers"].as_object().unwrap().keys().collect();
    assert_eq!(documented, ["obs"]);

    let ctx = ClientSnippetContext {
        bridge_command: "obs-studio-rust".to_owned(),
        bridge_args: Vec::new(),
        http_url: "http://127.0.0.1:4456/mcp".to_owned(),
        http_token: "t".to_owned(),
    };
    for (snippet, container) in [
        (opencode_local_config(&ctx), "mcp"),
        (opencode_remote_config(&ctx), "mcp"),
        (claude_code_config(&ctx), "mcpServers"),
        (cursor_config(&ctx), "mcpServers"),
        (vscode_config(&ctx), "servers"),
    ] {
        let parsed: Value = serde_json::from_str(&snippet).expect("snippet json");
        let names: Vec<&String> = parsed[container].as_object().unwrap().keys().collect();
        assert_eq!(names, documented, "{snippet}");
    }
}

/// In a Flatpak the bridge exists only inside the sandbox (`/app/bin`), so a
/// config copied from the app must start it through `flatpak run`, which
/// shares `xdg-run/obs-studio-rust` with the running app (#7189).
#[test]
fn flatpak_snippets_start_the_bridge_through_flatpak_run() {
    let url = "http://127.0.0.1:4456/mcp";
    let id = "io.github.obs_rust.OBSStudioRust";
    let ctx = ClientSnippetContext::for_host("/app/bin/obs-studio-rust", Some(id), url, "t");
    let args = json!(["run", "--command=obs-studio-rust", id, "--mcp-attach"]);

    let local: Value = serde_json::from_str(&opencode_local_config(&ctx)).expect("opencode");
    assert_eq!(
        local["mcp"]["obs"]["command"],
        json!([
            "flatpak",
            "run",
            "--command=obs-studio-rust",
            id,
            "--mcp-attach"
        ])
    );
    for (snippet, container) in [
        (claude_code_config(&ctx), "mcpServers"),
        (cursor_config(&ctx), "mcpServers"),
        (vscode_config(&ctx), "servers"),
    ] {
        let parsed: Value = serde_json::from_str(&snippet).expect("snippet json");
        assert_eq!(parsed[container]["obs"]["command"], "flatpak", "{snippet}");
        assert_eq!(parsed[container]["obs"]["args"], args, "{snippet}");
    }
    let remote: Value = serde_json::from_str(&opencode_remote_config(&ctx)).expect("remote");
    assert_eq!(remote["mcp"]["obs"]["url"], url);

    // Outside a Flatpak the installed bridge is started directly.
    for outside in [None, Some("")] {
        let ctx = ClientSnippetContext::for_host("/usr/bin/obs-studio-rust", outside, url, "t");
        let local: Value = serde_json::from_str(&opencode_local_config(&ctx)).expect("opencode");
        assert_eq!(
            local["mcp"]["obs"]["command"],
            json!(["/usr/bin/obs-studio-rust", "--mcp-attach"])
        );
        let claude: Value = serde_json::from_str(&claude_code_config(&ctx)).expect("claude");
        assert_eq!(
            claude["mcpServers"]["obs"]["command"],
            "/usr/bin/obs-studio-rust"
        );
        assert_eq!(claude["mcpServers"]["obs"]["args"], json!(["--mcp-attach"]));
    }
}

#[cfg(target_os = "linux")]
fn thread_voluntary_ctxt_switches() -> u64 {
    let status = std::fs::read_to_string("/proc/thread-self/status").expect("proc status");
    status
        .lines()
        .find_map(|line| line.strip_prefix("voluntary_ctxt_switches:"))
        .and_then(|v| v.trim().parse().ok())
        .expect("voluntary_ctxt_switches in /proc/thread-self/status")
}

/// Regression test for #7444: an idle loopback HTTP MCP server must block on
/// readiness instead of waking up at 200 Hz in `park_timeout(5ms)`.
#[cfg(target_os = "linux")]
#[test]
fn idle_http_server_does_not_busy_poll() {
    let token = generate_token().expect("generate token");
    let server = HttpServer::bind(&HttpConfig {
        enabled: true,
        port: 0,
        token,
    })
    .expect("bind loopback http server");
    let stop = obs_mcp::platform::StopSignal::new().expect("stop signal");
    let thread_stop = stop.clone();
    let handle = thread::spawn(move || {
        let before = thread_voluntary_ctxt_switches();
        server
            .run_until(&thread_stop, Server::new)
            .expect("run http server");
        let after = thread_voluntary_ctxt_switches();
        after.saturating_sub(before)
    });
    thread::sleep(Duration::from_millis(250));
    let shutdown_start = std::time::Instant::now();
    stop.stop();
    let wakeups = handle.join().expect("join http server");
    let shutdown_ms = shutdown_start.elapsed().as_millis();
    assert!(
        wakeups <= 5,
        "idle HttpServer woke {wakeups} times in 250 ms (expected <= 5, 0 Hz steady state)"
    );
    assert!(
        shutdown_ms < 50,
        "HttpServer shutdown took {shutdown_ms} ms (expected < 50 ms)"
    );
}
