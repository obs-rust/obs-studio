# Control API

Extend obs-mcp; preserve existing tool names, successful text/image payloads,
headless stdio and the unchanged C++ obs-websocket plugin. New tools use
`domain_verb`: `vcam_start`, `vcam_stop`, `vcam_status`, `vmic_status`,
`media_restart`, `media_status`, `stats_get`, `stats_reset`, `wait_for`,
`pipeline_dump`, `profiler_start`, `profiler_stop`, `profiler_status`,
`profiler_results`.

## Contract

TypedTool declares serde/schemars input/output structs, NAME and ANNOTATIONS.
Inputs reject unknown fields and default optional fields. The Tool adapter
publishes inputSchema/outputSchema and returns structuredContent alongside JSON
text (and screenshot image content). The committed schema snapshot must match
schemas generated from the registered types. Backend additions use request and
response structs, never positional multi-argument methods.

Malformed requests and typed arguments are JSON-RPC errors. Domain failures
return isError and ToolError {code, category, message, retryable}, using
obs-websocket v5 codes: 600 ResourceNotFound, 207 NotReady, 604 InvalidResourceState
and 702 RequestProcessingFailed. Categories are independent of numeric ranges.
Read operations have readOnlyHint; start/stop are idempotent.

## State and measurements

`wait_for {condition, timeout_ms}` first checks, then waits within the deadline;
it returns {satisfied, elapsed_ms, last_value}. Condition is a typed enum:
OutputState {output,state}, SourceActive {name}, MediaState {name,state},
StatAtMost {metric,value}, ProfilerRunEnded {}. Start accepts optional wait for bounded auto-wait.
Media uses obs_source_media_*; vcam uses virtualcam_output and its private
proc_handler. stats_get reports per-stage render/vcam/vmic {live,
latency_min_ns, latency_max_ns, frames_total, frames_dropped, xruns}, render
counters and {av_offset_ms, measured_from}. Unmeasured values remain unavailable;
queue estimates never masquerade as end-to-end measurements. stats_reset defines
a new counter baseline. pipeline_dump reports the current graph.

## Source profiler runs

`profiler_start {gpu, seconds}` (defaults false and 0, which runs until
`profiler_stop`), `profiler_stop`, `profiler_status` and `profiler_results`
call libobs's global run procs (#5939, `docs/source-profiler.md`) and return
typed values parsed from their JSON. A duration without a frame rate is 207.
A run longer than `wait_for`'s limit is a start, `wait_for
{"condition":{"type":"profiler_run_ended"}}` until it is satisfied, then the
results (#5944).

## WebSocket virtual camera status

The existing `obs-studio-rust` WebSocket vendor exposes a read-only request
alongside the standard v5 virtual camera operations:

```json
{"vendorName":"obs-studio-rust","requestType":"GetVirtualCamAudioStatus","requestData":{}}
```

The nested vendor response contains `configured` (the named virtual camera
output exists), `videoActive`, and `audioStatusSupported`. When the output
answers its private microphone status procedure, `audioActive` contains the
reported state and `audioBackend` the reported backend when available. Missing
or unsupported fields are omitted, not reported as false. This is a snapshot,
not a measurement of end-to-end capture or latency. It does not open devices,
start an output or change settings. The normal `StartVirtualCam` and
`StopVirtualCam` requests continue to control the configured output.

## Attachment

A loadable in-app module (`obs-mcp`, backed by `obs-mcp-module`) ships with
packaged OBS-Studio-Rust builds and serves the same JSON-RPC 2.0 MCP server
(`2025-06-18`) on an owner-only local endpoint:
- Linux: `$XDG_RUNTIME_DIR/obs-studio-rust/control.sock` (`0600`)
- macOS: `$TMPDIR/obs-studio-rust-<uid>/control.sock` (`0600`, or
  `$XDG_RUNTIME_DIR` when set)
- Windows: `\\.\pipe\obs-rust-control` (owner-only DACL `D:P(A;;GA;;;OW)`,
  `PIPE_REJECT_REMOTE_CLIENTS`)

An opt-in (default OFF) loopback Streamable HTTP transport (`127.0.0.1:<port>/mcp`)
with constant-time bearer-token authentication and strict `Host`/`Origin`
validation is configurable in **Tools → MCP Server Settings** (#7036).

`obs-studio-rust --mcp-attach [endpoint]` proxies stdio to the running app
without starting a second OBS instance. Headless stdio (`--mcp`) still owns its
own instance. Socket/pipe ownership and cleanup follow module lifecycle. OS
code stays in `src/platform` or `src/ffi`.

## Delivery

Parent #4444 has ordered native sub-issues: #4445 typed tools/errors/schema,
#4446 device/media/stats, #4447 waiting, #4448 socket/module/proxy, #4449 fluent
Rust client and ci/vcam_av_sync.py MCP transport. Each slice targets master
from a fresh infra/control-api-* branch with RED then GREEN shared MCP tests.
The client reuses server types; Python retains websocket and adds --transport
mcp plus fallback. Real GUI/device validation runs only in bosn containers.

## Attach to the application

Build `soldr cargo build -p obs-mcp-module` and install the resulting
`libobs_mcp_module.so` in OBS's normal module search path. The module binds
`$XDG_RUNTIME_DIR/obs-studio-rust/control.sock` with mode 0600 in a private
directory. It shares the app's libobs and stops its worker on frontend scripting
shutdown, before scene cleanup (EXIT is a fallback). It never starts a second
OBS instance or changes the application's global coordinate mode.

`obs-studio-rust --mcp-attach [endpoint]` relays stdio to that instance across
Linux, macOS, and Windows. The same newline JSON-RPC Server handles local IPC
and opt-in `127.0.0.1` Streamable HTTP transports. At most 32 clients share the
control thread; requests are serial, bounded to 16 MiB per buffered frame.
`wait_for` blocks the control thread, while OBS render/audio threads continue.

For headless CI use `obs-studio-rust --mcp-listen [socket]` (native build).
Keep its stdin open for the test's lifetime; EOF stops the socket and libobs.
The attached backend resolves frontend scenes and output names on each call,
preserves coordinate settings, and queues scene changes through the graphics
thread so the frontend's UI mutation path cannot block shutdown.

## Clients and the A/V probe

```rust,ignore
let obs = obs_mcp::client::Client::attach(Default::default())?;
obs.vcam().start(obs_mcp::tools::control::StartInput {
    wait: true, ..Default::default()
})?;
obs.wait_for(condition).timeout_ms(5000).call()?;
```

`uv run --script ci/vcam_av_sync.py measure --transport mcp --mcp-socket PATH`
creates a uniquely named media probe in the program scene, waits for playback,
starts independent ffmpeg v4l2/PulseAudio capture, restarts the clip and reports
A/V offset, per-path latency and `stats_get`. `source_remove` cleans up the probe.
`--transport auto` (default) falls back to MCP only when the websocket connection
cannot be opened. `--transport websocket` preserves the original path. Auth and
protocol failures are surfaced rather than retried with a second transport.
Capture timing is relative to the media restart response wall clock; the server
keeps end-to-end offset null until an independent capture probe measures it.
Run actual device capture only inside bosn. No GUI interaction is required.
