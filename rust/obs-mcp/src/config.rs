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
    pub bridge_command: String,
    pub http_url: String,
    pub http_token: String,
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
                "command": [ctx.bridge_command, "--mcp-attach"],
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
                "args": ["--mcp-attach"]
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
                "args": ["--mcp-attach"]
            }
        }
    }))
}
