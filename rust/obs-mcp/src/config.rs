//! Persisted MCP module settings and client configuration snippet generators (#7036).

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    http::{DEFAULT_HTTP_PORT, generate_token},
    platform,
};

/// Runtime and persisted settings for the in-app MCP module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpSettings {
    /// Owner-only local IPC listener (Unix socket / Windows named pipe). Default ON.
    pub ipc_enabled: bool,
    /// Opt-in loopback Streamable HTTP listener (`127.0.0.1`). Default OFF.
    pub http_enabled: bool,
    /// Loopback HTTP port.
    pub http_port: u16,
    /// Bearer token required by the loopback HTTP listener.
    pub http_token: String,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            ipc_enabled: true,
            http_enabled: false,
            http_port: DEFAULT_HTTP_PORT,
            http_token: String::new(),
        }
    }
}

impl McpSettings {
    /// Loads settings from `path`, falling back to [`Self::default`] on missing or invalid JSON.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    /// Persists settings to `path` with private permissions on Unix.
    ///
    /// # Errors
    /// Returns filesystem or serialization errors.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        bytes.push(b'\n');
        platform::write_private_file(path, &bytes)
    }

    /// Ensures `http_token` is populated, generating a fresh CSPRNG token if empty.
    ///
    /// # Errors
    /// Returns entropy errors.
    pub fn ensure_token(&mut self) -> io::Result<&str> {
        if self.http_token.trim().is_empty() {
            self.http_token = generate_token()?;
        }
        Ok(&self.http_token)
    }
}

/// Resolved endpoint values used to render copyable MCP client configs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientSnippetContext {
    /// The program a client starts for the local stdio attach bridge.
    pub bridge_command: String,
    /// Arguments that come before `--mcp-attach` (a `flatpak run` prefix).
    pub bridge_args: Vec<String>,
    pub http_url: String,
    pub http_token: String,
}

impl ClientSnippetContext {
    /// The context for the running app. `bridge_command` is the installed
    /// attach bridge as the app sees it; `flatpak_id` is the app's
    /// `FLATPAK_ID`, set only inside a Flatpak sandbox.
    #[must_use]
    pub fn for_host(
        bridge_command: &str,
        flatpak_id: Option<&str>,
        http_url: &str,
        http_token: &str,
    ) -> Self {
        // The sandboxed path (`/app/bin/...`) does not exist on the host;
        // `flatpak run` starts the bridge in a sandbox that shares
        // `xdg-run/obs-studio-rust` with the running app.
        let (bridge_command, bridge_args) = match flatpak_id.filter(|id| !id.is_empty()) {
            Some(id) => (
                "flatpak".to_owned(),
                vec![
                    "run".to_owned(),
                    "--command=obs-studio-rust".to_owned(),
                    id.to_owned(),
                ],
            ),
            None => (bridge_command.to_owned(), Vec::new()),
        };
        Self {
            bridge_command,
            bridge_args,
            http_url: http_url.to_owned(),
            http_token: http_token.to_owned(),
        }
    }

    fn attach_argv(&self) -> Vec<&str> {
        let mut argv = vec![self.bridge_command.as_str()];
        argv.extend(self.bridge_args.iter().map(String::as_str));
        argv.push("--mcp-attach");
        argv
    }

    fn attach_args(&self) -> Vec<&str> {
        self.attach_argv().split_off(1)
    }
}

/// The server name in every generated client snippet: the name the
/// repository's `.mcp.json` and the obs-rust.com/mcp/ guide use, so tool ids
/// such as `mcp__obs__scenes_list` match the documented permission rules.
pub const SERVER_NAME: &str = "obs";

fn pretty(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// Renders an OpenCode `opencode.json` snippet using the local stdio attach bridge.
#[must_use]
pub fn opencode_local_config(ctx: &ClientSnippetContext) -> String {
    pretty(&json!({
        "$schema": "https://opencode.ai/config.json",
        "mcp": {
            SERVER_NAME: {
                "type": "local",
                "command": ctx.attach_argv(),
                "enabled": true
            }
        }
    }))
}

/// Renders an OpenCode `opencode.json` snippet using the opt-in loopback Streamable HTTP URL.
#[must_use]
pub fn opencode_remote_config(ctx: &ClientSnippetContext) -> String {
    pretty(&json!({
        "$schema": "https://opencode.ai/config.json",
        "mcp": {
            SERVER_NAME: {
                "type": "remote",
                "url": ctx.http_url,
                "headers": {
                    "Authorization": format!("Bearer {}", ctx.http_token)
                },
                "enabled": true
            }
        }
    }))
}

/// Renders a Claude Code `.mcp.json` snippet using the local stdio attach bridge.
#[must_use]
pub fn claude_code_config(ctx: &ClientSnippetContext) -> String {
    pretty(&json!({
        "mcpServers": {
            SERVER_NAME: {
                "command": ctx.bridge_command,
                "args": ctx.attach_args()
            }
        }
    }))
}

/// Renders a Cursor `.cursor/mcp.json` snippet using the local stdio attach bridge.
#[must_use]
pub fn cursor_config(ctx: &ClientSnippetContext) -> String {
    claude_code_config(ctx)
}

/// Renders a VS Code `.vscode/mcp.json` snippet using the local stdio attach bridge.
#[must_use]
pub fn vscode_config(ctx: &ClientSnippetContext) -> String {
    pretty(&json!({
        "servers": {
            SERVER_NAME: {
                "type": "stdio",
                "command": ctx.bridge_command,
                "args": ctx.attach_args()
            }
        }
    }))
}
