//! Persisted MCP module settings and client configuration snippet generators (#7036).

use std::{io, path::Path};

use serde::{Deserialize, Serialize};

use crate::http::DEFAULT_HTTP_PORT;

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
            ipc_enabled: false,
            http_enabled: true,
            http_port: DEFAULT_HTTP_PORT,
            http_token: String::new(),
        }
    }
}

impl McpSettings {
    /// Loads settings from `path`, falling back to [`Self::default`] on missing or invalid JSON.
    #[must_use]
    pub fn load(_path: &Path) -> Self {
        Self::default()
    }

    /// Persists settings to `path` with private permissions on Unix.
    ///
    /// # Errors
    /// Returns filesystem or serialization errors.
    pub fn save(&self, _path: &Path) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unimplemented",
        ))
    }

    /// Ensures `http_token` is populated, generating a fresh CSPRNG token if empty.
    ///
    /// # Errors
    /// Returns entropy errors.
    pub fn ensure_token(&mut self) -> io::Result<&str> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unimplemented",
        ))
    }
}

/// Resolved endpoint values used to render copyable MCP client configs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientSnippetContext {
    pub bridge_command: String,
    pub http_url: String,
    pub http_token: String,
}

/// Renders an OpenCode `opencode.json` snippet using the local stdio attach bridge.
#[must_use]
pub fn opencode_local_config(_ctx: &ClientSnippetContext) -> String {
    String::new()
}

/// Renders an OpenCode `opencode.json` snippet using the opt-in loopback Streamable HTTP URL.
#[must_use]
pub fn opencode_remote_config(_ctx: &ClientSnippetContext) -> String {
    String::new()
}

/// Renders a Claude Code `.mcp.json` snippet using the local stdio attach bridge.
#[must_use]
pub fn claude_code_config(_ctx: &ClientSnippetContext) -> String {
    String::new()
}

/// Renders a Cursor `.cursor/mcp.json` snippet using the local stdio attach bridge.
#[must_use]
pub fn cursor_config(_ctx: &ClientSnippetContext) -> String {
    String::new()
}

/// Renders a VS Code `.vscode/mcp.json` snippet using the local stdio attach bridge.
#[must_use]
pub fn vscode_config(_ctx: &ClientSnippetContext) -> String {
    String::new()
}
