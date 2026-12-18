# MCP control server

## Using MCP with a packaged OBS-Studio-Rust install

Packaged OBS-Studio-Rust builds (Windows, macOS, and Linux) ship the built-in
`obs-mcp` plugin and the lightweight `obs-studio-rust` stdio attach bridge next
to the GUI binary (#7036).

1. Launch OBS Studio Rust. The built-in MCP server starts automatically on an
   owner-only local endpoint with zero open network ports:
   - **Linux:** `$XDG_RUNTIME_DIR/obs-studio-rust/control.sock` (`0600`)
   - **macOS:** `$TMPDIR/obs-studio-rust-<uid>/control.sock` (`0600`, or
     `$XDG_RUNTIME_DIR/obs-studio-rust/control.sock` if set)
   - **Windows:** `\\.\pipe\obs-rust-control` (owner-only DACL, remote clients rejected)
2. Open **Tools → MCP Server Settings** inside OBS Studio Rust to inspect live
   status, toggle the local IPC server or optional loopback Streamable HTTP
   transport (`127.0.0.1:4456/mcp`, disabled by default, bearer-token protected),
   and copy a ready-to-paste config snippet for your client.

### OpenCode (`opencode.json`)

OpenCode does not auto-discover local OBS sockets or named pipes; add an entry
to `~/.config/opencode/opencode.json` (or your project's `opencode.json`):

**Local stdio attach (default, no TCP ports):**

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "obs": {
      "type": "local",
      "command": ["obs-studio-rust", "--mcp-attach"],
      "enabled": true
    }
  }
}
```

**Loopback Streamable HTTP (after enabling HTTP in Tools → MCP Server Settings):**

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "obs": {
      "type": "remote",
      "url": "http://127.0.0.1:4456/mcp",
      "headers": {
        "Authorization": "Bearer <token-from-MCP-Server-Settings>"
      },
      "enabled": true
    }
  }
}
```

Use the full path printed in **Tools → MCP Server Settings** if the attach CLI
is not on your `PATH`:
- **Linux (`.deb`):** `/usr/bin/obs-studio-rust`
- **Linux (AppImage):** `/path/to/OBS-Studio-Rust.AppImage` (`AppRun` forwards `--mcp-attach` directly to the bundled attach CLI)
- **Linux (Flatpak):** the bridge lives inside the sandbox, so start it through
  Flatpak: `"command": ["flatpak", "run", "--command=obs-studio-rust",
  "io.github.obs_rust.OBSStudioRust", "--mcp-attach"]`. Its sandbox shares
  `$XDG_RUNTIME_DIR/obs-studio-rust` with the running app; the settings dialog
  generates this command in the Flatpak.
- **macOS:** `/Applications/OBS-Studio-Rust.app/Contents/MacOS/obs-studio-rust-cli`
- **Windows:** `<install-dir>\bin\64bit\obs-studio-rust.exe`

## Building headless MCP from a source checkout

From the repository root, build the libobs-enabled application with:

```sh
./mcp --build
```

The command prints the executable path, `target-mcp/debug/obs-studio-rust`.
It first builds the release `libobs-rust` archive, then builds the application
with `bundled-native`, passing the archive automatically. This separate target
directory prevents an ordinary featureless application build from overwriting
the MCP application. Install soldr as described in [CI tooling](../ci-tooling.md).

On NixOS the launcher automatically enters the declared `ci/mcp-shell.nix`
environment. This requires nix-shell and an available nixpkgs channel. The shell
provides the compiler, FFmpeg, X11 development metadata and other native SDKs;
no X server is required. Other hosts must have the native libobs development
dependencies installed. Nix may fetch dependencies on the first invocation.
`OBS_MCP_TARGET_DIR` optionally selects another build directory.

`.mcp.json` runs `./mcp --mcp`. The launcher builds incrementally before starting
the server; build diagnostics go to stderr and protocol traffic stays on stdout.
With no arguments `./mcp` also starts the stdio server. For example:

```sh
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | ./mcp --mcp
```

The same launcher accepts socket arguments:

```sh
./mcp --mcp-listen /run/user/1000/obs-control.sock
./mcp --mcp-attach /run/user/1000/obs-control.sock
```

Keep the listening process's stdin open. The socket uses mode 0600; its parent
directory must already exist. Attach proxies newline-delimited JSON-RPC over
stdio. See [the control API](control-api.md) for tools, schemas and metrics.
GUI/device validation belongs in bosn containers; these headless examples do
not open a GUI or require a camera device.

Run bootstrap regressions with:

```sh
uv run --no-project python -m unittest ci.test_mcp_build
```

The launcher also builds EGL/Wayland OpenGL, linux-v4l2 (including its Pulse/PipeWire virtual mic), obs-ffmpeg (media source and AAC), and obs-x264 through obs-build. It sets OBS_MCP_GRAPHICS_MODULE, OBS_MCP_MODULE_BIN, OBS_MCP_MODULE_DATA and OBS_MCP_DATA_PATH from target-mcp/runtime/manifest.json; explicit overrides are preserved. Graphics/plugins are installed atomically so rebuilding for an attach client does not overwrite a listener's mapped libraries.

Video requires a reachable Wayland compositor or X server. For display-free CI, run against a headless Wayland compositor (for example Weston with its headless backend); the EGL renderer is built with Wayland support. A container also needs explicit v4l2loopback device access and an isolated PipeWire server for an A/V measurement. A successful tools/list response alone does not prove video or device readiness. Record and stream tools require their corresponding output/service modules to be configured.
Closing stdin shuts down the server cleanly. Existing Tier 4 coverage remains
in `obs-tests-app` (`mcp_stdio`, feature `bundled-native`).
