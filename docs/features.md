# Features ledger

Everything OBS-Studio-Rust does differently from upstream OBS Studio, for a
user: new features, changed behavior, and fixed upstream bugs. A pull
request announces a change once; this file keeps the list (#1250).

It covers every pull request merged up to 2026-10-17 (#1250): 698 merged
pull requests were sorted, and CI, test, build, port and refactoring work
was left out.

## How to add an entry

A pull request with a user-visible change adds its line here, in the same
pull request ([coordination.md](rust-port/coordination.md), section 4).
User-visible means: new or changed behavior, a setting, UI, log output, a
protocol field, a supported platform or package, or a fix for a bug a user
can notice. CI, tests, ports with no change in behavior and refactors do
not get a line.

- Put the line in the area that fits, or add an area.
- One line per feature, not per pull request. A follow-up pull request adds
  its link to the existing line, and updates the text if the behavior
  changed.
- Write what changes for the user, not how the code works.
- Format:

  ```markdown
  - **Short name.** What changes for the user. *Platforms*, merge date.
    Issue [#N](https://github.com/obs-rust/obs-studio/issues/N), PRs
    [#N](https://github.com/obs-rust/obs-studio/pull/N).
  ```

  *Platforms* is `All`, or a list of `Linux`, `Windows` and `macOS`. The
  merge date is the date of the first pull request that shipped the
  feature (`YYYY-MM-DD`, UTC).
- A fixed upstream bug goes in [Fixed upstream bugs](#fixed-upstream-bugs),
  in its area and in merge order. It has no bold name: the line starts with
  the symptom that is gone, and ends with the upstream issue
  (obsproject/obs-studio#N, obsproject/obs-websocket#N) when there is one.
- A fix for a bug that the fork itself added goes on the line of the
  feature it fixes, not on a line of its own.

## Features

- **Missing Virtual Camera is explained.** Without the `v4l2loopback` kernel
  module, **Start Virtual Camera** stays visible and a click says what is
  missing and how to install it on your distribution. Before, the button was
  silently absent. *Linux*, pending merge. Issue
  [#8466](https://github.com/obs-rust/obs-studio/issues/8466).

- **Virtual Camera audio status over WebSocket.** A remote controller can
  distinguish a stopped microphone, video-only fallback, and unavailable
  microphone status using the `obs-studio-rust` vendor's
  `GetVirtualCamAudioStatus` request. *All*, pending merge.
  Issue [#8066](https://github.com/obs-rust/obs-studio/issues/8066).

- **Plugins of an upstream OBS Studio installation load.** Many plugin
  installers put the plugin into upstream OBS Studio's own folder. OBS now also
  searches that folder, so those plugins work here too. Before, Plugin Manager
  listed them all as Missing and scenes lost their filters and sources. Portable
  mode does not search it. *Windows*, pending merge.
  Issue [#8380](https://github.com/obs-rust/obs-studio/issues/8380).

- **Plugin load failure details.** Plugin Manager shows the operating-system loader's failure reason for a third-party plugin when one is available, instead of only a generic error status. *All*, 2026-12-23. Issue [#7270](https://github.com/obs-rust/obs-studio/issues/7270), PR [#7571](https://github.com/obs-rust/obs-studio/pull/7571).

- **[Backdrop sampling](backdrop-sampling.md).** Plugin authors can add background blur or refraction behind an SDR overlay while keeping text and logos sharp. Each sampling overlay costs one copy of the canvas, not a full-canvas render pass. *All*, 2026-12-20. Issues [#7398](https://github.com/obs-rust/obs-studio/issues/7398), [#7451](https://github.com/obs-rust/obs-studio/issues/7451), PR [#7401](https://github.com/obs-rust/obs-studio/pull/7401).

- **Activate the running instance.** Starting OBS again shows the existing window; if it cannot respond, the fallback dialog includes its PID and display when available. `--multi` still launches another instance. *All*. Issue [#7135](https://github.com/obs-rust/obs-studio/issues/7135), PR [#7153](https://github.com/obs-rust/obs-studio/pull/7153).
- **Starting OBS again finds the running OBS in more setups.** The second launch brings its window to the front also when the two were started with a different `TMPDIR`, or with one longer than 52 characters. Before, you got the "already running" dialog. If it still cannot work, the log says why. *Linux*. Issue [#7723](https://github.com/obs-rust/obs-studio/issues/7723).
- **Connect Account.** Builds with browser panels and a configured Twitch or
  Restream app use the OBS Studio Rust sign-in service. Manual stream keys
  remain available. *All*. Issue [#6776](https://github.com/obs-rust/obs-studio/issues/6776).

- **Foreign display warning.** On Linux, startup logs identify the display server,
  and a headless or foreign display is named in the tray tooltip and menu so an
  invisible instance can be found and quit. Issue [#7136](https://github.com/obs-rust/obs-studio/issues/7136).

- **Hybrid Rust/C application build.** Completed Rust ports replace their C
  equivalents in the normal application; unported components remain available.
  Property parameter destructors observe the original parameter during replacement
  (C API compatibility; [#1938](https://github.com/obs-rust/obs-studio/issues/1938),
  [#1939](https://github.com/obs-rust/obs-studio/pull/1939)).
  Property destructors that remove or add groups run each callback once, and a
  removed group stays readable in its own destructor (C API compatibility;
  [#1943](https://github.com/obs-rust/obs-studio/issues/1943)).
  Settings retain valid JSON members when a plugin produces NaN or infinity,
  and recover valid backups when local JSON contains invalid UTF-8.
  *All*, 2026-10-21. Issue
  [#1587](https://github.com/obs-rust/obs-studio/issues/1587), PR
  [#1588](https://github.com/obs-rust/obs-studio/pull/1588). Plugin string
  edits preserve converted strings even when their recorded capacity is zero.
  Issue [#1941](https://github.com/obs-rust/obs-studio/issues/1941), PR
  [#1945](https://github.com/obs-rust/obs-studio/pull/1945). Persistence fix:
  issue [#1940](https://github.com/obs-rust/obs-studio/issues/1940), PR
  [#1946](https://github.com/obs-rust/obs-studio/pull/1946).

  Opening an unreadable config preserves its contents; failed reads keep the
  C API's empty-config result. Issue
  [#1942](https://github.com/obs-rust/obs-studio/issues/1942), PR
  [#1944](https://github.com/obs-rust/obs-studio/pull/1944).

- Rust libobs process pipes fill reads across kernel pipe chunks, matching the C API on Linux and macOS.

- Failed libobs startup reports the initializer that failed; Linux X11
  hotkey initialization reports a failed display connection and its display
  name. *All* (X11 detail on Linux), 2026-10-17. Issue
  [#1355](https://github.com/obs-rust/obs-studio/issues/1355).

### Headless and automation

- **MCP starts without X11.** The headless host uses an available Wayland
  compositor or X server, and serves control requests without either display.
  Video operations report unavailability when no display can create graphics.
  *Linux*, 2026-11-09. Issue [#4464](https://github.com/obs-rust/obs-studio/issues/4464),
  PR [#4466](https://github.com/obs-rust/obs-studio/pull/4466).

- **Bounded MCP waits.** Agents can wait for typed output/source/media/metric
  conditions and request automatic waits on starts, without GUI interaction or
  fixed sleeps. Timeouts return the last observation. *All*, 2026-11-09.
  Issue [#4447](https://github.com/obs-rust/obs-studio/issues/4447),
  PR [#4454](https://github.com/obs-rust/obs-studio/pull/4454).

- **MCP client snippets name the server `obs`.** The configs that Tools → MCP
  Server Settings generates for OpenCode, Claude Code, Cursor and VS Code use
  the documented server name, so `mcp__obs__*` permission rules apply to them.
  *All*, 2026-12-17. Issue [#7115](https://github.com/obs-rust/obs-studio/issues/7115).

- **The MCP server works in the Flatpak.** It used to refuse the shared
  socket directory that Flatpak creates world-readable, so it never started;
  it now makes that directory private. The configs it generates there start the
  bridge with `flatpak run --command=obs-studio-rust`, which a host MCP client
  can run. *Linux (Flatpak)*, 2026-12-18. Issue [#7189](https://github.com/obs-rust/obs-studio/issues/7189).

- **Virtual device and media control.** MCP can start/stop Virtual Camera, inspect
  its paired mic, restart media, inspect pipeline graphs and read/reset measured
  stage counters. Unmeasured device/sync values stay null. *All* (device support
  depends on the loaded plugin), 2026-11-09. Issue [#4446](https://github.com/obs-rust/obs-studio/issues/4446),
  PR [#4452](https://github.com/obs-rust/obs-studio/pull/4452).

- **Typed MCP control.** Existing OBS MCP tools publish input and output schemas,
  structured results and machine-readable domain errors. Read operations carry
  annotations, and repeated output start/stop calls succeed with current state.
  *All*, 2026-11-09. Issue [#4445](https://github.com/obs-rust/obs-studio/issues/4445),
  PR [#4450](https://github.com/obs-rust/obs-studio/pull/4450).

- **MCP schemas use standard formats only.** Tool input and output schemas no
  longer carry Rust number formats (`uint64`, `int64`, `double`, ...), so strict
  MCP clients such as OpenCode connect without hundreds of "unknown format"
  warnings. *All*, 2026-12-17. Issue [#7108](https://github.com/obs-rust/obs-studio/issues/7108).

- **`--disable-shutdown-check` works again.** After an unclean stop (power
  loss, OOM killer, a hard stop of the VM or container), OBS starts without
  the "Crash Detected" dialog and logs the unclean shutdown as a warning on
  line 1. *All*, 2026-10-15. Issue
  [#809](https://github.com/obs-rust/obs-studio/issues/809), PR
  [#810](https://github.com/obs-rust/obs-studio/pull/810).
- **Choose lower latency for interactive streams in the Auto-Configuration Wizard.**
  See the proposed changes before saving, or open the results page’s
  [latency guide](latency-and-buffering.md). *All*, 2026-12-18. Issue
  [#7112](https://github.com/obs-rust/obs-studio/issues/7112), PR [#7177](https://github.com/obs-rust/obs-studio/pull/7177).
- **Choose streaming, recording, or both in the Auto-Configuration Wizard.**
  When you choose both, the wizard tries a separate hardware encoder for a
  high-quality recording and explains if it has to share the stream encoder.
  *All*, 2026-12-17. Issue [#7111](https://github.com/obs-rust/obs-studio/issues/7111),
  PR [#7167](https://github.com/obs-rust/obs-studio/pull/7167).
- **Auto-Configuration Wizard output settings.** The results show current and
  proposed settings, and Advanced Output Mode stays selected unless you opt in
  to Simple. *All*, 2026-12-17. Issue
  [#7110](https://github.com/obs-rust/obs-studio/issues/7110), PR
  [#7152](https://github.com/obs-rust/obs-studio/pull/7152).
- **Auto-Configuration Wizard setup choices.** The first page explains when
  you need a stream key, which tests run and that your choice leaves buffering
  and latency unchanged. *All*, 2026-12-17. Issue
  [#7107](https://github.com/obs-rust/obs-studio/issues/7107), PR
  [#7143](https://github.com/obs-rust/obs-studio/pull/7143).
- **Auto-Configuration Wizard fork notice.** On first run and from Tools, the
  wizard explains that OBS-Studio-Rust is an independent protest fork unaffiliated
  with the OBS Project and links to the fork’s issue tracker. *All*, 2026-12-17.
  Issue [#7109](https://github.com/obs-rust/obs-studio/issues/7109), PR
  [#7113](https://github.com/obs-rust/obs-studio/pull/7113).
- **Settings from before OBS 31 are migrated.** Settings without
  `LastVersion` no longer open the first-run wizard, which on a headless
  display was hidden and disabled all outputs. *All*, 2026-10-15. Issue
  [#815](https://github.com/obs-rust/obs-studio/issues/815), PR
  [#816](https://github.com/obs-rust/obs-studio/pull/816).
- **An unreadable settings location no longer stops OBS from starting.** A
  saved Configuration, Scene Collections, Profiles or Plugin Manager location
  that can't be checked (permission denied, an I/O error on a mounted drive)
  is logged as a warning and the default location is used, where before OBS
  aborted at every start with an uncaught `filesystem_error` (upstream
  obsproject/obs-studio#14253). *All*, 2026-11-24. Issue
  [#5569](https://github.com/obs-rust/obs-studio/issues/5569).
- **Refused output starts are logged.** A start of streaming, recording, the
  replay buffer or the virtual camera that is refused while outputs are
  disabled writes a log line, where before obs-websocket replied "success"
  and nothing happened. *All*, 2026-10-15. Issue
  [#817](https://github.com/obs-rust/obs-studio/issues/817), PR
  [#818](https://github.com/obs-rust/obs-studio/pull/818).
- **obs-websocket changes are saved.** Requests that change the scene
  collection (volume, mute, input settings, transforms and others) save it,
  so a crash or a hard stop no longer loses them. *All*, 2026-10-16. Issue
  [#811](https://github.com/obs-rust/obs-studio/issues/811), PR
  [#812](https://github.com/obs-rust/obs-studio/pull/812).
- **`obs-stream-rust` command-line tool.** Starts, stops and toggles the
  stream of a running OBS and shows its status through obs-websocket v5,
  with password support, IPv6 hosts and a `--json` flag for scripts. *All*,
  2026-10-10. Issue [#96](https://github.com/obs-rust/obs-studio/issues/96),
  PRs [#30](https://github.com/obs-rust/obs-studio/pull/30),
  [#276](https://github.com/obs-rust/obs-studio/pull/276),
  [#277](https://github.com/obs-rust/obs-studio/pull/277).

### GPU status

- **GPU acceleration light.** A light in the status bar shows whether OBS
  renders on a hardware GPU (green), in software on a machine without a GPU
  (yellow), or in software although a GPU is present, after a graphics
  failure or over the frame budget (red). Clicking it explains the state and
  quotes the graphics log lines, including the D3D11 adapter selected on Windows. Legacy Mesa Software Rasterizer and Apple
  Software Renderer are recognized as CPU rendering. The startup log and
  `GetStats.gpuAcceleration` in obs-websocket have the same state
  ([gpu-status.md](gpu-status.md)). *All*, 2026-10-15. Issues
  [#846](https://github.com/obs-rust/obs-studio/issues/846),
  [#942](https://github.com/obs-rust/obs-studio/issues/942),
  [#943](https://github.com/obs-rust/obs-studio/issues/943),
  [#944](https://github.com/obs-rust/obs-studio/issues/944),
  [#946](https://github.com/obs-rust/obs-studio/issues/946),
  [#1003](https://github.com/obs-rust/obs-studio/issues/1003),
  [#1005](https://github.com/obs-rust/obs-studio/issues/1005),
  [#1225](https://github.com/obs-rust/obs-studio/issues/1225), PRs
  [#890](https://github.com/obs-rust/obs-studio/pull/890),
  [#894](https://github.com/obs-rust/obs-studio/pull/894),
  [#929](https://github.com/obs-rust/obs-studio/pull/929),
  [#958](https://github.com/obs-rust/obs-studio/pull/958),
  [#960](https://github.com/obs-rust/obs-studio/pull/960),
  [#963](https://github.com/obs-rust/obs-studio/pull/963),
  [#1006](https://github.com/obs-rust/obs-studio/pull/1006),
  [#1010](https://github.com/obs-rust/obs-studio/pull/1010),
  [#1018](https://github.com/obs-rust/obs-studio/pull/1018),
  [#1035](https://github.com/obs-rust/obs-studio/pull/1035),
  [#1178](https://github.com/obs-rust/obs-studio/pull/1178),
  [#1226](https://github.com/obs-rust/obs-studio/pull/1226).
- **`GPU: x%` label.** The light shows the render GPU's utilization next to
  the CPU usage, or `CPU rendering` in software; obs-websocket gets the same
  reading. NVML process sampling keeps a separate window for each GPU and PID,
  and falls back to the older API when a GPU cannot use the newer one.
  Sources: NVML for NVIDIA and `gpu_busy_percent` for AMD on
  Linux, IOKit on macOS, the PDH `GPU Engine` counters on Windows (every
  vendor). *All*, 2026-10-17. Issues
  [#1020](https://github.com/obs-rust/obs-studio/issues/1020),
  [#1021](https://github.com/obs-rust/obs-studio/issues/1021),
  [#1022](https://github.com/obs-rust/obs-studio/issues/1022),
  [#1024](https://github.com/obs-rust/obs-studio/issues/1024),
  [#1025](https://github.com/obs-rust/obs-studio/issues/1025),
  [#1026](https://github.com/obs-rust/obs-studio/issues/1026), PRs
  [#1194](https://github.com/obs-rust/obs-studio/pull/1194),
  [#1195](https://github.com/obs-rust/obs-studio/pull/1195),
  [#1198](https://github.com/obs-rust/obs-studio/pull/1198),
  [#1222](https://github.com/obs-rust/obs-studio/pull/1222),
  [#1224](https://github.com/obs-rust/obs-studio/pull/1224),
  [#1228](https://github.com/obs-rust/obs-studio/pull/1228),
  [#1233](https://github.com/obs-rust/obs-studio/pull/1233),
  [#1236](https://github.com/obs-rust/obs-studio/pull/1236),
  [#1238](https://github.com/obs-rust/obs-studio/pull/1238),
  [#1262](https://github.com/obs-rust/obs-studio/pull/1262),
  [#1264](https://github.com/obs-rust/obs-studio/pull/1264).
- **Readable Live GPU Flame Graph.** The flame graph scales to OBS's own GPU
  time by default, so a frame that uses 1% of the budget fills the graph with
  labeled passes instead of slivers. A headline states OBS GPU time and its
  share of the frame budget. A "Top passes by self time" table ranks the
  costliest stages, scenes, sources and filters. "Waiting for the first GPU
  frame…" replaces the old fake all-idle bar, and encoders that encoded nothing
  no longer draw a Hardware Encode lane. "Show frame budget" brings back the
  budget-scaled view, with the headroom named "Unused frame budget".
  *All*, 2026-12-19. Issue
  [#7272](https://github.com/obs-rust/obs-studio/issues/7272).
- **Multi-GPU Inspector & Live GPU Flame Graph.** Clicking the GPU status light
  opens a single-instance, non-modal Multi-GPU Inspector dialog with 1 Hz live
  per-adapter utilization, VRAM usage/budget, engine breakdown, top GPU
  consumers, adaptive `iGPU:`/`dGPU:`/`GPU0:` status bar readout, idle-dGPU
  advisory banner, and a default-collapsed custom-`QPainter` Live GPU Flame
  Graph backed by a ref-counted 4-frame non-blocking GPU pass timer ring across
  Direct3D 11, OpenGL, and Metal (0% GPU timer overhead while collapsed;
  [gpu-status.md](gpu-status.md), [source-profiler.md](source-profiler.md)).
  *All*, 2026-12-15. Issues
  [#6893](https://github.com/obs-rust/obs-studio/issues/6893),
  [#6878](https://github.com/obs-rust/obs-studio/issues/6878),
  [#6895](https://github.com/obs-rust/obs-studio/issues/6895),
  [#6896](https://github.com/obs-rust/obs-studio/issues/6896),
  [#6897](https://github.com/obs-rust/obs-studio/issues/6897),
  [#6899](https://github.com/obs-rust/obs-studio/issues/6899),
  [#6900](https://github.com/obs-rust/obs-studio/issues/6900),
  [#6901](https://github.com/obs-rust/obs-studio/issues/6901),
  [#6902](https://github.com/obs-rust/obs-studio/issues/6902),
  [#6903](https://github.com/obs-rust/obs-studio/issues/6903), PRs
  [#6908](https://github.com/obs-rust/obs-studio/pull/6908),
  [#6922](https://github.com/obs-rust/obs-studio/pull/6922),
  [#6925](https://github.com/obs-rust/obs-studio/pull/6925),
  [#6933](https://github.com/obs-rust/obs-studio/pull/6933),
  [#6935](https://github.com/obs-rust/obs-studio/pull/6935),
  [#6937](https://github.com/obs-rust/obs-studio/pull/6937),
  [#6947](https://github.com/obs-rust/obs-studio/pull/6947),
  [#6951](https://github.com/obs-rust/obs-studio/pull/6951),
  [#6972](https://github.com/obs-rust/obs-studio/pull/6972).
- **GPU-split video capture & async PCIe offload.** Offloads hardware video
  encoding and cross-adapter capture across two GPUs on Windows and Linux via a
  stall-free, drop-oldest Rust ring (`obs-gpu-offload`) with adaptive SM-vs-PCIe
  format selection, non-blocking D3D11/D3D12 copy-queue and Linux `dma-buf`
  PRIME linear transfers, explicit secondary-GPU LUID / `/dev/dri/renderD*`
  binding across NVENC, QSV, AMF, and VAAPI (resolving Linux PCI bus IDs from
  the Multi-GPU Inspector to DRM render nodes and clearing stale offload keys
  when toggled off or back to Auto; eliminating silent CPU fallback),
  co-located GPU A display/game/PipeWire capture helpers, and live split-role
  badges, saturation advisory, and `Cross-Adapter Transfer` flame-graph
  telemetry in the Multi-GPU Inspector (0% idle overhead in single-GPU mode;
  [gpu-offload.md](gpu-offload.md)). Windows NVENC offload now encodes instead of
  failing on the first frame (2026-12-22,
  [#7559](https://github.com/obs-rust/obs-studio/issues/7559)). *Windows, Linux*, 2026-12-16. Issues
  [#6894](https://github.com/obs-rust/obs-studio/issues/6894),
  [#6977](https://github.com/obs-rust/obs-studio/issues/6977),
  [#6978](https://github.com/obs-rust/obs-studio/issues/6978),
  [#6979](https://github.com/obs-rust/obs-studio/issues/6979),
  [#6980](https://github.com/obs-rust/obs-studio/issues/6980),
  [#6981](https://github.com/obs-rust/obs-studio/issues/6981),
  [#6982](https://github.com/obs-rust/obs-studio/issues/6982),
  [#7464](https://github.com/obs-rust/obs-studio/issues/7464),
  [#7484](https://github.com/obs-rust/obs-studio/issues/7484),
  [#7517](https://github.com/obs-rust/obs-studio/issues/7517), PRs
  [#6984](https://github.com/obs-rust/obs-studio/pull/6984),
  [#6985](https://github.com/obs-rust/obs-studio/pull/6985),
  [#6986](https://github.com/obs-rust/obs-studio/pull/6986),
  [#6987](https://github.com/obs-rust/obs-studio/pull/6987),
  [#6989](https://github.com/obs-rust/obs-studio/pull/6989).

### Video capture

- **Async video pacing.** Small timestamp reversals no longer reset the source clock.
  *All*, pending merge. Issue [#8163](https://github.com/obs-rust/obs-studio/issues/8163).

- **V4L2 settings updates preserve the running camera format.** Changing a live
  option keeps the negotiated resolution and framerate, including when their
  setting is Unchanged. Timeout and automatic reset changes apply while capture
  continues. *Linux*, pending merge. Issue
  [#3506](https://github.com/obs-rust/obs-studio/issues/3506), PR
  [#3525](https://github.com/obs-rust/obs-studio/pull/3525).
- **X11 screen capture keeps the graphics thread moving.** Screen capture
  repeats the last completed picture while the X server prepares the next one,
  instead of waiting for each image and cursor reply. Capture adds one graphics
  tick of latency. *Linux*, pending merge. Issue
  [#3204](https://github.com/obs-rust/obs-studio/issues/3204), PR
  [#3517](https://github.com/obs-rust/obs-studio/pull/3517).
- The Video Capture Device (PipeWire) list shows only video sources, not
  audio devices or other node kinds, and every row has a name: a camera whose
  node has no description is labelled from its nickname or node name instead of
  being hidden. *Linux*, pending merge. Issues
  [#3041](https://github.com/obs-rust/obs-studio/issues/3041),
  [#3065](https://github.com/obs-rust/obs-studio/issues/3065), PRs
  [#3047](https://github.com/obs-rust/obs-studio/pull/3047),
  [#3066](https://github.com/obs-rust/obs-studio/pull/3066).
- **PipeWire screen capture reads the cursor only where the compositor put it.**
  A cursor image larger than the room the compositor gave it is no longer read
  past that room (the capture hides the cursor and logs it once), and a cursor
  whose rows are padded is drawn straight instead of sheared. *Linux*, pending
  merge. Issue [#7694](https://github.com/obs-rust/obs-studio/issues/7694).
- **PipeWire screen capture on a PipeWire server older than 0.3.40 gives up
  DMA-BUF modifiers that fail.** After a frame the GPU could not import, the
  format is offered again without modifiers, as intended, instead of again with
  the modifier that had just failed, and a format the GPU has no
  modifiers for no longer crashes the capture. *Linux*, pending merge. Issue
  [#7694](https://github.com/obs-rust/obs-studio/issues/7694).
- **reject duplicate inputs after scaler reentry.** One disconnect removes a video input even when scaler creation reenters registration. *All*, 2026-10-20. Issue [#1529](https://github.com/obs-rust/obs-studio/issues/1529), PR [#1534](https://github.com/obs-rust/obs-studio/pull/1534).
- A Video Capture Device (V4L2) saved by its stable `/dev/v4l/by-id/...` link lets the camera go when it is unplugged and captures it again when it comes back, also under another `/dev/videoN` or when it was away at startup; the setting keeps the link. *Linux*. Issue [#8369](https://github.com/obs-rust/obs-studio/issues/8369).
- Virtual camera output resumes at the correct byte after a short device write. *Linux*.
- Virtual camera writes NV12 to v4l2loopback devices that accept it, skipping the per-frame CPU YUY2 conversion; YUYV stays the fallback (#6565). *Linux*.
- Virtual Camera uses less CPU when a video app requests a different resolution (#6565). *Windows*.

- **Busy V4L2 cameras are recovered.** When another process holds a V4L2
  camera, OBS names that process, offers a Force Camera button and opens the
  camera when it is free. *Linux*, 2026-10-15. Issue
  [#799](https://github.com/obs-rust/obs-studio/issues/799), PR
  [#800](https://github.com/obs-rust/obs-studio/pull/800).
- **Camera-busy warning: Close it, Ignore, Always allow.** When a V4L2 camera
  OBS uses is busy, or another program opens it while OBS has it, OBS names
  every program holding it (app and PID) in a window of the main window and
  waits for a click: Close it (SIGTERM, then SIGKILL after 2 s), Ignore, or
  Always allow (never warn about that app again; kept in the user config).
  One warning per camera and app at a time, at most once a minute after an
  answer; each one is logged. It never takes the focus while OBS is in the
  background. *Linux*, 2026-11-05. Issue
  [#3724](https://github.com/obs-rust/obs-studio/issues/3724), PR
  [#3725](https://github.com/obs-rust/obs-studio/pull/3725).
- **Camera-busy warning names a holder found on a retry, and Quit asks
  first.** When the first look misses the program holding a busy camera,
  the next retry that finds it replaces the generic busy warning with
  one that names it (app and PID). The Close it button is now "Quit <app>"
  ("Quit zoom") and asks for confirmation before it ends the program; it is
  offered only for programs of the same user. *Linux*, 2026-11-06. Issue
  [#3726](https://github.com/obs-rust/obs-studio/issues/3726).
- **Busy V4L2 cameras no longer blame another program when the holder is
  unknown.** The warning and logs only name a holder when one is identified.
  *Linux*. Issue [#3724](https://github.com/obs-rust/obs-studio/issues/3724).
- **Option to not restore V4L2 camera controls.** A V4L2 camera source has
  the option "Restore camera controls when the camera connects", so an
  external PTZ controller can keep control of the camera. *Linux*,
  2026-10-12. Issues
  [#385](https://github.com/obs-rust/obs-studio/issues/385),
  [#976](https://github.com/obs-rust/obs-studio/issues/976), PRs
  [#386](https://github.com/obs-rust/obs-studio/pull/386),
  [#977](https://github.com/obs-rust/obs-studio/pull/977).

- **Video scaler buffer ownership.** A video input replaced during scaling cannot inherit the old registration's scaler buffers. *All*, 2026-10-20. Issue [#1540](https://github.com/obs-rust/obs-studio/issues/1540), PR [#1544](https://github.com/obs-rust/obs-studio/pull/1544).

### Audio

- **Three-band equalizer.** An invalid sample no longer corrupts later audio on that channel.
  *All*, pending merge. Issue [#8161](https://github.com/obs-rust/obs-studio/issues/8161).

- JACK timestamp fallback uses the active server sample rate instead of an uninitialized zero rate. *Linux*.

- Unchanged JACK source settings no longer restart audio capture. *Linux*.
- Stopping ALSA capture before its worker starts no longer revives the worker and hangs shutdown. *Linux*.

- **Real-time audio thread.** The audio thread asks for real-time
  priority, so audio ticks stay on time while the CPU is busy. On Linux it
  asks through the Realtime portal (also in Flatpak) or rtkit: under full
  load, the worst wake-up delay dropped from 10-15 ms to 22 µs in the
  measurement in
  [#5458](https://github.com/obs-rust/obs-studio/discussions/5458). If the
  thread uses too much CPU time after a long stall, it falls back to normal
  priority instead of OBS being stopped. On macOS it uses the
  time-constraint policy, as Core Audio's own threads do: the share of audio
  ticks within ±2 % of their period rose from 14 % to 99.8 % (idle and under
  full load, profiler output at quit). The log says at start which
  method applied, or why none did. A desktop service that answers slowly no
  longer delays the start of the audio thread on Linux, which could leave the
  program audio up to 1 s behind for the whole session (pending merge,
  [#7870](https://github.com/obs-rust/obs-studio/issues/7870)).
  *Linux, macOS*, 2026-11-26. Issues
  [#5770](https://github.com/obs-rust/obs-studio/issues/5770),
  [#5771](https://github.com/obs-rust/obs-studio/issues/5771), PRs
  [#5781](https://github.com/obs-rust/obs-studio/pull/5781),
  [#5783](https://github.com/obs-rust/obs-studio/pull/5783).
- **High-priority graphics thread.** The thread that renders every frame
  asks the Realtime portal or rtkit for high priority (nice -11, never real
  time), so frames lose less time waiting for a CPU on a busy machine. The
  log says at start what it got, or why it got nothing. *Linux*. Issue
  [#7802](https://github.com/obs-rust/obs-studio/issues/7802).
- **ALSA captures 24-bit devices at 24 bits.** A USB audio interface that
  offers `S24_3LE` and `S16_LE` is opened at 24 bits, where before OBS tried
  16 bits first. *Linux*, 2026-10-16. Issue
  [#1103](https://github.com/obs-rust/obs-studio/issues/1103), PR
  [#1104](https://github.com/obs-rust/obs-studio/pull/1104).
- **ALSA audio comes back after a USB replug.** An Audio Capture Device
  (ALSA) source whose USB device is unplugged and plugged in again captures
  again within a few seconds, instead of staying silent with its capture
  thread at full CPU. The log says once that the device went away and once
  that it captures again. *Linux*, 2026-10-29. Issue
  [#2924](https://github.com/obs-rust/obs-studio/issues/2924), PR
  [#2933](https://github.com/obs-rust/obs-studio/pull/2933).
- **sndio captures stereo and multichannel audio cleanly.** A sndio Input
  source with more than one channel records what the device delivered, at
  the right speed, instead of half noise (stereo) or reading past its buffer
  (4 channels or more). Mono was already right. Builds with `ENABLE_SNDIO`
  (OpenBSD, FreeBSD, Linux). Issue
  [#8154](https://github.com/obs-rust/obs-studio/issues/8154).
- **NDI audio on its own clock stays in the mix.** An NDI source whose sender
  stamps its audio and video on different clocks, such as NDI Test Patterns
  through DistroAV, is heard in the mix and in recordings again. Since
  2026-10-13 its audio dropped out for minutes at a time, a source recording
  of it started late or not at all, and OBS could hang at quit with a
  source-record filter on it. *All*, pending merge. Issue
  [#3747](https://github.com/obs-rust/obs-studio/issues/3747), PR
  [#3752](https://github.com/obs-rust/obs-studio/pull/3752).
- **NDI audio on its own clock stays clean on a busy machine.** Audio stamped
  on a clock apart from its video keeps a timing of its own, so the video's
  frames no longer re-place each packet by when it arrived: on a loaded CPU
  the tone of such a source no longer breaks up into gaps and overlaps
  (73–89 % of the program instead of 93 %). *All*, pending merge. Issue
  [#3747](https://github.com/obs-rust/obs-studio/issues/3747).
- **NDI audio on its own clock stays in sync with a fast sender.** Audio
  whose sender clock runs faster than the computer's no longer plays later
  and later (about 0.2 s an hour at 50 ppm, without a limit): OBS takes its
  timing again when it runs more than 70 ms ahead. Each such step skips
  about 60 ms of audio, once every 23 minutes at 50 ppm; a smooth
  correction is [#4182](https://github.com/obs-rust/obs-studio/issues/4182).
  *All*, pending merge. Issue
  [#4143](https://github.com/obs-rust/obs-studio/issues/4143).
- **NDI audio on its own clock follows a drifting sender smoothly.** For audio
  stamped on a clock apart from its video, OBS turns on the resampler's clock
  drift compensation by itself: it takes out a drift of up to about 0.1 %
  (1000 ppm, a real sender is about 50 ppm) by resampling, so the delay stays
  the same and the 60 ms steps every 23 minutes stop. Only a faster drift
  still steps at 70 ms. Audio on its video's clock (cameras, microphones,
  media files) is not changed. *All*, pending merge. Issue
  [#4182](https://github.com/obs-rust/obs-studio/issues/4182).
- **Audio that needs no conversion skips FFmpeg.** An audio source whose
  sample rate, format and channel layout already match its output is copied
  instead of going through FFmpeg's resampler for every packet, until clock
  drift compensation starts correcting it. The audio is bit for bit the
  same. *All*, pending merge. Issue
  [#6571](https://github.com/obs-rust/obs-studio/issues/6571).
- **A sound server that stops answering no longer freezes monitoring of other
  sources.** When a monitoring device was removed, the monitoring device was
  changed, the sound server restarted or a monitoring stream failed, OBS
  opened the monitors again while holding the lock every source needs to
  start or stop monitoring. If PulseAudio or PipeWire did not answer that
  request, turning monitoring on or off for any source, or stopping a monitor
  being reopened, waited for it. Turning off the last monitored source while
  such a request waits no longer waits for the server either: the request is
  given up. *Linux, FreeBSD*, pending merge.
  Issue [#7981](https://github.com/obs-rust/obs-studio/issues/7981).

- **Changing the monitoring device while a source starts monitoring no
  longer leaves it on the old one.** If the audio monitoring device was
  changed at the same moment a source started monitoring, or a monitor whose
  device had been lost reopened, OBS could keep playing that source to the
  old device until the next device change, or crash. Now the monitor opened
  for the old device is dropped and the source plays on the one selected
  last. *All*, pending merge.
  Issue [#8045](https://github.com/obs-rust/obs-studio/issues/8045).

### Encoding, streaming and recording

- **Multitrack recording start.** The first keyframe decision now accounts for every audio track.
  *All*, pending merge. Issue [#8165](https://github.com/obs-rust/obs-studio/issues/8165).

- Simple streaming offers hardware VAAPI H.264 when registered and supported
  by the streaming service. Switching encoder choices preserves an unsaved
  x264 preset, and unavailable VAAPI falls back to software encoding.
  *Linux*, pending merge. Issue [#8082](https://github.com/obs-rust/obs-studio/issues/8082),
  PR [#8084](https://github.com/obs-rust/obs-studio/pull/8084).

- **No "Connect Account" in Settings > Stream (yet).** OBS Studio Rust
  builds don't offer the **Connect Account (recommended)** button for
  Twitch, YouTube or Restream, because upstream's account-linking apps
  belong to the OBS Project. Use the service's stream key instead; streaming
  works the same. Account linking returns per service as obs-rust registers
  its own apps (Twitch and Restream first). *All*, pending merge. Issues
  [#6279](https://github.com/obs-rust/obs-studio/issues/6279),
  [#6741](https://github.com/obs-rust/obs-studio/issues/6741).
- **Missing encoder reasons.** When a profile names a VA-API or Intel QSV
  encoder this OBS does not have, the Missing Encoders dialog says why
  instead of "Unknown", and how to fix it. For VA-API it names the cause:
  no GPU render device, an NVIDIA GPU (use NVENC), no access to the render
  device (with the `usermod` command), or no VA-API driver installed (with
  the install command for Debian/Ubuntu, Fedora or Arch), and logs it as a
  `VAAPI:` line. On Linux, for QSV it reads the Intel GPU's device id and
  names the runtime that generation needs (Intel Media SDK up to Ice Lake,
  oneVPL GPU runtime from Tiger Lake) with its install command, or says the
  GPU is too old for Quick Sync, or that the iHD driver or render access is
  missing, and logs it as a `QSV:` line
  ([#1925](https://github.com/obs-rust/obs-studio/issues/1925)). A build
  without QSV (the AppImage) says to pick another encoder for Streaming and
  Recording. *All*, pending merge. Issues
  [#1720](https://github.com/obs-rust/obs-studio/issues/1720),
  [#1862](https://github.com/obs-rust/obs-studio/issues/1862), PRs
  [#1841](https://github.com/obs-rust/obs-studio/pull/1841),
  [#1872](https://github.com/obs-rust/obs-studio/pull/1872).
- **VA-API initialization diagnosis.** The Missing Encoders dialog distinguishes
  a driver that failed to initialize from an unsupported encode format when
  the startup probe recorded an initialization failure. *Linux*. Issue
  [#7237](https://github.com/obs-rust/obs-studio/issues/7237).
- **QSV probe log.** On Linux, the OBS log has one `QSV probe:` line per GPU
  render device, with whether VA-API opened it, its driver and whether it
  encodes HEVC and AV1. That is what decides which Quick Sync encoders
  appear, so a log from real Intel hardware is enough to check and pin that
  decision in a test. *Linux*, pending merge. Issue
  [#1863](https://github.com/obs-rust/obs-studio/issues/1863), PR
  [#1879](https://github.com/obs-rust/obs-studio/pull/1879).
- **Missing source types.** When a loaded scene collection has sources whose
  plugin this OBS does not have, a "Missing Source Types" warning lists them
  instead of leaving them blank without a word: browser sources (not in this
  build yet, with the Window Capture workaround), VLC, or the plugin type,
  with how many sources each. The sources keep their settings. Safe mode only
  logs it. *All*, pending merge. Issue
  [#1865](https://github.com/obs-rust/obs-studio/issues/1865), PR
  [#1883](https://github.com/obs-rust/obs-studio/pull/1883).

- **let buffered queues fit one chunk.** Large buffered recording chunks complete when the configured queue limit is smaller than a chunk. *All*, 2026-10-20. Issue [#1526](https://github.com/obs-rust/obs-studio/issues/1526), PR [#1527](https://github.com/obs-rust/obs-studio/pull/1527).

- **FFmpeg output retry and encoder errors.** FFmpeg output can retry after a connection attempt that finishes before thread creation returns, and missing FFmpeg video encoders report an error using initialized message storage. *All*, pending merge. Split from PR [#1464](https://github.com/obs-rust/obs-studio/pull/1464).
- **FFmpeg muxer error handling.** The FFmpeg recording muxer reports seek positions and rejects unsupported seeks correctly, cleans up safely when the recording file cannot be opened, exits with an error when writing or reading a packet fails, and restores argument ownership when opening a split recording fails (prevents a Windows double free). *All*, pending merge. Split from PR [#1464](https://github.com/obs-rust/obs-studio/pull/1464).

- **Codec availability follows the build.** MP4 and MOV outputs do not advertise
  HEVC when it was disabled at build time. *Linux*, pending merge. PR
  [#1333](https://github.com/obs-rust/obs-studio/pull/1333).

- **Buffered recording errors.** Buffered recordings stop if a disk write
  fails or the file cannot seek to the requested position. This prevents
  a failed seek from putting a header update in the wrong place. *All*,
  2026-10-20. Issues [#1533](https://github.com/obs-rust/obs-studio/issues/1533)
  and [#8165](https://github.com/obs-rust/obs-studio/issues/8165), PRs
  [#1536](https://github.com/obs-rust/obs-studio/pull/1536) and
  [#8393](https://github.com/obs-rust/obs-studio/pull/8393).

- **Enhanced Broadcasting encoder controls.** Enhanced Broadcasting stream
  settings can turn off B-frames and lookahead and set the preset and
  tuning, for lower latency than the service settings give, and show a
  read-only preview of the encoding ladder the service sends. *All*,
  2026-10-11. Issue [#19](https://github.com/obs-rust/obs-studio/issues/19),
  PRs [#162](https://github.com/obs-rust/obs-studio/pull/162),
  [#181](https://github.com/obs-rust/obs-studio/pull/181).
- **Rumble is a built-in streaming service.** Pick Rumble in Settings →
  Stream and paste the stream key; the ingest server and Rumble's encoder
  limits (H.264, 2 s keyframes, 8000 Kbps, up to 1080p60) are pre-filled.
  Upstream OBS does not list it. *All*, 2026-12-10. Issue
  [#6556](https://github.com/obs-rust/obs-studio/issues/6556).
- **Encrypted streaming where the service supports it.** Twitch, Vimeo,
  niconico, BoxCast, Bitmovin, Eventials and EventLive.pro stream over RTMPS
  (port 443) instead of plain RTMP, on every server checked to accept it;
  existing profiles switch too, with no setting to change. The nanoStream
  Cloud / bintu global ingest and global transcoding ingest use their verified
  RTMPS endpoints on port 1937; regional hosts stay unchanged
  ([#2216](https://github.com/obs-rust/obs-studio/issues/2216),
  PR [#3800](https://github.com/obs-rust/obs-studio/pull/3800)). Restream.io's
  Autodetect host (`live.restream.io`) also uses its verified RTMPS endpoint
  on port 1937; its regional hosts stay unchanged (#2216). If the encrypted
  connection cannot be made, the shared fallback warning ("Streaming
  unencrypted (RTMP)") counts down three seconds and then streams to the same
  server over plain RTMP, unless you cancel; the fallback is written to the
  log and to stderr. Without trusted root certificates on the system, the
  warning says so and suggests installing the system's CA certificates. A
  server certificate that does not verify stops the start instead. Custom servers are unchanged. *All*, pending merge. Issue
  [#2205](https://github.com/obs-rust/obs-studio/issues/2205).
- **NVENC on NVIDIA drivers before 570.** NVENC works again with drivers from
  551.76 (Windows) and 550.54.14 (Linux), which upstream OBS 32.2 dropped.
  10-bit H.264, four-way split encoding and HDR mastering data in the video
  stream still need 570. The log shows the NVENC version in use.
  *Windows, Linux*, pending merge. Issue
  [#4853](https://github.com/obs-rust/obs-studio/issues/4853).

### Sources and filters

- **Bundled default font for text.** The Text (FreeType 2) source uses the
  bundled JetBrainsMono Nerd Font as its default on every OS. *All*,
  2026-10-16. Issue
  [#1012](https://github.com/obs-rust/obs-studio/issues/1012), PR
  [#1016](https://github.com/obs-rust/obs-studio/pull/1016).
- **Chromium 156 with H.264/AAC for browser sources.** Linux x86_64 builds
  use CEF 8078 (Chromium 156), built by obs-rust with proprietary codecs,
  so browser sources and panels play H.264/AAC media. *Linux*, 2026-10-23.
  Issue [#1864](https://github.com/obs-rust/obs-studio/issues/1864), PR
  [#1948](https://github.com/obs-rust/obs-studio/pull/1948).
- **Chromium sandbox for browser sources on Linux and macOS.** Browser
  sources and panels run in Chromium's sandbox where it can work. On Linux:
  with unprivileged user namespaces, or with a `chrome-sandbox` helper that
  is setuid root. On macOS: each helper app sandboxes itself (Seatbelt) with
  `libcef_sandbox.dylib` from the CEF framework in the app. Where it can't
  (on Linux, OBS runs as root or neither is available; on macOS, the library
  is missing), they run without it as before, and OBS shows the fallback
  warning with the cause and what to change. *Linux*, 2026-10-25; *macOS*,
  pending merge. Windows: [#2379](https://github.com/obs-rust/obs-studio/issues/2379).
  Issue [#1092](https://github.com/obs-rust/obs-studio/issues/1092), PRs
  [#2378](https://github.com/obs-rust/obs-studio/pull/2378),
  [obs-rust/obs-browser#3](https://github.com/obs-rust/obs-browser/pull/3),
  [obs-rust/obs-browser#8](https://github.com/obs-rust/obs-browser/pull/8),
  [obs-rust/obs-browser#12](https://github.com/obs-rust/obs-browser/pull/12).

- **VST3 audio effects.** Add VST3 plug-ins as audio filters with their saved
  state, editor windows and optional sidechain. Existing VST2 filters still
  open with their saved settings. Supported packages ship the Rust VST3 host
  and scanner (`obs-vst3`); VST3 remains optional for SDK-free builds and is
  disabled with the C libobs rollback backend. With no installed VST3 effects,
  the filter may briefly show that it is scanning. *Windows x64, macOS, Linux
  x86-64/X11*, 2026-11-24. Issues
  [#5532](https://github.com/obs-rust/obs-studio/issues/5532),
  [#5539](https://github.com/obs-rust/obs-studio/issues/5539), PRs
  [#5540](https://github.com/obs-rust/obs-studio/pull/5540),
  [#5555](https://github.com/obs-rust/obs-studio/pull/5555).

- **Native ASIO audio input, output, and low-latency monitoring mix.** Capture
  individual channels from ASIO audio interfaces as `ASIO Input` sources
  (`asio_input`, preserving compatibility with third-party `obs-asio` scenes)
  and route regular audio tracks or a dedicated low-latency monitoring mix to
  ASIO outputs through Tools > ASIO Output, backed by SIMD sample conversion,
  active-channel input masking, and cache-line-padded lock-free ring buffers in
  Rust. Input delivery runs off the real-time `bufferSwitch` callback on a
  dedicated consumer thread via a lock-free input ring with buffer-start
  capture timestamps and deferred overrun logging, preventing driver xruns and
  crackling when source audio filters or OBS audio locks stall at low ASIO
  buffer sizes. *Windows*, 2026-12-09. Issues
  [#6350](https://github.com/obs-rust/obs-studio/issues/6350),
  [#8112](https://github.com/obs-rust/obs-studio/issues/8112), PR
  [#6355](https://github.com/obs-rust/obs-studio/pull/6355).

- **Cross-platform ultra-low-latency audio backends, Audio Backend selector,
  and Stats/Performance display.** Choose the active audio capture backend
  (WASAPI Low-Latency/Exclusive, ASIO, PulseAudio, PipeWire MemFd Zero-Copy,
  JACK RT Lock-Free, ALSA `mmap`, CoreAudio HAL when loaded) in Settings >
  Audio, and inspect the live audio backend, buffer period, loaded low-latency
  outputs, and zero-copy ring mode in Stats, Plugin Manager > Performance, and
  `get_audio_backend_info`. Backed by OS mirrored virtual-memory ring buffers
  (`memfd_create`/`mach_vm_remap`/`VirtualAlloc2` with Bip-Buffer fallback),
  wait-free triple buffers, sub-256-frame clock-driven unified `monitoring-mix`
  across Windows, Linux, and macOS, AArch64 NEON SIMD, Windows ASIO
  hardware-clock PLL, MMCSS `Pro Audio` scheduling, Windows WASAPI
  `IAudioClient3` shared streams and opt-in Exclusive Mode, Linux RT-safe
  lock-free JACK2 input/output (`raw_audio_monitoring`), ALSA `mmap` capture
  with fused `S24_3LE` widening, native PipeWire `SPA_DATA_MemFd` zero-copy
  audio capture/output, and macOS CoreAudio HAL zero-copy monitoring
  (`AudioDeviceCreateIOProcID`), RT-safe `mac-capture` audio with configurable
  32–256 frame buffer sizes and Aggregate Device channel offsets, and Apple
  Silicon `os_workgroup_t` thread membership. Audio monitoring on Windows is
  back on the ordinary one-second WASAPI buffer: with a low-latency stream, a
  device with a short period could stay silent. If a device refuses the audio,
  the log now says why, once. OBS then tries again after 1 to 30 seconds instead
  of about 100 times a second, and at once when the chosen device is back.
  PipeWire, CoreAudio HAL, and JACK capture now advance timestamps across split
  512-frame chunks instead of reusing one timestamp per callback (fixing fake
  async clock-drift warping on larger quanta), PipeWire capture clamps
  negotiated channels to its initialized ring count, and PipeWire audio output
  sizes its buffers for server quanta up to 8192 frames. PipeWire audio capture
  and output stay inside the memory the server describes: a capture drops a
  buffer whose data runs past its block and reads no more from each channel
  than the smallest holds, and an output writes no more than every channel's
  block holds (#7694). On macOS, CoreAudio
  capture now stops its AudioUnit cleanly on disconnect or teardown, honors the
  `CoreAudio (Legacy AudioQueue)` override, maps multi-channel layouts via
  `convert_ca_speaker_layout`, and CoreAudio HAL monitoring resamples to the
  output device's channel layout (falling back to AudioQueue on unsupported
  layouts) instead of dropping channels on mono headsets.
  *Windows, Linux, macOS*, 2026-12-09. Issues
  [#6353](https://github.com/obs-rust/obs-studio/issues/6353),
  [#8000](https://github.com/obs-rust/obs-studio/issues/8000),
  [#8111](https://github.com/obs-rust/obs-studio/issues/8111),
  [#8114](https://github.com/obs-rust/obs-studio/issues/8114), PRs
  [#6360](https://github.com/obs-rust/obs-studio/pull/6360),
  [#6377](https://github.com/obs-rust/obs-studio/pull/6377),
  [#8009](https://github.com/obs-rust/obs-studio/pull/8009),
  [#8030](https://github.com/obs-rust/obs-studio/pull/8030).

- **`Auto (<resolved>)` Audio Backend selector with Legacy overrides.**
  Settings → Audio → Audio Backend defaults to `"auto"` (migrating saved
  `"default"` profiles seamlessly), automatically ranking the lowest-latency
  usable backend on each OS (`Auto (PipeWire)` on Linux when PipeWire is
  reachable, `Auto (WASAPI Low-Latency)` on Windows, `Auto (CoreAudio HAL)` on
  macOS) while offering explicit `ASIO (Low-Latency)` and `Legacy` fallback
  overrides (`WASAPI (Legacy Shared)`, `ALSA (Legacy RW)`, `PulseAudio
  (Legacy)`, `CoreAudio (Legacy AudioQueue)`) that toggle cleanly in both
  directions on existing global audio sources, and reporting `configured`,
  `mode`, `resolved_backend`, and `legacy_mode` in Stats, Performance, and
  `get_audio_backend_info`. Shared-mode Windows WASAPI microphone capture
  defaults to the standard 5-second `IAudioClient::Initialize` buffer (with
  `IAudioClient3` low-latency shared mode explicitly opt-in per source) and
  logs buffer discontinuities with rate limiting. *Windows, Linux, macOS*,
  2026-12-10. Issues
  [#6438](https://github.com/obs-rust/obs-studio/issues/6438),
  [#8110](https://github.com/obs-rust/obs-studio/issues/8110), PR
  [#6458](https://github.com/obs-rust/obs-studio/pull/6458).

- **ALSA capture comes back after a buffer overrun, and Legacy RW survives a
  restart.** When OBS stalled for longer than the device's buffer, an ALSA
  source with `mmap` capture (the default) stayed silent until it was opened
  again; it now starts again by itself. `ALSA (Legacy RW)` also applies when
  the source is created, not only when its settings change. *Linux*,
  2026-12-13. Issues
  [#6718](https://github.com/obs-rust/obs-studio/issues/6718),
  [#6719](https://github.com/obs-rust/obs-studio/issues/6719).

- **ALSA `mmap` handles padded/strided PCM layouts and spaces drained backlog
  timestamps.** ALSA `mmap` capture now validates channel area alignment and
  stride before zero-copy handoff—repacking strided, padded, or non-contiguous
  plugin/hardware PCM layouts (including `S24_3LE`) cleanly instead of emitting
  garbled audio—and accounts for queued frames when draining multi-period
  backlogs so timestamps remain monotonically spaced. *Linux*, 2026-12-27.
  Issue [#8113](https://github.com/obs-rust/obs-studio/issues/8113).

- **Ultra-low-latency Virtual Microphone backends with `Auto (<resolved>)` and Legacy overrides.**
  Virtual Camera Configuration exposes an `"audio_backend"` selector defaulting
  to `"auto"` (`Auto (WASAPI Low-Latency)` on Windows, `Auto (PipeWire Native)`
  on Linux, `Auto (CoreAudio HAL 128f)` on macOS) with explicit `ASIO` and
  `Legacy` overrides. Windows Virtual Microphone upgrades from 100 ms polled
  shared WASAPI + mutex ring to `IAudioClient3::InitializeSharedAudioStream`,
  event-driven `AUDCLNT_STREAMFLAGS_EVENTCALLBACK`, lock-free `spsc_fifo`, and
  MMCSS `"Pro Audio"` (~100 ms → ~5–10 ms) plus optional `asio_output` routing;
  macOS Virtual Microphone drops its CoreAudio HAL period from 512f to 128f
  (2.67 ms @ 48 kHz) with contiguous two-segment `vmic_shm` copies. *Windows,
  Linux, macOS*, 2026-12-10. Issue
  [#6436](https://github.com/obs-rust/obs-studio/issues/6436), PR
  [#6458](https://github.com/obs-rust/obs-studio/pull/6458).

- **PipeWire live audio node picker and Linux Tools → Low-Latency Audio Outputs UI.**
  `pipewire_audio_capture` and `pipewire_audio_output` populate `device_id` as
  an editable dropdown (`OBS_COMBO_TYPE_EDITABLE`) discovered via bounded
  PipeWire `pw_registry` enumeration (so Settings → Audio global Mic/Aux
  dropdowns list live PipeWire nodes), and Tools → Low-Latency Audio Outputs
  provides a runtime-discovered dialog to configure, start/stop, persist, and
  monitor `pipewire_audio_output` and `jack_output`. *Linux*, 2026-12-10.
  Issue [#6433](https://github.com/obs-rust/obs-studio/issues/6433), PR
  [#6458](https://github.com/obs-rust/obs-studio/pull/6458).

- **Hardware-clock-driven lock-free `monitoring_mix_pull` and mirrored-VM rings across audio backends.**
  `monitoring-mix` traverses double-buffered atomic source/output snapshots with
  zero mutexes on the RT pull path, suspends the fallback software timer loop
  whenever an active low-latency audio output (`pipewire_audio_output`,
  `jack_output`, `asio_output`) drives `monitoring_mix_pull()` directly on its
  hardware quantum, exposes `clock_mode` (`hardware_pull` vs `timer`) in
  `get_monitoring_mix_info` and `AudioBackendInfo`, and upgrades macOS CoreAudio
  HAL monitoring rings to OS mirrored virtual memory (`ContiguousSpscFifo`).
  Per-channel monitoring-mix FIFO writes and reads are bounded by the minimum
  available frames across all channels so stereo L/R rings stay in lockstep,
  shared `mix_buffer` writes/dispatch are serialized with a non-blocking atomic
  guard, and source volume updates are read atomically without racing RT pulls.
  *Windows, Linux, macOS*, 2026-12-10. Issues
  [#6434](https://github.com/obs-rust/obs-studio/issues/6434),
  [#8115](https://github.com/obs-rust/obs-studio/issues/8115), PR
  [#6458](https://github.com/obs-rust/obs-studio/pull/6458).

- **Virtual Camera & Virtual Microphone hardening, per-stage latency telemetry, and low-latency sync hold.**
  Hardens the macOS Virtual Microphone shared-memory ring (`O_CREAT | O_EXCL`
  mode `0600` with owner/mode verification, immutable validated geometry views,
  and clamped ring counters), detaches raw outputs from removed view mixes in
  `output_frames()` and `DestroyVirtualCamView()` to eliminate a freed
  `video_t` use-after-free on Virtual Camera stop, and adds per-stage latency
  instrumentation (`vcam_sync_hold_*_ns`, `vcam_write_*_ns`, `vcam_lead_ns`,
  `audio_max_buffering_ms`, `ci/vcam_av_sync.py stages`) plus opt-in
  `low_latency_sync` hold bounding on Linux Virtual Camera. *Windows, Linux,
  macOS*, pending merge. Issues
  [#6489](https://github.com/obs-rust/obs-studio/issues/6489),
  [#6487](https://github.com/obs-rust/obs-studio/issues/6487),
  [#4119](https://github.com/obs-rust/obs-studio/issues/4119).
- **An encoder on a removed view no longer points at freed memory.** When a
  plugin removes a view (`obs_view_remove()`), a video encoder it had given
  that view's video is detached as the view's outputs already were: its
  width and height read 0 instead of freed memory. *Windows, Linux, macOS*,
  pending merge. Issue
  [#7707](https://github.com/obs-rust/obs-studio/issues/7707), PR
  [#8378](https://github.com/obs-rust/obs-studio/pull/8378).
- **A GPU encoder on a removed view no longer leaves a thread behind.** When
  a plugin removes a view while a hardware (texture) encoder is still
  recording or streaming from it, the view's GPU encode thread and its encode
  textures are now freed with the view instead of waiting forever. *Windows,
  Linux, macOS*, pending merge. Issue
  [#7707](https://github.com/obs-rust/obs-studio/issues/7707).
- **Outputs and encoders survive the canvas they record.** When a plugin
  releases a canvas while an output or encoder still uses its video, the
  output and encoder now let go of it, report no size and can be started
  again on another video. Before, they kept the freed video, and a hardware
  (texture) encoder left the canvas's GPU encode thread running. *Windows,
  Linux, macOS*, pending merge. Issue
  [#7707](https://github.com/obs-rust/obs-studio/issues/7707).
- **Outputs and encoders follow a canvas's video reset.** When a plugin
  resets a canvas's video (`obs_canvas_reset_video()`), the outputs and
  encoders set up on the canvas's video now move to its new video, report
  the new size and start on it, as they already did for a full video reset.
  Before, they kept the freed video. *Windows, Linux, macOS*, pending merge.
  Issue [#7707](https://github.com/obs-rust/obs-studio/issues/7707).
- **An encoder with a frame rate divisor lets go of a removed view.** When a
  plugin removes a view or releases a canvas whose video an encoder with a
  frame rate divisor uses (`obs_encoder_set_frame_rate_divisor()`), the
  encoder now reports no video instead of the reduced-rate video it had made
  of the freed one, and can be given another video. *Windows, Linux, macOS*,
  pending merge. Issue
  [#7707](https://github.com/obs-rust/obs-studio/issues/7707).

### Scenes and UI

- **Virtual Camera says when a build does not include it.** An app without
  the camera extension no longer asks macOS to install it. **Start Virtual
  Camera** says that this build of OBS-Studio-Rust has no virtual camera,
  instead of showing a system error or pointing to System Settings. *macOS*,
  2027-01-02.
  Issue [#8465](https://github.com/obs-rust/obs-studio/issues/8465).
- **Compact transition controls in the portrait Studio Mode.** With the
  portrait/vertical Studio Mode layout, the Transition button, the quick
  transitions and the T-bar are one row between the two previews, so both
  previews get more height. The row wraps when the window is too narrow.
  The landscape layout is as before. *All*, pending merge. Issue
  [#4842](https://github.com/obs-rust/obs-studio/issues/4842).

- **Wayland tray activation diagnostics.** Tray Show reserves the desktop's activation token for the main window while restoring child dialogs, and logs whether a token was supplied without revealing it. *Linux*, pending merge. Issue [#7134](https://github.com/obs-rust/obs-studio/issues/7134).

- **Interactive Companion (Vertical) Canvas preview editing, shared SourceTree, and vertical hotkeys.** `OBSBasicPreview` and `SourceTree` are now parameterized by target canvas and active-scene provider (preserving Main canvas behavior unchanged). In `Independent Vertical Scenes` mode, the Vertical Canvas dock embeds a live interactive 9:16 `OBSBasicPreview` supporting direct click-select, drag, resize, Alt-crop, rotation, edge/center snapping, right-click Transform menus, and scene-scoped Undo/Redo (`Undo.Transform`) alongside a full `SourceTree` widget with drag-reorder, groups, eye/lock toggles, and hover/selection sync (gizmos stay disabled in `Mirror` mode). Dedicated `OBSBasic.CompanionCanvas.*` hotkeys allow switching vertical scenes and starting/stopping vertical recording and streaming. *All*, pending merge. Issue [#7472](https://github.com/obs-rust/obs-studio/issues/7472) (part of [#7468](https://github.com/obs-rust/obs-studio/issues/7468)).

- **Separate Companion (Vertical) Canvas scenes, sources, and optional Main scene linking.** The Companion Canvas now supports switching between `Mirror Main Canvas` (default for existing profiles) and `Independent Vertical Scenes` mode without losing saved vertical scenes. In Independent mode, the dock exposes dedicated `Vertical Scenes` and `Vertical Sources` panels backed by real companion-canvas-owned scenes (isolated from Main's scenes and persisted with the scene collection), allowing creators to add shared existing sources (e.g., Facecam or Gameplay Capture without duplicating hardware capture handles or double-mixing audio) alongside vertical-only overlays, manage visibility/locks/order/properties/filters/transforms, and optionally link Main scenes to Vertical scenes by UUID with 🔗 badges for automatic scene switching. *All*, pending merge. Issue [#7471](https://github.com/obs-rust/obs-studio/issues/7471) (part of [#7468](https://github.com/obs-rust/obs-studio/issues/7468)).

- **Independent Companion (Vertical) Canvas RTMP streaming and per-canvas settings dialog.** The companion canvas dock now includes an independent `Stream Vertical` (or `Stream Landscape`) button, a `⚙` `Vertical / Companion Canvas Settings` dialog for per-canvas resolution presets, linked output triggers (`Stream companion when streaming main`), independent vertical recording overrides (encoder, bitrate, container format, save path — defaulting to Inherit from Main), and independent RTMP/RTMPS streaming destination, stream key, encoder, bitrate, and audio track selection with dedicated Vertical LIVE status bar indicators and strict fault isolation from Main outputs. *All*, pending merge. Issue [#7470](https://github.com/obs-rust/obs-studio/issues/7470) (part of [#7468](https://github.com/obs-rust/obs-studio/issues/7468)).

- **Automatic Companion Canvas deferral when Aitum Vertical is loaded.** When `vertical-canvas` (`Aitum/obs-vertical-canvas`) or `aitum-stream-suite` is loaded, OBS-Studio-Rust automatically pauses the built-in Companion Vertical Canvas without mutating saved profile settings or companion scenes, avoiding duplicate GPU compositing, hardware encoder contention, and double linked recordings/streams; disabling or uninstalling the plug-in restores the built-in canvas automatically on next launch. *All*, pending merge. Issue [#7475](https://github.com/obs-rust/obs-studio/issues/7475) (part of [#7468](https://github.com/obs-rust/obs-studio/issues/7468)).

- **Independent Companion (Vertical) Canvas recording, stream-linked recording triggers, and dual status bar indicators.** The companion canvas dock now provides an independent Start/Stop Vertical (or Landscape) Recording button, separate linked triggers (`Record companion when streaming main` and `Record companion when recording main`, migrating legacy simultaneous-recording profiles), ownership-aware stopping so manual vertical recordings survive main stream/record stops, fault isolation from Main outputs, and dedicated Main vs. Vertical status bar indicators and timers. *All*, pending merge. Issue [#7469](https://github.com/obs-rust/obs-studio/issues/7469) (part of [#7468](https://github.com/obs-rust/obs-studio/issues/7468)).

- **Native Portrait (9:16 mobile) + Landscape (16:9 desktop) companion canvas and simultaneous recording.** View → Docks → Portrait / Landscape Canvas provides a built-in companion `obs_canvas_t` that automatically pairs a vertical 9:16 mobile canvas with a horizontal 16:9 desktop canvas (or vice versa), mirrors the active Program scene with Fill (center-crop) or Fit (letterbox) scaling without double-mixing audio, exposes the companion canvas to Enhanced Broadcasting / Multitrack Video, and can simultaneously record `<name>_portrait.<ext>` (or `<name>_landscape.<ext>`) in lockstep with main recording (including pause/unpause and auto-remux). *All*, pending merge. Issue [#6368](https://github.com/obs-rust/obs-studio/issues/6368).

- **accept C hexadecimal prefixes in config integers.** Configuration integer values accept the optional hexadecimal prefix after the sign, matching C. *All*, 2026-10-20. Issue [#1531](https://github.com/obs-rust/obs-studio/issues/1531), PR [#1532](https://github.com/obs-rust/obs-studio/pull/1532).
- Remux queue path and processing-state changes notify views with valid cell ranges. *All*.

- The remux queue updates its insertion row consistently when processing starts and finishes. *All*.

- **Remux warns about a shared target file.** When two recordings in one
  Remux Recordings batch would be written to the same file (for example
  `capture.flv` and `capture.mkv` both to `capture.mp4`), the dialog names
  the file and doesn't start, instead of keeping only the last result.
  Fixes upstream obsproject/obs-studio#14297. *All*, pending merge. Issue
  [#6137](https://github.com/obs-rust/obs-studio/issues/6137).

- **Wayland global hotkeys.** On Wayland, hotkeys and push-to-talk work
  while another window has focus, through the desktop's GlobalShortcuts
  portal. Each shortcut is named by its actions in the desktop's shortcut
  list, Settings > Hotkeys shows whether global hotkeys work (with a marker
  on each key) and can open the desktop's shortcut editor. Cancelling the
  desktop's dialog after only a shortcut's description changed — an action
  moved onto an already-approved key — keeps the approved keys bound with
  the description they were approved with, instead of unbounding every key
  until Ask again. *Linux*,
  2026-10-11. Issues
  [#240](https://github.com/obs-rust/obs-studio/issues/240),
  [#255](https://github.com/obs-rust/obs-studio/issues/255),
  [#347](https://github.com/obs-rust/obs-studio/issues/347),
  [#408](https://github.com/obs-rust/obs-studio/issues/408),
  [#474](https://github.com/obs-rust/obs-studio/issues/474),
  [#790](https://github.com/obs-rust/obs-studio/issues/790), PRs
  [#245](https://github.com/obs-rust/obs-studio/pull/245),
  [#256](https://github.com/obs-rust/obs-studio/pull/256),
  [#348](https://github.com/obs-rust/obs-studio/pull/348),
  [#409](https://github.com/obs-rust/obs-studio/pull/409),
  [#475](https://github.com/obs-rust/obs-studio/pull/475),
  [#791](https://github.com/obs-rust/obs-studio/pull/791),
  [#2669](https://github.com/obs-rust/obs-studio/pull/2669).
- **Help → Discord opens the OBS Rust server.** The Help menu's Discord
  item opens the OBS Rust Discord, where this build's bugs and questions
  belong, instead of upstream OBS Studio's server. *All*, 2026-10-24.
  Issue [#2097](https://github.com/obs-rust/obs-studio/issues/2097).
- **Clear protest-fork identity in README, About dialog, and Help links.**
  `README.md`, the About dialog (`OBS-Studio-Rust`), and `Help → Help Portal` /
  `Help → Visit Website` clearly state that OBS-Studio-Rust is an independent
  protest fork of OBS Studio — not affiliated with or endorsed by upstream OBS
  Studio or the OBS Project — with long-standing upstream bugs finally fixed,
  routing support and contribution links to `obs-rust`. *All*, pending merge.
- **Fallback warning.** When a feature falls back to a less safe mode so
  that it keeps working (for example a browser source without the Chromium
  sandbox), OBS logs it at error level and shows a warning with a 3-second
  countdown that accepts the fallback, once per session. Plugins call
  `obs_frontend_warn_fallback()` ([fallback-warning.md](fallback-warning.md));
  the browser source uses it when the Chromium sandbox can't work. *All*,
  2026-10-25. Issue
  [#2218](https://github.com/obs-rust/obs-studio/issues/2218), PRs
  [#2238](https://github.com/obs-rust/obs-studio/pull/2238),
  [obs-rust/obs-browser#8](https://github.com/obs-rust/obs-browser/pull/8).
- **No upstream release notes or donor list downloads.** The What's New
  dialog, which showed upstream OBS Studio's release notes from
  obsproject.com, is off by default (`ENABLE_WHATSNEW=OFF`); a build that
  turns it on reads `whatsnew.json` from the obs-rust release assets
  ([#1882](https://github.com/obs-rust/obs-studio/issues/1882)). The About
  box no longer downloads upstream's Patreon list; it links to the
  obs-rust repository instead. Two obsproject.com data feeds stay on
  because they are data only and useful: the streaming-service list
  (`plugins/rtmp-services/data/package.json`) and the game-capture
  compatibility list (`plugins/win-capture/data/package.json`).
  `ci/test_no_upstream_runtime_feeds.py` keeps the allow-list. *All*,
  2026-10-21. Issue
  [#1732](https://github.com/obs-rust/obs-studio/issues/1732).

### Performance

- **A hidden companion canvas stops compositing.** With the Portrait /
  Landscape canvas enabled and its dock closed or tabbed away, OBS no
  longer composites that canvas every frame. A canvas renders while
  something shows it or records or streams it, and starts again as soon
  as its dock is shown. *All*, pending merge.
  Issue [#7455](https://github.com/obs-rust/obs-studio/issues/7455).

- **Image sources load in the background.** A scene collection with
  Image sources opens without waiting for each picture to decode: the
  pictures decode side by side and appear a moment after the window. On an
  i7-8700K, seven Image sources used to hold startup back 570 ms. Slideshow
  pictures still load as before. An Image source added while OBS runs (the
  Add Source dialog, an obs-websocket `CreateInput`) decodes at once again,
  even while a scene collection is still loading, so its size and a
  screenshot are there right away. Changing an Image source's file while
  its picture still decodes waits for that decode instead of freeing the
  path it reads. *All*, 2026-12-01.
  Issues [#6084](https://github.com/obs-rust/obs-studio/issues/6084),
  [#6676](https://github.com/obs-rust/obs-studio/issues/6676),
  [#7018](https://github.com/obs-rust/obs-studio/issues/7018).

- **Volume meters repaint only when they change.** The audio mixer's meters
  no longer repaint 60 times a second while the mixer is hidden, OBS is
  minimized or every source is silent; a meter stops about 20 s after its
  last sound, when its peak hold falls back. *All*, 2026-10-17. Issue
  [#1281](https://github.com/obs-rust/obs-studio/issues/1281), PR
  [#1307](https://github.com/obs-rust/obs-studio/pull/1307).
- **No crash when audio arrives early.** OBS could crash at the start when a
  source already sent audio while the first volume meter was still being
  built. *All*, pending merge. Issue
  [#7392](https://github.com/obs-rust/obs-studio/issues/7392).
- **Faster launch on NVIDIA machines.** 4.3 times faster to the main window
  and 19 % less memory on an NVIDIA streaming machine (see the README): the
  VAAPI probe skips decode-only drivers, the NVENC test result is reused
  while the driver does not change, the AppImage loads only NVIDIA's EGL
  vendor, and the GPU status probe runs on a thread. *Linux*, 2026-10-17.
  Issues [#1168](https://github.com/obs-rust/obs-studio/issues/1168),
  [#1170](https://github.com/obs-rust/obs-studio/issues/1170),
  [#1171](https://github.com/obs-rust/obs-studio/issues/1171),
  [#1172](https://github.com/obs-rust/obs-studio/issues/1172), PRs
  [#1175](https://github.com/obs-rust/obs-studio/pull/1175),
  [#1176](https://github.com/obs-rust/obs-studio/pull/1176),
  [#1177](https://github.com/obs-rust/obs-studio/pull/1177),
  [#1178](https://github.com/obs-rust/obs-studio/pull/1178).
- **Faster scene collection discovery.** OBS spends less time listing large
  scene collections at startup. *All*, 2026-12-14. Issue
  [#6577](https://github.com/obs-rust/obs-studio/issues/6577), PR
  [#6748](https://github.com/obs-rust/obs-studio/pull/6748).
- **Settings load and save faster.** Storing and reloading scene collections,
  profiles and source settings no longer takes about a third longer than the
  original C code: the JSON round trip is 28-32 % faster than before. *All*,
  2026-10-19. Issue
  [#1452](https://github.com/obs-rust/obs-studio/issues/1452), PR
  [#1461](https://github.com/obs-rust/obs-studio/pull/1461).
- **Formatted UI text builds faster.** Messages that substitute `$1`..`$4`
  values no longer rescan and rebuild the string once per value: 27 % faster
  for a short message and 5 % faster for a 4 KB one, both now ahead of the
  original C code. *All*, 2026-10-21. Issue
  [#1296](https://github.com/obs-rust/obs-studio/issues/1296), PR
  [#1619](https://github.com/obs-rust/obs-studio/pull/1619).
- **Audio thread regularity in the log.** The profiler output at quit shows
  how regularly the audio thread mixes (the share of ticks within ±2 % of
  the 21.3 ms period at 48 kHz), next to the graphics thread's line, so a
  log shows when audio ran late. *All*, 2026-11-26. Issue
  [#5769](https://github.com/obs-rust/obs-studio/issues/5769), PR
  [#5774](https://github.com/obs-rust/obs-studio/pull/5774).
- **Source profiler setting.** Settings → Advanced → General could turn on
  the per-source profiler ("Measure the render time of each source", CPU
  time, and "Also measure GPU time"), with no restart; both were off by
  default. Removed again in #5956: a run (Plugin Manager → Performance,
  obs-websocket or obs-mcp) turns the profiler on, and the log names each
  run's start and end. GPU time comes from Direct3D 11
  and OpenGL; the Metal renderer gives none yet. The profiler also keeps
  each source's own render
  time, without the sources drawn inside a scene or below a filter, for
  the plugin diagnostics of
  [#4513](https://github.com/obs-rust/obs-studio/discussions/4513). *All*,
  2026-11-28; GPU time pending merge. Issues
  [#5890](https://github.com/obs-rust/obs-studio/issues/5890) and
  [#5925](https://github.com/obs-rust/obs-studio/issues/5925); removed
  pending merge, issue
  [#5956](https://github.com/obs-rust/obs-studio/issues/5956).
- **Slow sources named in the log.** While the source profiler is on, a
  source that takes longer than one frame in its tick or in its own render
  writes a warning that names the source and its plugin, for example
  `Source 'Camera 2' (plugin: distroav) took 41.2 ms in video_render
  (limit 16.6 ms)`. A scene with a slow item names the item. At most one
  line a minute for each source and phase, with a count of the others.
  *All*, pending merge. Issue
  [#5903](https://github.com/obs-rust/obs-studio/issues/5903).
- **Each plugin's render time at the end of the log.** When OBS quits
  after the source profiler was on, the log gets one block with a line
  for each plugin: its sources' render and tick time per frame (CPU
  time), the highest render time of one frame, and how many frames it
  made late, for example `distroav: render 1.24 ms per frame (max 41.20
  ms), tick 0.02 ms per frame, 3 late frames`. *All*, pending merge.
  Issue [#5936](https://github.com/obs-rust/obs-studio/issues/5936).
- **Profiling runs for remote control.** A client can start the source
  profiler for a set time or until it stops it, and read each plugin's
  and source's render and tick time per frame and late frames as JSON,
  through four procs on the global proc handler, with a signal when a
  timed run ends (`docs/source-profiler.md`). This is the base for
  obs-websocket and obs-mcp requests and the Plugin Manager view. *All*,
  pending merge. Issue
  [#5939](https://github.com/obs-rust/obs-studio/issues/5939).
- **Source profiler tools in obs-mcp.** An agent can start a profiling
  run (`profiler_start`, for a set time or until `profiler_stop`), wait
  for it to end (`wait_for` with `profiler_run_ended`) and read each
  plugin's and source's CPU time and late frames (`profiler_results`),
  in the running app or a headless instance. *All*, pending merge. Issue
  [#5944](https://github.com/obs-rust/obs-studio/issues/5944).
- **Source profiler runs over obs-websocket.** A websocket client can start
  a profiling run, get an event when a timed run ends, and read each
  plugin's and source's CPU time and late frames, through vendor requests
  of the vendor `obs-studio-rust` (`CallVendorRequest`), with no change to
  the obs-websocket plugin (`docs/source-profiler.md`). *All*, pending
  merge. Issue
  [#5947](https://github.com/obs-rust/obs-studio/issues/5947).
- **Performance page in the Plugin Manager.** Plugin Manager → Performance
  measures for a set time or until Stop, and shows each plugin's render
  and tick time per frame and late frames, with its sources under it. A
  run that obs-websocket or obs-mcp started shows there too. Each option
  and column has a tooltip. The page says what measuring costs: about 2 %
  CPU time, about 5 % with GPU time (#6089). *All*, pending merge. Issue
  [#5952](https://github.com/obs-rust/obs-studio/issues/5952).
- **Profiler runs in the log.** Each source profiler run writes one line
  when it starts (its duration or "until stopped", and CPU or CPU and
  GPU) and one when it ends (stopped, finished, or stopped at shutdown,
  with its profiled frames), whoever started it. *All*, pending merge.
  Issue [#5956](https://github.com/obs-rust/obs-studio/issues/5956).
- **GPU time per plugin and source.** A profiler run with GPU timing
  gives each plugin's and source's own GPU time per frame, without the
  sources drawn inside a scene, group, filter or transition, so the plugin
  rows add up to the frame. Plugin Manager → Performance has "Also measure
  GPU time" and an Avg GPU column; obs-websocket and obs-mcp results have
  `gpu_render_avg_ns` and `gpu_render_max_ns`; the plugin totals at exit
  add a GPU part. OpenGL and Direct3D 11; the Metal renderer has no GPU
  timers. *All*, pending merge. Issue
  [#5957](https://github.com/obs-rust/obs-studio/issues/5957).
- **Video frame queues per plugin and source.** A profiler run shows, for
  each source that sends its own frames (NDI, media, capture cards), how
  many frames waited to be drawn, how many were skipped or turned away
  because the queue was full, and the frame rates it sent and that were
  drawn. Plugin Manager → Performance has Max queued and Dropped columns;
  obs-websocket and obs-mcp results have the fields, and the plugin totals
  at exit name dropped and refused frames. *All*, pending merge. Issue
  [#5992](https://github.com/obs-rust/obs-studio/issues/5992).
- **Audio queues per plugin and source.** A profiler run shows, for each
  source with its own audio, how much audio waited to be mixed, how much
  audio buffering OBS added because the source's audio came late, how
  much audio it dropped, and how often it restarted the source's audio.
  Plugin Manager → Performance has Max audio and Audio issues columns;
  obs-websocket and obs-mcp results have the fields, and the plugin totals
  at exit name them. *All*, pending merge. Issue
  [#5996](https://github.com/obs-rust/obs-studio/issues/5996).
- **Time in audio filters per plugin and source.** A profiler run shows,
  for each audio filter, how long its audio processing took per frame,
  its slowest call and its calls. Plugin Manager → Performance has an
  Audio filter column; obs-websocket and obs-mcp results have the fields,
  and the plugin totals at exit name them. *All*, pending merge. Issue
  [#6015](https://github.com/obs-rust/obs-studio/issues/6015).
- **Time in encoders per plugin and encoder.** A profiler run shows, for
  each video and audio encoder, how long its encode calls took per frame,
  its slowest call and its calls, also for a plugin with encoders and no
  sources. Plugin Manager → Performance has an Encode column with the
  encoders under their plugins; obs-websocket and obs-mcp results have
  the fields, and the plugin totals at exit name them. *All*, pending
  merge. Issue [#6046](https://github.com/obs-rust/obs-studio/issues/6046).
- **Time in outputs per plugin and output.** A profiler run shows, for
  each output, how long it took to take its video, audio or encoded
  packets per frame (sending NDI, writing a recording), its slowest call
  and its calls. Plugin Manager → Performance has an Output column with
  the outputs under their plugins; obs-websocket and obs-mcp results have
  the fields, and the plugin totals at exit name them. *All*, pending
  merge. Issue [#6057](https://github.com/obs-rust/obs-studio/issues/6057).
- **Time in settings calls per plugin and object.** A profiler run shows,
  for each source, encoder and output, how long its `update` (apply
  settings) and `get_properties` (build the Properties window) calls took,
  the slowest call and the calls. Plugin Manager → Performance has a
  Settings column with the objects under their plugins; obs-websocket and
  obs-mcp results have the fields, and the plugin totals at exit name
  them. *All*, pending merge. Issue
  [#6085](https://github.com/obs-rust/obs-studio/issues/6085).
- **GPU memory per plugin and source.** A profiler run shows, for each
  source, the GPU memory of the textures and buffers it made through OBS:
  live at the end, the peak during the run, and how many it made and
  freed. A source destroyed with resources still alive is marked removed
  (a leak). Plugin Manager → Performance has a GPU memory column;
  obs-websocket and obs-mcp results have the fields, and the plugin totals
  at exit give the peak and any resources not freed. *All*, pending
  merge. Issue [#6087](https://github.com/obs-rust/obs-studio/issues/6087).
- **GPU time of each source on OpenGL.** The per-source profiler's GPU
  timing (for example in a source profiler dock) now gives each source's
  GPU render time with the OpenGL renderer too; before, it was always 0
  there. Where the driver has no timestamp queries (macOS), OBS times with
  chained elapsed-time queries; the log says which. *Linux, macOS*,
  pending merge. Issue
  [#5924](https://github.com/obs-rust/obs-studio/issues/5924).
- **Many sources with one name load fast.** Giving the next copy of a
  name its `" 2"`, `" 3"`, ... suffix no longer checks every suffix from 2
  again: 20,000 sources that share a name are created in 1.5 s instead of
  40 s, and other threads that look sources up are not held up for that
  long. The names given out are
  the same as before, a freed suffix included. *All*, pending merge.
  Issue [#6515](https://github.com/obs-rust/obs-studio/issues/6515).

### Stability

- **PipeWire capture connection failures return cleanly.** A failed capture connection no longer risks hanging OBS while its capture thread starts. *Linux*, pending merge. Issue [#3594](https://github.com/obs-rust/obs-studio/issues/3594).

- **Capture sources start enabled.** Audio capture started by a source's create callback sees its initialized enabled state and flags; source creation no longer rewrites unchanged flags while capture is running. *All*, pending merge. Issue [#3505](https://github.com/obs-rust/obs-studio/issues/3505).

- **A frozen macOS Screen Capture says so in the log.** When the source
  stops receiving frames, one warning every 30 s names the gap in seconds
  and whether frames stopped arriving or are arriving but cannot be
  published; the last frame stays on screen and the recording continues.
  *macOS*, pending merge. Issue
  [#2223](https://github.com/obs-rust/obs-studio/issues/2223).
- **OBS ends when a plugin blocks its exit.** When OBS has finished its
  shutdown but the process does not end within 10 s (for example, a
  plugin's static destructor waits for a thread that never stops), OBS
  writes `exit-watchdog: exit did not finish in 10 s ...` to its log and
  ends with exit code 124, instead of staying in the background without a
  window. *Linux, macOS*, pending merge. Issue
  [#4065](https://github.com/obs-rust/obs-studio/issues/4065).
- **The exit watchdog names the plugin.** The line names the library OBS
  waits in and the plugin that loaded it, also a library a plugin loaded
  itself, for example `... is blocking in libremidi.so.4 (loaded by
  advanced-scene-switcher.so); ending the process`. *Linux, macOS*,
  pending merge. Issue
  [#4525](https://github.com/obs-rust/obs-studio/issues/4525). On
  *Windows x64* the line names the DLL too, also when a DLL blocks while
  Windows unloads it at exit: the helper process walks OBS's stack from
  outside. Issue
  [#4589](https://github.com/obs-rust/obs-studio/issues/4589).
- **The exit watchdog on Windows.** When a plugin DLL blocks while Windows
  unloads it at exit (for example, its static destructor waits for a
  signal that never comes), OBS still ends after 10 s, with the same
  `exit-watchdog: ...` line in its log and exit code 124. A small helper
  process, `obs-exit-watchdog.exe` next to `obs64.exe`, starts with OBS
  (log: `Exit watchdog: helper process started`) and ends it from outside.
  *Windows*, pending merge. Issue
  [#4589](https://github.com/obs-rust/obs-studio/issues/4589).
- Repeated null-output encoding sessions reclaim complete stop threads. *All*.
- **No swscale warning for every JPEG.** Loading a JPEG image (Image
  Source, Image Slide Show) no longer logs FFmpeg's "deprecated pixel
  format used, make sure you did set range correctly" once per image or
  slide; the colours are unchanged. *All*, pending merge. Issue
  [#2334](https://github.com/obs-rust/obs-studio/issues/2334).

- **preserve empty item types for defaults.** Empty settings items retain their type when an incompatible default is supplied. *All*, 2026-10-20. Issue [#1528](https://github.com/obs-rust/obs-studio/issues/1528), PR [#1530](https://github.com/obs-rust/obs-studio/pull/1530).
- Callback parameters that exactly fill a fixed calldata buffer are preserved. *All*.
- Signal handlers release their storage when the last reference-holding callback removes itself. *All*.
- Global signal callbacks can disconnect themselves during delivery. *All*.
- Callbacks that emit nested signals can still remove the currently executing callback. *All*.
- Recursive emission of a signal no longer skips remaining subscribers after a callback removes itself. *All*.
- Signal callbacks can register additional callbacks and then remove themselves safely. *All*.
- Global signal callbacks can register additional global callbacks and then remove themselves safely. *All*.
- Global signal callbacks that emit nested signals or disconnect other global callbacks no longer skip or remove the next global callback. *All*.

- **Diagnostics when video fails to start.** When video fails to start on
  Wayland, the log shows the EGL error and the display variables, and OBS
  cleans up without leaks. *Linux*, 2026-10-13. Issue
  [#633](https://github.com/obs-rust/obs-studio/issues/633), PR
  [#655](https://github.com/obs-rust/obs-studio/pull/655).
- **Slow GPU usage sources do not stall the label.** After a slow reading
  the `GPU: x%` label is updated less often (up to every 30 s), a reading
  that is too old shows `GPU: n/a` with "The GPU reading is late.", and a
  source that is slow three times in a row is not asked again in that
  session, with one log line. *All*, 2026-10-17. Issue
  [#1022](https://github.com/obs-rust/obs-studio/issues/1022), PR
  [#1287](https://github.com/obs-rust/obs-studio/pull/1287).
- **Recordings no longer hold the stream's connection or the QSV device.**
  A recording started while streaming no longer keeps a copy of the RTMP
  connection in its muxer, nor of the QSV encoder's GPU device on Linux,
  and a VA-API or QSV device that has no driver is closed again.
  *Linux, macOS*, pending merge. Issue
  [#2305](https://github.com/obs-rust/obs-studio/issues/2305).
- **Profiles with the same name are all listed.** Importing a profile
  named like an existing one gives it a name of its own (for example
  "Name2"), and two profile folders with the same name both show up in
  the Profile menu, the second under a unique name with a warning in the
  log; before, one of them was hidden and could not be selected, renamed
  or removed. *All*, pending merge. Issue
  [#2382](https://github.com/obs-rust/obs-studio/issues/2382).
- **QSV encoders release the GPU when they stop.** Each QSV encoder
  start on Linux, including a failed one, no longer leaks the Intel VPL
  loader and session; a start that fails no longer keeps the VA display
  and the GPU device open. *Linux*, pending merge. Issue
  [#2393](https://github.com/obs-rust/obs-studio/issues/2393).
- **Failed QSV starts release what they took.** A QSV encoder start
  whose Intel VPL session can't be created no longer leaks the VPL
  loader, and on Linux a failed frame allocation no longer keeps its VA
  surfaces and textures. *All*, pending merge. Issue
  [#2396](https://github.com/obs-rust/obs-studio/issues/2396).
- **Direct3D 11 starts cleanly on Windows GPUs.** The NV12 check at startup
  binds its shaders before drawing, cleanly unbinds its temporary vertex
  buffer and render target before staging or unwind, logs any D3D11
  device-removed reason on failure, and defers background GPU prefetch until
  after log initialization. *Windows*, 2026-12-22. Issues
  [#7424](https://github.com/obs-rust/obs-studio/issues/7424),
  [#7545](https://github.com/obs-rust/obs-studio/issues/7545).
- **Renaming a source while one of its scene items is removed.** A source
  renamed while a script, plugin or obs-websocket client removes one of its
  scene items at the same time no longer updates that item's show and hide
  hotkeys after they were freed, which could crash OBS. *All*, pending
  merge. Issue [#7741](https://github.com/obs-rust/obs-studio/issues/7741).

### Platforms and packages

- **Virtual Camera after a Windows install.** The `.msi` installer registers
  the Virtual Camera, so OBS shows the Start Virtual Camera button and other
  apps list the camera; an uninstall removes it again. The camera of another
  OBS Studio installation stays as it is. *Windows*, pending merge. Issue
  [#8460](https://github.com/obs-rust/obs-studio/issues/8460).
- **Fedora RPM installer and packaging.** Fedora users can build, package, and
  install a native `.rpm` (`obs-studio-rust`) beside upstream `obs-studio` via
  `./build-aux/fedora/install-fedora.sh` or the `fedora` CMake preset
  (`cpack -G RPM`), with isolated private libraries under
  `/usr/lib64/obs-studio-rust/`, runtime portal/xdg-utils `Recommends`, and
  `--format rpm` support in `installer/install.sh`. *Linux*, pending merge.
- **Configure checks a system CEF.** A package built against the
  distribution's own CEF instead of the bundled one now fails configure
  below CEF 154.0.34 (older ones compile but browser sources stay blank and
  quit hangs) and warns that any CEF other than the pinned one is untested.
  *All*, pending merge. Issue
  [#3834](https://github.com/obs-rust/obs-studio/issues/3834).
- **Signed Windows releases.** Every executable, DLL and Python module in the
  Windows release ZIP, and the MSI installer once it ships, is signed with the
  project's Azure Artifact Signing certificate; stable releases fail rather
  than publish an unsigned binary. *Windows*, pending merge.
- **The Linux installer names the missing browser source.** Older
  AppImages have no browser source. `install.sh` says so when the AppImage it
  installed lacks it, with the command for the Flatpak, which has it. *Linux*,
  pending merge. Issue
  [#1865](https://github.com/obs-rust/obs-studio/issues/1865).
- **Windows BETA MSI installer.** Each Windows release also ships an
  `OBS-Studio-Rust BETA` MSI for x64 and arm64 with an install folder choice, a
  Start menu entry and a clean uninstall; the zip stays the portable option.
  *Windows*, pending merge. Issue
  [#3476](https://github.com/obs-rust/obs-studio/issues/3476).
- **Logs and crash reports stay on your computer.** OBS-Studio-Rust no
  longer sends logs or crash reports to obsproject.com and has no log
  analyzer button. Help > Log Files > Upload and the crash prompt open the
  file's folder and ask you to attach it to a new issue at
  github.com/obs-rust/obs-studio/issues. *All*, 2026-10-21. Issue
  [#1731](https://github.com/obs-rust/obs-studio/issues/1731).
- **report buffered close errors when copying files.** File copies report buffered close failures instead of success for truncated output. *Linux, macOS*, 2026-10-20. Issue [#1537](https://github.com/obs-rust/obs-studio/issues/1537), PR [#1538](https://github.com/obs-rust/obs-studio/pull/1538).

- **Own app identity.** The fork runs as OBS-Studio-Rust with its own logo,
  settings folder (`obs-studio-rust`) and version, next to the upstream OBS
  version it is based on, in the window title, log, About dialog,
  `--version` and package metadata. On first run it copies the upstream OBS
  settings without changing them. Plugins still see a valid OBS version.
  On macOS the browser source's helper apps take the app's name too, so
  adding a browser source no longer crashes OBS. The first-run import skips the
  browser source's leftover lock files instead of failing, and on macOS the
  app asks for its own capture permissions after importing. The import leaves
  out the browser source's caches, so a long cache path on Windows no longer
  stops it, and an import that was interrupted starts again on the next start. *All*, 2026-10-10. Issues
  [#111](https://github.com/obs-rust/obs-studio/issues/111),
  [#631](https://github.com/obs-rust/obs-studio/issues/631),
  [#632](https://github.com/obs-rust/obs-studio/issues/632),
  [#1087](https://github.com/obs-rust/obs-studio/issues/1087),
  [#2386](https://github.com/obs-rust/obs-studio/issues/2386),
  [#6154](https://github.com/obs-rust/obs-studio/issues/6154),
  [#6155](https://github.com/obs-rust/obs-studio/issues/6155),
  [#6814](https://github.com/obs-rust/obs-studio/issues/6814),
  [#6815](https://github.com/obs-rust/obs-studio/issues/6815), PRs
  [#67](https://github.com/obs-rust/obs-studio/pull/67),
  [#112](https://github.com/obs-rust/obs-studio/pull/112),
  [#510](https://github.com/obs-rust/obs-studio/pull/510),
  [#515](https://github.com/obs-rust/obs-studio/pull/515),
  [#657](https://github.com/obs-rust/obs-studio/pull/657),
  [#706](https://github.com/obs-rust/obs-studio/pull/706),
  [#1088](https://github.com/obs-rust/obs-studio/pull/1088),
  [#2390](https://github.com/obs-rust/obs-studio/pull/2390),
  [obs-rust/obs-browser#9](https://github.com/obs-rust/obs-browser/pull/9).
- **Daily beta packages.** A beta is published every day as the latest
  release: an AppImage for Linux, zips for Windows x64 (with the Visual C++
  runtime) and ARM64, and DMGs for Apple silicon and Intel Macs. *All*,
  2026-10-13. Issues
  [#626](https://github.com/obs-rust/obs-studio/issues/626),
  [#627](https://github.com/obs-rust/obs-studio/issues/627),
  [#628](https://github.com/obs-rust/obs-studio/issues/628), PRs
  [#639](https://github.com/obs-rust/obs-studio/pull/639),
  [#642](https://github.com/obs-rust/obs-studio/pull/642),
  [#664](https://github.com/obs-rust/obs-studio/pull/664),
  [#679](https://github.com/obs-rust/obs-studio/pull/679).
- **OBS-Studio-Rust 1.1.2 stable release.** Daily builds now use
  `1.1.3-beta.<date>` so they sort after the stable version.
  *All platforms*. [Release 1.1.2](https://github.com/obs-rust/obs-studio/releases/tag/obs-studio-rust-v1.1.2).
- **OBS-Studio-Rust 1.1.1 stable release.** Daily builds now use
  `1.1.2-beta.<date>` so they sort after the stable version.
  *All platforms*. [Release 1.1.1](https://github.com/obs-rust/obs-studio/releases/tag/obs-studio-rust-v1.1.1),
  [#7655](https://github.com/obs-rust/obs-studio/issues/7655).
- **OBS-Studio-Rust 1.1.0 stable release.** Daily builds now use
  `1.1.1-beta.<date>` so they sort after the stable version. The stable
  macOS `CFBundleVersion` uses the UTC build date for Sparkle updates.
  *All platforms*. [Release 1.1.0](https://github.com/obs-rust/obs-studio/releases/tag/obs-studio-rust-v1.1.0).
- **Flatpak bundle with each release.** Every beta has an
  `OBS-Studio-Rust-<version>-linux-x86_64.flatpak` next to the .deb and the
  AppImage. It installs as `io.github.obs_rust.OBSStudioRust` beside
  upstream's Flatpak, and the release gate installs that file and runs it
  with a saved screen capture, camera, microphone and browser profile before
  it ships. *Linux (Flatpak)*, pending merge. Issue
  [#2400](https://github.com/obs-rust/obs-studio/issues/2400).
- **AppImage for most Linux distributions.** The AppImage is built on glibc
  2.28 and uses the host's GPU and VA-API drivers, so it starts and encodes
  in hardware on older and current distributions. It bundles PipeWire, finds
  the host's CA certificates (HTTPS works on Debian, Ubuntu, Arch and
  Fedora), and does not load the plugins of a distribution's OBS on the same
  machine. *Linux*, 2026-10-13. Issues
  [#426](https://github.com/obs-rust/obs-studio/issues/426),
  [#498](https://github.com/obs-rust/obs-studio/issues/498),
  [#621](https://github.com/obs-rust/obs-studio/issues/621),
  [#625](https://github.com/obs-rust/obs-studio/issues/625),
  [#926](https://github.com/obs-rust/obs-studio/issues/926),
  [#1084](https://github.com/obs-rust/obs-studio/issues/1084),
  [#1085](https://github.com/obs-rust/obs-studio/issues/1085), PRs
  [#437](https://github.com/obs-rust/obs-studio/pull/437),
  [#499](https://github.com/obs-rust/obs-studio/pull/499),
  [#650](https://github.com/obs-rust/obs-studio/pull/650),
  [#722](https://github.com/obs-rust/obs-studio/pull/722),
  [#927](https://github.com/obs-rust/obs-studio/pull/927),
  [#1227](https://github.com/obs-rust/obs-studio/pull/1227),
  [#1234](https://github.com/obs-rust/obs-studio/pull/1234).
- **.deb version is the release version.** A release .deb's package
  version is the OBS-Studio-Rust version (`1:0.1.0~beta.20261024`), not
  upstream's `git describe` string, so `dpkg -l` matches the About box and
  each daily installs as an upgrade. *Linux*, 2026-10-24. Issue
  [#2299](https://github.com/obs-rust/obs-studio/issues/2299).
- **WHIP streaming in the AppImage.** The AppImage ships obs-webrtc and its
  libdatachannel, so WHIP appears in Settings > Stream > Service. *Linux*,
  2026-10-23. Issue [#1744](https://github.com/obs-rust/obs-studio/issues/1744),
  PR [#1871](https://github.com/obs-rust/obs-studio/pull/1871).
- **AppImage decodes alpha WebM and VP9-encodes with libvpx 1.17.0.** The
  bundled FFmpeg takes libvpx 1.17.0 instead of 1.14.1 — older than the
  1.16.0 the AppImage had before — so the alpha-WebM decode path (Media
  Source and Stinger transitions) and Custom FFmpeg Output's libvpx-vp9
  encoder carry CVE-2026-2447's fix and the 1.17 decoder fixes. *Linux
  (AppImage)*, pending merge. Issue
  [#1134](https://github.com/obs-rust/obs-studio/issues/1134), PR
  [#20](https://github.com/obs-rust/obs-studio-libs/pull/20).
- **AppImage names a missing libwayland-egl.** On a host without
  libwayland-egl.so.1, the AppImage says which package to install
  (libwayland-egl1 on Debian and Ubuntu) instead of "Failed to initialize
  video: Graphics module not found". *Linux (AppImage)*, pending merge.
  Issue [#2298](https://github.com/obs-rust/obs-studio/issues/2298).
- **AppImage names a missing libGLX.** On a host without libGLX.so.0, the
  AppImage says which package to install (libglx0 on Debian and Ubuntu)
  instead of the dynamic loader's "error while loading shared libraries".
  *Linux (AppImage)*, pending merge. Issue
  [#2337](https://github.com/obs-rust/obs-studio/issues/2337).
- **NVENC in the AppImage on NixOS without appimage-run.** Run directly
  through nix-ld, the AppImage adds NixOS's driver libraries
  (`/run/opengl-driver/lib`) to nix-ld's search path, so NVENC finds the
  NVIDIA driver instead of reporting "NVENC not supported". *Linux
  (AppImage, NixOS)*, pending merge. Issue
  [#891](https://github.com/obs-rust/obs-studio/issues/891).
- **AppImage starts on NixOS Wayland.** The AppImage points its keyboard
  library at the host's keyboard data (`/etc/X11/xkb` on NixOS) when
  `/usr/share/X11/xkb` is missing, so Qt's Wayland plugin no longer crashes
  at start with "failed to create xkb context". *Linux (AppImage, NixOS)*,
  pending merge. Issue
  [#2437](https://github.com/obs-rust/obs-studio/issues/2437).
- **Builds with Qt 6.8.** The frontend builds against distribution Qt 6.8,
  for example on Debian 13. *Linux*, 2026-10-16. Issue
  [#1015](https://github.com/obs-rust/obs-studio/issues/1015), PR
  [#1017](https://github.com/obs-rust/obs-studio/pull/1017).
- **Rust libobs.** Parts of libobs are ported to Rust with the same
  exported symbols as the C libobs. It began as an opt-in
  `libobs-with-rust` build; since #1588 the hybrid Rust/C `libobs` is the
  application default (see "Hybrid Rust/C application build"), and the
  C-only `libobs-c-reference` is built only on request for tests. *All*,
  2026-10-13. Issues
  [#4](https://github.com/obs-rust/obs-studio/issues/4),
  [#453](https://github.com/obs-rust/obs-studio/issues/453),
  [#1065](https://github.com/obs-rust/obs-studio/issues/1065), PRs
  [#454](https://github.com/obs-rust/obs-studio/pull/454),
  [#1086](https://github.com/obs-rust/obs-studio/pull/1086).

- **No updates from upstream OBS Studio on macOS.** The macOS app no
  longer checks upstream's update feed, so it can't offer to replace itself
  with upstream OBS Studio. Its in-app updater stays off until OBS-Studio-Rust
  has its own feed. *macOS*, 2026-10-22. PR
  [#1727](https://github.com/obs-rust/obs-studio/pull/1727).

- **In-app updates from certified OBS-Studio-Rust releases.** The Windows
  and macOS updaters are on and offer only certified releases from
  obs-rust/obs-studio, never a daily beta or upstream OBS Studio. Certification
  publishes an RSA-signed Windows update manifest and EdDSA-signed Sparkle
  appcasts before marking the release Latest. Windows downloads the release
  ZIP, checks its SHA-256
  against the signed manifest, installs it and restarts. *Windows, macOS*,
  2026-10-22. PR [#1742](https://github.com/obs-rust/obs-studio/pull/1742).

- **AppImage updates follow certified releases.** The AppImage's embedded
  update information (AppImageUpdate, `.zsync` deltas) points at the
  certified Latest release, like the Windows and macOS updaters, instead of
  the daily `continuous` build. *Linux (AppImage)*, 2026-10-23. Issue
  [#1881](https://github.com/obs-rust/obs-studio/issues/1881).

- **Opt-in nightly updates.** Settings > General > Updates > Update Channel
  offers **Nightly** next to **Stable** (the default). On Nightly, the
  Windows and macOS updaters offer each day's build as soon as it passes the
  release gate, from a signed feed on the rolling `continuous` pre-release,
  instead of waiting for a certified release. Switching back to Stable never
  downgrades. *Windows, macOS*, 2026-10-22. Issue
  [#1759](https://github.com/obs-rust/obs-studio/issues/1759).

- **Cross-platform in-app update checker and always-visible update badge.**
  Settings > General > Updates (auto-check toggle, Stable/Nightly channel
  selector, and inline **Check for Updates** button) and Help > Check For
  Updates now work uniformly on Linux, Windows, and macOS on a 24-hour check
  cadence, verifying OBS-Studio-Rust's RSA-signed `manifest.json` on Linux
  and Windows and Sparkle on macOS. When a newer release is available, a
  high-contrast neon-orange status-bar pill (`Update Available (v…)`) stays
  visible (pausing animation when hidden, minimized, or under reduced motion)
  and opens the platform's upgrade-to-latest flow (Windows ZIP upgrade, macOS
  Sparkle, or Linux verified GitHub release download dialog) on click; also
  fixes macOS first-click manual update checks. *All platforms*, 2026-12-16.
  Issue [#6911](https://github.com/obs-rust/obs-studio/issues/6911).

- **Turnkey in-app MCP server, cross-platform attach bridge, and Tools → MCP Server Settings.**
  OBS-Studio-Rust release builds now ship the built-in `obs-mcp` plugin and the
  lightweight `obs-studio-rust` attach CLI (`--mcp-attach`) across Windows
  (owner-only named pipe `\\.\pipe\obs-rust-control`), macOS (private per-user
  socket fallback without `XDG_RUNTIME_DIR`), and Linux (`0600` Unix socket,
  including Flatpak `xdg-run/obs-studio-rust`), plus an opt-in (default OFF)
  `127.0.0.1` Streamable HTTP (`2025-06-18`) transport protected by bearer-token
  auth and strict `Host`/`Origin` validation. **Tools → MCP Server Settings**
  shows live status, toggles, and one-click copyable configs for OpenCode
  (`local` and `remote`), Claude Code, Cursor, and VS Code. *All platforms*,
  2026-12-16. Issue [#7036](https://github.com/obs-rust/obs-studio/issues/7036).

- **Stable releases ship on request.** A maintainer's release request
  authorizes immediate certification after the automated gates pass.
  Scheduled nightlies use the separate nightly feed. *All platforms*.
  Issue [#1811](https://github.com/obs-rust/obs-studio/issues/1811).
  Issue [#1818](https://github.com/obs-rust/obs-studio/issues/1818).

- **Main window title names OBS Studio Rust.** The title bar reads "OBS Studio
  Rust <version>": the release version, or for development builds the newest
  `obs-studio-rust-v*` tag plus `-dev+<commits>-g<sha>` (or `dev` without a
  tag). Profile, scene collection, safe mode and portable mode still follow;
  `--version` and Help > About keep the upstream base version.
  *All platforms*, 2026-10-23. Issue [#1983](https://github.com/obs-rust/obs-studio/issues/1983).
- **A hung recording share can't stall obs-websocket.** Free disk space
  answers within 200 ms: one query per path runs at a time, and while a
  network share hangs, callers get its last value (0 before the first). So
  clients polling `GetStats` no longer fill obs-websocket's worker pool and
  stop every request and event. *All platforms*, 2026-10-25.
  Issue [#1345](https://github.com/obs-rust/obs-studio/issues/1345).
- **The .deb brings its desktop helpers.** It recommends xdg-utils and
  xdg-desktop-portal with a backend, so on a minimal Ubuntu install Show
  Recordings, log and dialog links, and Wayland capture work after
  `apt install`; it suggests v4l2loopback-dkms for the virtual camera.
  *Linux*, 2026-10-24. Issue [#2301](https://github.com/obs-rust/obs-studio/issues/2301).
- **Software centres link to obs-rust.** The Linux AppStream metainfo names
  obs-rust as developer and points its homepage, bug tracker and source links
  at obs-rust/obs-studio, and the .deb's Homepage and Maintainer follow, so
  "Report an issue" in GNOME Software or KDE Discover reaches this project.
  *Linux*, 2026-10-24. Issue [#2302](https://github.com/obs-rust/obs-studio/issues/2302).
- **The .deb installs next to the distribution's OBS.** On Linux the
  helpers are `obs-studio-rust-ffmpeg-mux` and `obs-studio-rust-nvenc-test`,
  so `apt install` no longer fails over `/usr/bin/obs-nvenc-test` when
  Ubuntu's obs-studio is installed, in either order.
  *Linux*, 2026-10-24. Issue [#2296](https://github.com/obs-rust/obs-studio/issues/2296).
- **The .deb starts on every x86-64 CPU.** The Ubuntu 26.04 package is
  built for baseline x86-64 again, so CPUs without AVX2 (AMD FX, older
  Intel) no longer stop at "CPU ISA level is lower than required", and a
  release refuses a .deb whose programs need more (upstream obs-studio
  issue 14417). *Linux*, 2027-01-02.
  Issue [#8443](https://github.com/obs-rust/obs-studio/issues/8443).

## Fixed upstream bugs

- **Windows stay on connected screens.** Restored main and statistics windows
  fit the available screen, including small fractional-scale desktops. Tray
  Show refits the main window and its dialogs, and on X11 brings them to the
  current virtual desktop. Visible main windows refit when screens are removed
  or their available space changes. *All*, 2026-12-17.
  Issues [#7132](https://github.com/obs-rust/obs-studio/issues/7132) and
  [#7133](https://github.com/obs-rust/obs-studio/issues/7133).

Bugs inherited from OBS Studio (and obs-websocket) that are fixed here, by
area.

### obs-websocket

- Deleting a scene in the Scenes dock sends SceneListChanged once, not
  twice. *All*, 2026-10-13. Issue
  [#534](https://github.com/obs-rust/obs-studio/issues/534), PR
  [#535](https://github.com/obs-rust/obs-studio/pull/535), upstream
  [obsproject/obs-websocket#979](https://github.com/obsproject/obs-websocket/issues/979).
- Setting the Studio Mode T-Bar through the frontend API (obs-websocket
  SetTBarPosition) moves the T-Bar, and releasing it no longer cancels the
  transition. *All*, 2026-10-13. Issue
  [#549](https://github.com/obs-rust/obs-studio/issues/549), PR
  [#550](https://github.com/obs-rust/obs-studio/pull/550), upstream
  [obsproject/obs-studio#11372](https://github.com/obsproject/obs-studio/issues/11372).
- Removing the current profile now sends ProfileListChanged, and
  obs-websocket RemoveProfile removes the current profile without leaving a
  confirmation dialog open on the OBS machine. *All*, 2026-10-13. Issue
  [#568](https://github.com/obs-rust/obs-studio/issues/568), PR
  [#569](https://github.com/obs-rust/obs-studio/pull/569), upstream
  [obsproject/obs-websocket#1267](https://github.com/obsproject/obs-websocket/issues/1267).
- obs-websocket SetSceneItemTransform accepts the transform that
  GetSceneItemTransform returns, with 0 bounds and OBS_BOUNDS_NONE. *All*,
  2026-10-13. Issue
  [#540](https://github.com/obs-rust/obs-studio/issues/540), PR
  [#589](https://github.com/obs-rust/obs-studio/pull/589), upstream
  [obsproject/obs-websocket#1299](https://github.com/obsproject/obs-websocket/issues/1299),
  [obsproject/obs-studio#13124](https://github.com/obsproject/obs-studio/issues/13124).
- obs-websocket GetSourceScreenshot labels jpg and other screenshots with
  the correct MIME type, for example image/jpeg. *All*, 2026-10-13. Issue
  [#523](https://github.com/obs-rust/obs-studio/issues/523), PR
  [#652](https://github.com/obs-rust/obs-studio/pull/652), upstream
  [obsproject/obs-websocket#1298](https://github.com/obsproject/obs-websocket/issues/1298).
- obs-websocket CreateProfile and RemoveProfile answer after the profile
  list has changed, so the next request sees the new profiles. *All*,
  2026-10-15. Issue
  [#804](https://github.com/obs-rust/obs-studio/issues/804), PR
  [#805](https://github.com/obs-rust/obs-studio/pull/805), upstream
  [obsproject/obs-studio#1283](https://github.com/obsproject/obs-studio/issues/1283).
- A Parallel request batch returns each result with its own requestType and
  requestId, so clients get the correct data. *All*, 2026-10-16. Issue
  [#813](https://github.com/obs-rust/obs-studio/issues/813), PR
  [#1074](https://github.com/obs-rust/obs-studio/pull/1074), upstream
  [obsproject/obs-studio#1317](https://github.com/obsproject/obs-studio/issues/1317).
- The Session Duration column in WebSocket Server Settings keeps counting
  after the first minute instead of going blank. *All*, 2026-10-17. Issue
  [#1116](https://github.com/obs-rust/obs-studio/issues/1116), PR
  [#1145](https://github.com/obs-rust/obs-studio/pull/1145), upstream
  [obsproject/obs-studio#1208](https://github.com/obsproject/obs-studio/issues/1208).
- GetSourceScreenshot and SaveSourceScreenshot of a 10-bit or 12-bit source
  return the colors that OBS shows, not a much darker picture. *All*,
  2026-10-17. Issue
  [#1141](https://github.com/obs-rust/obs-studio/issues/1141), PR
  [#1146](https://github.com/obs-rust/obs-studio/pull/1146), upstream
  [obsproject/obs-websocket#1213](https://github.com/obsproject/obs-websocket/issues/1213),
  [obsproject/obs-websocket#1257](https://github.com/obsproject/obs-websocket/issues/1257),
  [obsproject/obs-websocket#1298](https://github.com/obsproject/obs-websocket/issues/1298).
- GetCurrentProgramScene no longer aborts OBS when the program scene was
  removed in Studio Mode; it returns null names and UUIDs. *All*,
  2026-10-17. Issue
  [#1254](https://github.com/obs-rust/obs-studio/issues/1254), PR
  [#1256](https://github.com/obs-rust/obs-studio/pull/1256), upstream
  [obsproject/obs-studio#1349](https://github.com/obsproject/obs-studio/issues/1349).
- obs-websocket GetInputPropertiesListPropertyItems no longer aborts OBS
  when a list item has no name or no value, such as the placeholder at the
  top of the macOS Screen Capture display and application lists; those items
  are reported with empty strings. *All*, 2026-10-23. Issue
  [#1266](https://github.com/obs-rust/obs-studio/issues/1266), PR
  [#1996](https://github.com/obs-rust/obs-studio/pull/1996), upstream
  [obsproject/obs-studio#13905](https://github.com/obsproject/obs-studio/issues/13905).
- A RequestBatch with the Parallel execution type no longer crashes OBS
  when its last request finishes. *All*, 2026-10-23. PR
  [#1996](https://github.com/obs-rust/obs-studio/pull/1996).
- obs-websocket GetStats reports each client's CPU usage since that client's
  own previous GetStats, not since the last one from any client, and clients
  polling at the same time no longer race on one shared state. *All*,
  2026-10-23. Issue
  [#1346](https://github.com/obs-rust/obs-studio/issues/1346), PR
  [#1996](https://github.com/obs-rust/obs-studio/pull/1996).
- The CPU usage OBS reports (the Stats dock, obs-websocket GetStats) is
  at most 100 %. Polled in quick succession it could read above 100 %,
  because the process and wall times tick at 10 ms. *All*, 2026-11-01.
  Issue [#3367](https://github.com/obs-rust/obs-studio/issues/3367).
- obs-websocket RemoveInput removes the scene items of the input at once,
  also in scenes that are not on program or preview, so GetSceneItemList
  and GetInputList no longer show the removed input. *All*, 2026-10-24.
  Issue [#1613](https://github.com/obs-rust/obs-studio/issues/1613), PR
  [#2196](https://github.com/obs-rust/obs-studio/pull/2196).
- A client that changes the video settings several times without waiting for
  the answers (`SetVideoSettings`) no longer makes OBS crash or hang. The
  resets ran at the same time on the request threads; now they run one after
  the other on the UI thread, and every request gets its answer. *All*,
  pending merge. Issue
  [#6495](https://github.com/obs-rust/obs-studio/issues/6495).
- OBS no longer hangs or crashes on quit while a client is still changing the
  profile through obs-websocket (`SetVideoSettings`). The profile was freed
  with the main window, before the plugins had stopped. *All*, pending merge.
  Issue [#7879](https://github.com/obs-rust/obs-studio/issues/7879).
- OBS no longer hangs or crashes when the profile is switched while a client
  is still changing the old one through obs-websocket (`SetVideoSettings`).
  The old profile was freed at the switch; OBS now keeps the 64 profiles that
  were replaced last. *All*, pending merge.
  Issue [#7901](https://github.com/obs-rust/obs-studio/issues/7901).

### Video capture

- Removing a Video Capture Device source or shutting down OBS while a
  DirectShow device configuration dialog is open no longer hangs waiting for
  the capture thread to exit; visible dialogs on the DirectShow thread are
  closed during shutdown. *Windows*, pending merge. Issue
  [#6369](https://github.com/obs-rust/obs-studio/issues/6369), upstream
  [obsproject/obs-studio@85d055175](https://github.com/obsproject/obs-studio/commit/85d055175).

- Windows Graphics Capture is no longer capped at 60 fps: on Windows 11 24H2
  and later, when the capture session exposes it, a WGC source's minimum
  update interval is set to half the OBS frame interval, so frames can arrive
  at the OBS rate. *Windows*, pending merge. Issue
  [#6174](https://github.com/obs-rust/obs-studio/issues/6174), upstream
  [obsproject/obs-studio#12759](https://github.com/obsproject/obs-studio/issues/12759).

- I420 recordings and raw video output no longer have sheared chroma when
  the output width is four pixels past a multiple of eight (for example 1364)
  with the OpenGL renderer. *Linux, macOS*, pending merge. Issue
  [#4126](https://github.com/obs-rust/obs-studio/issues/4126), PR
  [#4132](https://github.com/obs-rust/obs-studio/pull/4132).

- A macOS display capture no longer keeps showing the last frame after its
  display is unplugged, moved to another port or reconfigured: it notices the
  display configuration change, waits for the display it was created for, and
  recreates its stream when that display is back, logging the absence once.
  It never switches to a different display. *macOS*, pending merge. Issue
  [#2838](https://github.com/obs-rust/obs-studio/issues/2838).

- **deliver video after a callback disconnects.** A video callback that disconnects itself no longer causes the next subscriber to miss a frame. *All*, 2026-10-20. Issue [#1535](https://github.com/obs-rust/obs-studio/issues/1535), PR [#1539](https://github.com/obs-rust/obs-studio/pull/1539).

- XComposite window capture keeps the last cursor visible while waiting for
  X11, so a slow cursor reply no longer holds the graphics lock. The cursor
  may trail by one frame or more. *Linux*, 2026-12-13. Issue
  [#6567](https://github.com/obs-rust/obs-studio/issues/6567), PR
  [#6750](https://github.com/obs-rust/obs-studio/pull/6750).
- An XComposite window capture no longer asks the X server whether its
  window exists once or twice per frame while holding the graphics
  context; it keeps the window's state from X events (map, unmap,
  destroy) and checks with the server at most once a second, so a busy or
  remote X server no longer stalls rendering. *Linux*, 2026-10-17. Issue
  [#1356](https://github.com/obs-rust/obs-studio/issues/1356), PR
  [#1377](https://github.com/obs-rust/obs-studio/pull/1377).
- An XComposite window capture whose window is minimized or on another
  workspace no longer searches every window and rebuilds its pixmap every
  2 s; the search backs off to 30 s and runs at once when the window maps
  again or the settings change. *Linux*, 2026-10-17. Issue
  [#1357](https://github.com/obs-rust/obs-studio/issues/1357), PR
  [#1366](https://github.com/obs-rust/obs-studio/pull/1366).
- After a PipeWire restart, PipeWire screen capture and PulseAudio audio
  sources reconnect automatically; the screen shows its last frame until
  capture returns. An audio source whose device comes back only after the
  server does starts once, without a second restart and audio gap a moment
  later. Audio monitoring reconnects too, instead of staying silent for every
  source until the monitoring device is changed. *Linux*, 2026-10-10. Issues
  [#108](https://github.com/obs-rust/obs-studio/issues/108),
  [#6144](https://github.com/obs-rust/obs-studio/issues/6144),
  [#6146](https://github.com/obs-rust/obs-studio/issues/6146), PRs
  [#109](https://github.com/obs-rust/obs-studio/pull/109),
  [#6145](https://github.com/obs-rust/obs-studio/pull/6145).
- A capture device that reports more audio buffers than OBS supports no
  longer corrupts the audio frame; the extra buffers are dropped with a log
  warning. *macOS*, 2026-10-11. Issue
  [#92](https://github.com/obs-rust/obs-studio/issues/92), PR
  [#124](https://github.com/obs-rust/obs-studio/pull/124).
- Removing or closing a macOS screen or audio capture (ScreenCaptureKit)
  source no longer crashes OBS. *macOS*, 2026-10-11. Issue
  [#93](https://github.com/obs-rust/obs-studio/issues/93), PR
  [#125](https://github.com/obs-rust/obs-studio/pull/125).
- A V4L2 Video Capture Device runs at the selected frame rate, and changing
  camera controls such as zoom or focus no longer restarts the capture.
  *Linux*, 2026-10-11. Issue
  [#201](https://github.com/obs-rust/obs-studio/issues/201), PR
  [#202](https://github.com/obs-rust/obs-studio/pull/202), upstream
  [obsproject/obs-studio#13388](https://github.com/obsproject/obs-studio/issues/13388),
  [obsproject/obs-studio#13896](https://github.com/obsproject/obs-studio/issues/13896).
- V4L2 devices whose input capabilities cannot be read are closed again, so
  cameras no longer stop opening with "more than 16 video devices". *Linux*,
  2026-10-11. Issue
  [#203](https://github.com/obs-rust/obs-studio/issues/203), PR
  [#204](https://github.com/obs-rust/obs-studio/pull/204), upstream
  [obsproject/obs-studio#5422](https://github.com/obsproject/obs-studio/issues/5422).
- The Linux AppImage includes the audio control helper needed by the Virtual
  Microphone, including on desktops without PulseAudio command-line tools.
- The Linux Virtual Camera also sends OBS's audio mix to an "OBS Virtual
  Microphone" (a PulseAudio/PipeWire pipe source loaded with `pactl`), so
  video calls and podcast recorders get picture and sound in sync from one
  output; without `pactl` it runs video-only as before, and one left by an
  OBS that crashed is removed at the next start. *Linux*, 2026-10-29.
  Issues [#3011](https://github.com/obs-rust/obs-studio/issues/3011),
  [#3014](https://github.com/obs-rust/obs-studio/issues/3014).
- The macOS Virtual Camera also sends the chosen audio track to an "OBS
  Virtual Microphone" input device (a HAL plug-in in
  `/Library/Audio/Plug-Ins/HAL`) that meeting apps list as a microphone;
  without the plug-in it runs video-only and says so. OBS.app ships the
  plug-in and installs or updates it with one admin prompt the first time
  the camera starts with audio. *macOS*, 2026-11-01.
  Issues [#3184](https://github.com/obs-rust/obs-studio/issues/3184),
  [#3341](https://github.com/obs-rust/obs-studio/issues/3341).
- The Virtual Camera settings dialog can turn the OBS Virtual Microphone off
  and pick which audio track it sends; both are saved with the scene
  collection and shown only where the virtual camera sends audio.
  *Linux*, 2026-10-31.
  Issue [#3182](https://github.com/obs-rust/obs-studio/issues/3182).
- A first launch with `--startvirtualcam` (or `--startstreaming`,
  `--startrecording`, `--startreplaybuffer`) no longer opens the
  Auto-Configuration Wizard, which could deadlock with the output's failure
  box (both modal, neither dismissable). The wizard stays in the Tools menu.
  2026-11-01. Issue [#3325](https://github.com/obs-rust/obs-studio/issues/3325).
- The Linux OBS Virtual Microphone follows the Virtual Camera dialog (on or
  off, and which audio track), and a second OBS running at the same time gets
  its own "OBS Virtual Microphone (2)" instead of a duplicate. *Linux*,
  2026-10-31. Issues [#3182](https://github.com/obs-rust/obs-studio/issues/3182),
  [#3185](https://github.com/obs-rust/obs-studio/issues/3185).
- The Linux OBS Virtual Microphone talks to the sound server through libpulse,
  so it works without `pactl` installed; `pactl` is only a fallback. *Linux*,
  2026-11-08. Issue [#4057](https://github.com/obs-rust/obs-studio/issues/4057).
- A silent OBS Virtual Microphone left by an OBS that died is cleared when the
  Virtual Camera starts even with the microphone turned off, and the log says
  when `pactl` itself cannot run. *Linux*, 2026-11-06.
  Issue [#3797](https://github.com/obs-rust/obs-studio/issues/3797).
- The Linux virtual microphone, now listed as "OBS Audio", stays in sync with
  the Virtual Camera picture: each frame waits until its audio has gone out
  (audio used to trail by ~0.7 s), and an app that links later hears current
  audio instead of a stale backlog. `ci/vcam_av_sync.py` measures the offset
  over obs-websocket. *Linux*, 2026-11-08.
  Issue [#4087](https://github.com/obs-rust/obs-studio/issues/4087).
- On PipeWire, the Linux "OBS Audio" virtual microphone now publishes as a
  native PipeWire `Audio/Source` node with a jitter-buffered ring instead of
  going through `module-pipe-source`'s fixed 171 ms pipe tunnel, cutting
  end-to-end Virtual Camera and OBS Audio latency while keeping A/V sync;
  `module-pipe-source` remains the fallback when PipeWire is unavailable.
  *Linux*, pending merge. Issue [#4119](https://github.com/obs-rust/obs-studio/issues/4119),
  PR [#4124](https://github.com/obs-rust/obs-studio/pull/4124).
- The OBS Virtual Microphone no longer turns into noise or swaps channels
  after the sound server falls behind: a packet the pipe takes only part of
  is finished before the next one. *Linux*, 2026-10-31.
  Issues [#3180](https://github.com/obs-rust/obs-studio/issues/3180),
  [#3185](https://github.com/obs-rust/obs-studio/issues/3185).
- The OBS Virtual Microphone works in the Flatpak build: its pipe lives in
  a runtime folder the sandbox shares with the sound server, and an OBS that
  is still running keeps its microphone even when another one starts.
  *Linux*, 2026-10-31.
  Issue [#3179](https://github.com/obs-rust/obs-studio/issues/3179).
- The Windows Virtual Camera also sends the chosen audio track to a virtual
  audio cable (VB-Audio "CABLE Input" or "VoiceMeeter Input"), so a meeting
  app that picks the cable's output as its microphone gets OBS's sound; with
  no cable installed it runs video-only and says so. The Virtual Camera
  dialog picks the device (Automatic chooses the cable). *Windows*, 2026-10-31.
  Issue [#3183](https://github.com/obs-rust/obs-studio/issues/3183).
- Starting or stopping the Linux Virtual Camera no longer freezes OBS when
  the sound server stops answering: each `pactl` call for the OBS Virtual
  Microphone gives up after 3 seconds and the camera runs video-only.
  *Linux*, 2026-10-31.
  Issue [#3181](https://github.com/obs-rust/obs-studio/issues/3181).
- The Linux virtual camera sends a correct picture to a v4l2loopback device
  with a fixed format of a different size. *Linux*, 2026-10-11. Issue
  [#212](https://github.com/obs-rust/obs-studio/issues/212), PR
  [#213](https://github.com/obs-rust/obs-studio/pull/213), upstream
  [obsproject/obs-studio#12081](https://github.com/obsproject/obs-studio/issues/12081).
- A PipeWire screen capture no longer crashes OBS when a portal reply
  arrives while the source is removed. *Linux*, 2026-10-11. Issue
  [#246](https://github.com/obs-rust/obs-studio/issues/246), PR
  [#247](https://github.com/obs-rust/obs-studio/pull/247), upstream
  [obsproject/obs-studio#13809](https://github.com/obsproject/obs-studio/issues/13809).
- OBS no longer can freeze when a PipeWire screen or camera capture is
  removed or restarted while a portal reply is arriving. *Linux*,
  2026-12-12. Issue
  [#2099](https://github.com/obs-rust/obs-studio/issues/2099).
- PipeWire screen capture no longer draws a black square around the cursor
  with Rec. 2100 (HDR) output. *Linux*, 2026-10-12. Issue
  [#328](https://github.com/obs-rust/obs-studio/issues/328), PR
  [#329](https://github.com/obs-rust/obs-studio/pull/329), upstream
  [obsproject/obs-studio#13350](https://github.com/obsproject/obs-studio/issues/13350).
- A V4L2 camera keeps capturing after a corrupt MJPEG or H.264 frame instead
  of stopping until OBS restarts. *Linux*, 2026-10-12. Issue
  [#330](https://github.com/obs-rust/obs-studio/issues/330), PR
  [#331](https://github.com/obs-rust/obs-studio/pull/331), upstream
  [obsproject/obs-studio#12521](https://github.com/obsproject/obs-studio/issues/12521).
- You can change a V4L2 camera's resolution, frame rate or format while
  recording; the camera no longer stays busy. *Linux*, 2026-10-12. Issue
  [#339](https://github.com/obs-rust/obs-studio/issues/339), PR
  [#340](https://github.com/obs-rust/obs-studio/pull/340), upstream
  [obsproject/obs-studio#12508](https://github.com/obsproject/obs-studio/issues/12508).
- Saved V4L2 camera controls (zoom, focus, exposure) are applied when OBS
  starts, when the camera reconnects and when a script changes them.
  *Linux*, 2026-10-12. Issues
  [#363](https://github.com/obs-rust/obs-studio/issues/363),
  [#459](https://github.com/obs-rust/obs-studio/issues/459), PRs
  [#364](https://github.com/obs-rust/obs-studio/pull/364),
  [#460](https://github.com/obs-rust/obs-studio/pull/460), upstream
  [obsproject/obs-studio#11633](https://github.com/obsproject/obs-studio/issues/11633),
  [obsproject/obs-studio#3003](https://github.com/obsproject/obs-studio/issues/3003).
- A PipeWire camera that sends NV12 shows its picture instead of green bands
  or a crash. *Linux*, 2026-10-12. Issue
  [#390](https://github.com/obs-rust/obs-studio/issues/390), PR
  [#391](https://github.com/obs-rust/obs-studio/pull/391), upstream
  [obsproject/obs-studio#13823](https://github.com/obsproject/obs-studio/issues/13823).
- A Wayland screen capture or window capture starts again by itself after
  the monitor sleeps, is unplugged, or the captured window animates, and
  does not stay frozen on the last frame. *Linux*, 2026-10-12. Issues
  [#257](https://github.com/obs-rust/obs-studio/issues/257),
  [#398](https://github.com/obs-rust/obs-studio/issues/398), PRs
  [#399](https://github.com/obs-rust/obs-studio/pull/399),
  [#461](https://github.com/obs-rust/obs-studio/pull/461), upstream
  [obsproject/obs-studio#12063](https://github.com/obsproject/obs-studio/issues/12063).
- PipeWire cameras that send only I420 or YV12 show a picture, also at odd
  widths, and the preview no longer stays black. *Linux*, 2026-10-12. Issues
  [#406](https://github.com/obs-rust/obs-studio/issues/406),
  [#467](https://github.com/obs-rust/obs-studio/issues/467), PRs
  [#407](https://github.com/obs-rust/obs-studio/pull/407),
  [#468](https://github.com/obs-rust/obs-studio/pull/468), upstream
  [obsproject/obs-studio#13744](https://github.com/obsproject/obs-studio/issues/13744).
- PipeWire screen capture from shared memory follows the buffer stride and
  offset, so padded or offset frames are no longer skewed and a short buffer
  no longer crashes OBS. *Linux*, 2026-10-13. Issue
  [#508](https://github.com/obs-rust/obs-studio/issues/508), PR
  [#509](https://github.com/obs-rust/obs-studio/pull/509), upstream
  [obsproject/obs-studio#13318](https://github.com/obsproject/obs-studio/issues/13318).
- PipeWire screen capture shows each frame once, without repeated and
  skipped frames. *Linux*, 2026-10-13. Issue
  [#191](https://github.com/obs-rust/obs-studio/issues/191), PR
  [#612](https://github.com/obs-rust/obs-studio/pull/612), upstream
  [obsproject/obs-studio#13292](https://github.com/obsproject/obs-studio/issues/13292).
- OBS no longer can crash at startup when the scene collection has a
  PipeWire Video Capture Device source. *Linux*, 2026-10-14. Issue
  [#774](https://github.com/obs-rust/obs-studio/issues/774), PR
  [#775](https://github.com/obs-rust/obs-studio/pull/775), upstream
  [obsproject/obs-studio#13971](https://github.com/obsproject/obs-studio/issues/13971).
- Opening the Properties of a PipeWire camera no longer renegotiates the
  running stream, so libcamera cameras no longer drop or freeze. *Linux*,
  2026-10-15. Issue
  [#819](https://github.com/obs-rust/obs-studio/issues/819), PR
  [#820](https://github.com/obs-rust/obs-studio/pull/820), upstream
  [obsproject/obs-studio#10399](https://github.com/obsproject/obs-studio/issues/10399).
- Camera control sliders of a PipeWire camera can be dragged and moved with
  the mouse wheel again. *Linux*, 2026-10-15. Issue
  [#827](https://github.com/obs-rust/obs-studio/issues/827), PR
  [#829](https://github.com/obs-rust/obs-studio/pull/829).
- V4L2 camera controls that the camera refuses (for example manual exposure
  in an automatic mode) are disabled, so other sliders can be dragged again.
  *Linux*, 2026-10-15. Issue
  [#827](https://github.com/obs-rust/obs-studio/issues/827), PR
  [#895](https://github.com/obs-rust/obs-studio/pull/895).
- A new resolution for a running PipeWire camera restarts the stream, so
  libcamera cameras no longer lose the stream. *Linux*, 2026-10-16. Issues
  [#390](https://github.com/obs-rust/obs-studio/issues/390),
  [#933](https://github.com/obs-rust/obs-studio/issues/933), PR
  [#934](https://github.com/obs-rust/obs-studio/pull/934), upstream
  [obsproject/obs-studio#10399](https://github.com/obsproject/obs-studio/issues/10399).
- In the Video Capture Device (PipeWire) source, a manual camera control is
  greyed out while its automatic mode is on, and menu controls such as Auto
  Exposure and Power Line Frequency show again. *Linux*, 2026-10-16. Issue
  [#827](https://github.com/obs-rust/obs-studio/issues/827), PR
  [#1054](https://github.com/obs-rust/obs-studio/pull/1054).
- A Screen Capture (PipeWire) source that is not showing keeps its stream
  paused, so several captures no longer slow down the desktop and OBS.
  *Linux*, 2026-10-16. Issue
  [#1110](https://github.com/obs-rust/obs-studio/issues/1110), PR
  [#1111](https://github.com/obs-rust/obs-studio/pull/1111), upstream
  [obsproject/obs-studio#13836](https://github.com/obsproject/obs-studio/issues/13836).
- A V4L2 camera from a scene collection saved by older OBS runs at the frame
  rate you picked, not at the camera's fastest rate. *Linux*, 2026-10-16.
  Issue [#1117](https://github.com/obs-rust/obs-studio/issues/1117), PR
  [#1118](https://github.com/obs-rust/obs-studio/pull/1118), upstream
  [obsproject/obs-studio#14036](https://github.com/obsproject/obs-studio/issues/14036),
  [obsproject/obs-studio#201](https://github.com/obsproject/obs-studio/issues/201).
- Picking a PipeWire camera format that does not have the picked frame rate
  no longer freezes the picture. *Linux*, 2026-10-16. Issue
  [#1119](https://github.com/obs-rust/obs-studio/issues/1119), PR
  [#1120](https://github.com/obs-rust/obs-studio/pull/1120), upstream
  [obsproject/obs-studio#13783](https://github.com/obsproject/obs-studio/issues/13783).
- The format list of a PipeWire camera source shows each format and size
  once. *Linux*, 2026-10-17. Issue
  [#1068](https://github.com/obs-rust/obs-studio/issues/1068), PR
  [#1217](https://github.com/obs-rust/obs-studio/pull/1217).
- The frame rate list of a PipeWire camera source is filled for the format
  the properties show when the source's settings have no format yet, and it
  lists each frame rate once. *Linux*, 2026-10-30. Issue
  [#1068](https://github.com/obs-rust/obs-studio/issues/1068).
- **Window Capture includes secondary windows.** Window Capture's Modern (WGC)
  method has an "Include Secondary Windows" option (on by default) that also
  captures menus, dialogs and other windows owned by the captured window, on
  Windows 11 24H2 and later; where the system does not offer it, the option is
  hidden. *Windows*, 2026-11-30. Issue
  [#5945](https://github.com/obs-rust/obs-studio/issues/5945).
- Window Capture has a "List OBS windows" option (off by default) that adds
  OBS's own windows, such as projectors, to the window list so OBS can capture
  itself. *Windows*, 2026-10-24. Issue
  [#2226](https://github.com/obs-rust/obs-studio/issues/2226).
- A newly created Window Capture source starts capturing right away instead of
  waiting for a settings change. *Windows*, pending merge. Issue
  [#6183](https://github.com/obs-rust/obs-studio/issues/6183), upstream
  [obsproject/obs-studio#13858](https://github.com/obsproject/obs-studio/pull/13858).
- Screen Capture (XSHM) follows a change of the screen's resolution: the
  capture is resized instead of freezing (screen made smaller) or staying
  cropped to the old size (screen made larger). *Linux*, 2026-10-20. Issue
  [#1494](https://github.com/obs-rust/obs-studio/issues/1494), PR
  [#1495](https://github.com/obs-rust/obs-studio/pull/1495), port of
  [obsproject/obs-studio#12937](https://github.com/obsproject/obs-studio/pull/12937).
- OBS no longer trips a PipeWire assertion ('loop->recurse > 0') when it
  quits with a screen capture or camera source from PipeWire. *Linux*,
  2026-10-26. Issue
  [#2431](https://github.com/obs-rust/obs-studio/issues/2431).
- Screen Capture (XSHM) draws the cursor in the right place after the captured
  monitor moves without changing size (a monitor plugged in or rearranged).
  *Linux*, 2026-10-24. Issue
  [#2265](https://github.com/obs-rust/obs-studio/issues/2265).
- The OBS Virtual Camera no longer burns about a millisecond of CPU per frame
  spinning inside the app that uses it (Zoom, Teams, a browser); it hands each
  frame to that app slightly earlier instead. *Windows*, 2026-10-21. Issue
  [#1279](https://github.com/obs-rust/obs-studio/issues/1279), PR
  [#1638](https://github.com/obs-rust/obs-studio/pull/1638).
- A camera or other async source rotated by a multiple of 90 degrees other
  than 0, 90, -90, 180 or 270 (such as -180, -270 or 450, from a camera's
  autorotation or a plugin) is drawn turned in its place, instead of outside
  its box. *All*, pending merge. Issue
  [#2121](https://github.com/obs-rust/obs-studio/issues/2121).
- Turning off Autorotation on a Video Capture Device source takes back the
  rotation it applied, instead of leaving the camera turned until OBS
  restarts or the source is recreated. *Windows*, pending merge. Issue
  [#2137](https://github.com/obs-rust/obs-studio/issues/2137).
- A PipeWire screen or window capture of a stream with the Flipped or
  Flipped180 transform is mirrored left to right again instead of drawn
  upside down: `GS_FLIP_U` on a 2D texture (`gs_draw_sprite()`, and a
  full-size `gs_draw_sprite_subregion()`) flips it on u, not on v, as it did
  before upstream 7b8b51b29. *All*, 2026-10-24. Issue
  [#2124](https://github.com/obs-rust/obs-studio/issues/2124), PR
  [#2135](https://github.com/obs-rust/obs-studio/pull/2135).
- A V4L2 Video Capture Device follows its camera, not a /dev/videoN number:
  a camera replugged or renumbered under another number is captured again,
  and another camera that takes its old number is not captured in its place
  (the log says the source waits for its camera). The source saves the
  camera's name, bus and USB serial number next to the node; two cameras of
  one model without serial numbers are told apart by their USB port.
  *Linux*, pending merge. Issue
  [#2262](https://github.com/obs-rust/obs-studio/issues/2262), upstream
  [obsproject/obs-studio#3824](https://github.com/obsproject/obs-studio/issues/3824),
  [obsproject/obs-studio#4972](https://github.com/obsproject/obs-studio/issues/4972).
- A V4L2 camera that stops working without being unplugged (a firmware
  hang, an error after suspend and resume) no longer freezes its source on
  the last frame: OBS closes the camera and opens it again until it
  delivers frames. *Linux*, pending merge. Issue
  [#2264](https://github.com/obs-rust/obs-studio/issues/2264), upstream
  [obsproject/obs-studio#9434](https://github.com/obsproject/obs-studio/issues/9434).
- The Virtual Camera can be stopped and started again while recording: the
  recording no longer keeps the v4l2loopback device open, and no longer
  holds the VA-API encoder's GPU device either. *Linux*, pending merge.
  Issue [#2278](https://github.com/obs-rust/obs-studio/issues/2278), upstream
  [obsproject/obs-studio#14054](https://github.com/obsproject/obs-studio/issues/14054).
- A Windows DirectShow capture device whose audio runs at a different rate
  (for example 44.1 kHz) no longer feeds OBS at the wrong rate or has to be
  muted: OBS asks the device for its own audio sample rate, and the log
  reports both rates when they differ. *Windows*, pending merge. Issue
  [#6178](https://github.com/obs-rust/obs-studio/issues/6178), upstream
  [obsproject/obs-studio#13867](https://github.com/obsproject/obs-studio/issues/13867).
- macOS Screen Capture on an Intel Mac running macOS 15 no longer requests
  the `64RGBAHalf` pixel format, which those machines cannot deliver, and
  captures correctly with `32BGRA` instead; Apple Silicon keeps `64RGBAHalf`.
  *macOS*, pending merge. Issue
  [#6188](https://github.com/obs-rust/obs-studio/issues/6188), upstream
  [obsproject/obs-studio#14124](https://github.com/obsproject/obs-studio/issues/14124).
- A Window Capture or Game Capture of a WPF app that matches by window class
  finds its window again after the app restarts. WPF puts a new GUID in the
  class name in every run, so the saved class never matched; it now falls
  back to the title, as for Chrome and SDL windows. *Windows*, pending merge.
  PR [#7507](https://github.com/obs-rust/obs-studio/pull/7507), upstream
  [obsproject/obs-studio@2054086](https://github.com/obsproject/obs-studio/commit/2054086e1).
- Game capture keeps the graphics hook's log after a long line. A hook log
  message longer than 1024 bytes made OBS stop reading the hook's log for the
  rest of the capture, so later hook errors never reached the OBS log. The
  pipe server is now Rust and reads such a message whole. *Windows*, pending
  merge. Issue [#7695](https://github.com/obs-rust/obs-studio/issues/7695).
- Game capture no longer can crash OBS while it stops or retries a capture.
  The pipe that carries the graphics hook's log could finish one last read
  after its thread had ended, and the hook's next message then overwrote
  that thread's stack. The thread now cancels and waits for its own read
  before it ends. *Windows*, pending merge. Issue
  [#8272](https://github.com/obs-rust/obs-studio/issues/8272), upstream
  [obsproject/obs-studio#14393](https://github.com/obsproject/obs-studio/pull/14393).

### Audio

- PulseAudio audio input on pipewire-pulse no longer cuts out or stutters
  when audio packets arrive in bursts. *Linux*, 2026-10-11. Issue
  [#190](https://github.com/obs-rust/obs-studio/issues/190), PR
  [#194](https://github.com/obs-rust/obs-studio/pull/194), upstream
  [obsproject/obs-studio#12835](https://github.com/obsproject/obs-studio/issues/12835),
  [obsproject/obs-studio#10808](https://github.com/obsproject/obs-studio/issues/10808).
- On Wayland, push-to-talk and other hold hotkeys stay pressed while the key
  is held and an OBS window has focus, and are released when it is let go,
  also after the keyboard layout changed while it was held (it no longer
  stays pressed until OBS loses focus). *Linux*, 2026-10-11. Issues
  [#210](https://github.com/obs-rust/obs-studio/issues/210),
  [#3069](https://github.com/obs-rust/obs-studio/issues/3069), PR
  [#211](https://github.com/obs-rust/obs-studio/pull/211), upstream
  [obsproject/obs-studio#10701](https://github.com/obsproject/obs-studio/issues/10701).
- VLC Video Source plays 5.1 and 7.1 audio through the correct speakers.
  *All*, 2026-10-11. Issue
  [#251](https://github.com/obs-rust/obs-studio/issues/251), PR
  [#252](https://github.com/obs-rust/obs-studio/pull/252), upstream
  [obsproject/obs-studio#12579](https://github.com/obsproject/obs-studio/issues/12579).
- Audio capture devices on ALSA, JACK and PulseAudio no longer drop out
  every few minutes because their clock is slightly fast or slow. *Linux*,
  2026-10-11. Issue
  [#270](https://github.com/obs-rust/obs-studio/issues/270), PR
  [#271](https://github.com/obs-rust/obs-studio/pull/271), upstream
  [obsproject/obs-studio#4600](https://github.com/obsproject/obs-studio/issues/4600).
- Scene transitions fade the audio again when an output uses Rescale Output.
  *All*, 2026-10-11. Issue
  [#272](https://github.com/obs-rust/obs-studio/issues/272), PR
  [#273](https://github.com/obs-rust/obs-studio/pull/273), upstream
  [obsproject/obs-studio#12912](https://github.com/obsproject/obs-studio/issues/12912).
- The audio monitoring device you choose stays in use when the system
  default output changes (PulseAudio and PipeWire). *Linux*, 2026-10-11.
  Issue [#274](https://github.com/obs-rust/obs-studio/issues/274), PR
  [#275](https://github.com/obs-rust/obs-studio/pull/275), upstream
  [obsproject/obs-studio#10342](https://github.com/obsproject/obs-studio/issues/10342).
- A Media Source keeps its audio sync offset when playback starts or
  restarts. *All*, 2026-10-11. Issue
  [#286](https://github.com/obs-rust/obs-studio/issues/286), PR
  [#287](https://github.com/obs-rust/obs-studio/pull/287), upstream
  [obsproject/obs-studio#11640](https://github.com/obsproject/obs-studio/issues/11640).
- A VLC Video Source playlist no longer cuts the last second of each audio
  track. *All*, 2026-10-12. Issue
  [#301](https://github.com/obs-rust/obs-studio/issues/301), PR
  [#302](https://github.com/obs-rust/obs-studio/pull/302), upstream
  [obsproject/obs-studio#9345](https://github.com/obsproject/obs-studio/issues/9345).
- An audio sync offset changed from 0 on a running source now takes effect,
  and a saved offset applies when a scene collection loads. *All*,
  2026-10-12. Issue
  [#333](https://github.com/obs-rust/obs-studio/issues/333), PR
  [#334](https://github.com/obs-rust/obs-studio/pull/334), upstream
  [obsproject/obs-studio#7912](https://github.com/obsproject/obs-studio/issues/7912).
- An audio input on PulseAudio or PipeWire records again after its stream
  dies, without a settings change or restart. *Linux*, 2026-10-12. Issues
  [#377](https://github.com/obs-rust/obs-studio/issues/377),
  [#1029](https://github.com/obs-rust/obs-studio/issues/1029),
  [#1056](https://github.com/obs-rust/obs-studio/issues/1056), PRs
  [#378](https://github.com/obs-rust/obs-studio/pull/378),
  [#1031](https://github.com/obs-rust/obs-studio/pull/1031),
  [#1057](https://github.com/obs-rust/obs-studio/pull/1057), upstream
  [obsproject/obs-studio#10072](https://github.com/obsproject/obs-studio/issues/10072).
- The VLC Video Source sends its audio as it plays, so volume meters and
  audio callbacks no longer run up to 2 s early or reset every second.
  *All*, 2026-10-12. Issue
  [#404](https://github.com/obs-rust/obs-studio/issues/404), PR
  [#405](https://github.com/obs-rust/obs-studio/pull/405), upstream
  [obsproject/obs-studio#2406](https://github.com/obsproject/obs-studio/issues/2406).
- A Video Delay (Async) filter of more than 2 s no longer breaks up the
  audio of the source into noise. The filter keeps its configured delay when
  graphics ticks skip frames, dropping expired queued pictures and holding
  the last picture across gaps instead of showing newer pictures too early.
  Audio also stays continuous when a graphics stall overflows the incoming
  video queue.
  *All*, 2026-10-13. Issues
  [#521](https://github.com/obs-rust/obs-studio/issues/521),
  [#3368](https://github.com/obs-rust/obs-studio/issues/3368), PRs
  [#522](https://github.com/obs-rust/obs-studio/pull/522),
  [#3515](https://github.com/obs-rust/obs-studio/pull/3515),
  [#3653](https://github.com/obs-rust/obs-studio/pull/3653), upstream
  [obsproject/obs-studio#13830](https://github.com/obsproject/obs-studio/issues/13830).
- Two Audio Input Capture sources on the same device both record cleanly
  when PipeWire runs at a large quantum, and the second one is no longer
  mostly silent. *Linux*, 2026-10-13. Issue
  [#531](https://github.com/obs-rust/obs-studio/issues/531), PR
  [#532](https://github.com/obs-rust/obs-studio/pull/532), upstream
  [obsproject/obs-studio#10808](https://github.com/obsproject/obs-studio/issues/10808).
- A restarted Media Source with a sample rate different from OBS no longer
  starts with a click from the end of its previous playback. *All*,
  2026-10-13. Issue
  [#545](https://github.com/obs-rust/obs-studio/issues/545), PR
  [#546](https://github.com/obs-rust/obs-studio/pull/546), upstream
  [obsproject/obs-studio#7063](https://github.com/obsproject/obs-studio/issues/7063).
- In Studio Mode, the Audio Mixer marks audio sources in groups and nested
  scenes of the previewed scene as Preview. *All*, 2026-10-13. Issue
  [#602](https://github.com/obs-rust/obs-studio/issues/602), PR
  [#603](https://github.com/obs-rust/obs-studio/pull/603), upstream
  [obsproject/obs-studio#13297](https://github.com/obsproject/obs-studio/issues/13297).
- Fade to Color with a switch point of 0% or 100% no longer produces broken
  (NaN) audio. *All*, 2026-10-14. Issue
  [#488](https://github.com/obs-rust/obs-studio/issues/488), PR
  [#687](https://github.com/obs-rust/obs-studio/pull/687).
- When a PulseAudio monitor reset fails, OBS keeps the working monitor
  instead of leaving freed state behind. *Linux*, 2026-10-14. Issues
  [#486](https://github.com/obs-rust/obs-studio/issues/486),
  [#686](https://github.com/obs-rust/obs-studio/issues/686), PR
  [#713](https://github.com/obs-rust/obs-studio/pull/713).
- Removing an ALSA Audio Capture Device source whose device is missing no
  longer crashes or hangs OBS. *Linux*, 2026-10-14. Issue
  [#770](https://github.com/obs-rust/obs-studio/issues/770), PR
  [#771](https://github.com/obs-rust/obs-studio/pull/771), upstream
  [obsproject/obs-studio#9322](https://github.com/obsproject/obs-studio/issues/9322).
- Audio monitoring on PulseAudio and PipeWire catches up after a playback
  stall or drift instead of staying seconds behind. *Linux*, 2026-10-15.
  Issue [#778](https://github.com/obs-rust/obs-studio/issues/778), PR
  [#779](https://github.com/obs-rust/obs-studio/pull/779), upstream
  [obsproject/obs-studio#10548](https://github.com/obsproject/obs-studio/issues/10548),
  [obsproject/obs-studio#3525](https://github.com/obsproject/obs-studio/issues/3525),
  [obsproject/obs-studio#4531](https://github.com/obsproject/obs-studio/issues/4531).
- The Expander filter at a 1:1 ratio no longer turns down the audio that
  follows silence. *All*, 2026-10-16. PR
  [#995](https://github.com/obs-rust/obs-studio/pull/995).
- A disconnected macOS audio device no longer makes OBS retry CoreAudio
  every 300 ms or 2 s forever: retries back off to every 30 s and restart
  quickly when a device is plugged in or the default device changes.
  *macOS*, 2026-10-17. Issue
  [#1358](https://github.com/obs-rust/obs-studio/issues/1358), PR
  [#1370](https://github.com/obs-rust/obs-studio/pull/1370).

- Audio timestamp differences smaller than one sample no longer leave an
  invalid interval in the mixer. *All*, 2026-10-18. Issue
  [#838](https://github.com/obs-rust/obs-studio/issues/838), PR
  [#1333](https://github.com/obs-rust/obs-studio/pull/1333).
- Audio monitoring above 100% volume no longer distorts on PulseAudio and
  PipeWire outputs that play 16-bit, 32-bit or 8-bit integer audio: loud
  samples clip instead of wrapping around. *Linux*, 2026-10-21. Issue
  [#1697](https://github.com/obs-rust/obs-studio/issues/1697), PR
  [#1709](https://github.com/obs-rust/obs-studio/pull/1709).
- A push-to-talk or push-to-mute delay too large to count in nanoseconds
  no longer wraps around and ends the moment the key is released; it holds
  for as long as it can. A negative delay in a scene collection loads as no
  delay. An audio balance outside full left to full right, from a scene
  collection, a plugin or a script, is clamped to that range (NaN is
  centred) instead of inverting or overdriving a channel. *All*, pending
  merge. Issue
  [#2051](https://github.com/obs-rust/obs-studio/issues/2051), PR
  [#2058](https://github.com/obs-rust/obs-studio/pull/2058).
- A source volume that is not a number, negative or infinite, from a scene
  collection, a plugin or a script, no longer silences or corrupts every
  audio track the source is in: NaN is read as 100%, a negative volume as
  0% and an infinite one as 2000% (+26 dB), the most the volume controls
  allow. *All*, pending merge. Issue
  [#2108](https://github.com/obs-rust/obs-studio/issues/2108).
- Desktop Audio set to "Default" on PulseAudio no longer goes silent when the
  default output changes, and no longer records the microphone when the
  default output is unplugged: it follows the new default output. Saving its
  properties unchanged no longer restarts it. A transient monitor lookup error
  while PipeWire changes the default output is retried, so capture resumes
  without another device change. *Linux*, pending merge. Issues
  [#3630](https://github.com/obs-rust/obs-studio/issues/3630),
  [#2260](https://github.com/obs-rust/obs-studio/issues/2260), PR
  [#2271](https://github.com/obs-rust/obs-studio/pull/2271), upstream
  [obsproject/obs-studio#4828](https://github.com/obsproject/obs-studio/issues/4828),
  [obsproject/obs-studio#3211](https://github.com/obsproject/obs-studio/issues/3211).
- Desktop Audio set to "Default" on PipeWire also comes back after a headset
  is unplugged and plugged in again. PipeWire sometimes does not say that it is
  the default output again, and OBS then recorded silence until the source was
  restarted. OBS now checks by itself, so it takes about a second in that case.
  *Linux*, pending merge. Issue
  [#4944](https://github.com/obs-rust/obs-studio/issues/4944).
- A browser source playing sound through WebAudio (alert boxes and the like)
  no longer goes silent for good when Chromium's audio service process dies;
  its sound comes back about 3 s later, without a page refresh or toggling
  "Control audio via OBS". A page that paused its own audio stays paused.
  *All*, pending merge. Issue
  [#2328](https://github.com/obs-rust/obs-studio/issues/2328), upstream
  [obsproject/obs-studio#10586](https://github.com/obsproject/obs-studio/issues/10586).
- A browser source with "Control audio via OBS" no longer raises the audio
  buffering of every source for good (up to 960 ms of added latency) when
  its audio arrives late under load. Audio that arrives too late to mix is
  dropped and logged instead: during such a stall the browser source is
  silent for about the stall's length (up to about a second), and other
  sources keep their latency. *All*, pending merge. Issue
  [#2335](https://github.com/obs-rust/obs-studio/issues/2335).
- An audio source that starts less than one sample (about 0.02 ms) before
  the audio mixer's next step no longer raises the audio buffering of every
  source to the maximum. By chance, the program sound could end up 960 ms
  late until OBS was restarted. *All*, pending merge. Issue
  [#7896](https://github.com/obs-rust/obs-studio/issues/7896).
- A source set to "Monitor Only" before 33.0 no longer plays into the
  stream and recordings after the upgrade: it loads with monitoring on and
  muted, the 33.0 form of monitor-only. Sources saved by 33.0 are
  unchanged. *All*, pending merge. Issue
  [#2444](https://github.com/obs-rust/obs-studio/issues/2444), upstream
  [obsproject/obs-studio@646836a](https://github.com/obsproject/obs-studio/commit/646836a3118ca961653c69da1ece902bc3dd9f92).
- Audio monitoring of a Media Source playing a song with embedded cover
  art keeps working after the source restarts (the scene is shown again,
  or the file loops), instead of going silent until monitoring is switched
  off and on. *Windows*, pending merge. Issue
  [#2530](https://github.com/obs-rust/obs-studio/issues/2530), upstream
  [obsproject/obs-studio#9428](https://github.com/obsproject/obs-studio/issues/9428),
  [obsproject/obs-studio#11739](https://github.com/obsproject/obs-studio/issues/11739),
  [obsproject/obs-studio#14091](https://github.com/obsproject/obs-studio/pull/14091).
- Audio monitoring to a playback device with 7 or more than 8 channels (a
  6.1 speaker setup, or an audio interface with 10 or more outputs on one
  device) logs that OBS has no speaker layout for the device's channels,
  instead of failing with only a resampler error. Devices OBS could play to
  before get the same layout. *Windows*, 2026-10-27. Issue
  [#2559](https://github.com/obs-rust/obs-studio/issues/2559).
- Audio monitoring on macOS no longer goes silent for good when CoreAudio
  refuses one buffer of audio: the monitor starts playing again with the
  next audio instead of staying silent until the monitoring device is
  changed. *macOS*, 2026-11-01. Issue
  [#3328](https://github.com/obs-rust/obs-studio/issues/3328).
- The macOS monitoring device list no longer reads device ids CoreAudio
  never wrote when a device goes away while the list is being built, which
  could list a device twice. *macOS*, 2026-11-01. Issue
  [#3359](https://github.com/obs-rust/obs-studio/issues/3359).
- A scene transition's audio fade no longer jumps partway through a block
  of audio, or puts the left and right channels at different points of the
  fade, when the transition moves while that audio is being mixed (for
  example while you drag the Studio Mode T-bar). *All*, 2026-11-02. Issue
  [#3499](https://github.com/obs-rust/obs-studio/issues/3499).
- An audio source that starts or stops waiting for audio while the mix runs
  is no longer mixed for one more tick from a buffer being reset, or left out
  of the mix for a tick it had audio for: the audio tick reads that state
  under the source's audio lock. *All*, 2026-11-08. Issue
  [#4068](https://github.com/obs-rust/obs-studio/issues/4068).
- A Media Source playing a local file keeps picture and sound together
  after its playback falls behind for a moment (a busy machine, a slow
  decode): it goes on from where it is instead of sending the frames it
  missed all at once, which put the sound up to the length of the stall
  out of step with the picture. *All*, 2026-12-24. Issue
  [#7602](https://github.com/obs-rust/obs-studio/issues/7602).
- Changing the monitoring device on Windows at the same moment the default
  playback device changes no longer risks using freed memory and crashing
  OBS: the default-device change reads the monitoring device selection on the
  UI thread when it handles the change. An explicitly chosen endpoint still
  does not follow the default device. *Windows*, pending merge. Issue
  [#8014](https://github.com/obs-rust/obs-studio/issues/8014), PR
  [#8098](https://github.com/obs-rust/obs-studio/pull/8098).
- A source already set to monitor a playback device no longer stays silent
  until monitoring is switched off and on again when that device cannot be
  opened as monitoring starts (for example starting OBS before a USB headset
  is plugged in): the monitor stays on the source and tries the device again
  after one second, waiting longer after each further failure, and plays once
  the device is back or another device is chosen. *Windows*, pending merge.
  Issue [#8012](https://github.com/obs-rust/obs-studio/issues/8012).

### Encoding, streaming and recording

- A recording no longer fails with "incomplete UTF-8 string" when a long
  filename cuts a multibyte character at 255 bytes. *All*, 2026-10-09. Issue
  [#21](https://github.com/obs-rust/obs-studio/issues/21), PRs
  [#23](https://github.com/obs-rust/obs-studio/pull/23),
  [#26](https://github.com/obs-rust/obs-studio/pull/26), upstream
  [obsproject/obs-studio#11211](https://github.com/obsproject/obs-studio/issues/11211).
- The SVT-AV1 encoder now uses CBR rate control when CBR is selected, and
  invalid SVT-AV1 options stop the encoder with an error. *All*, 2026-10-09.
  Issue [#24](https://github.com/obs-rust/obs-studio/issues/24), PR
  [#63](https://github.com/obs-rust/obs-studio/pull/63), upstream
  [obsproject/obs-studio#13849](https://github.com/obsproject/obs-studio/issues/13849).
- OBS no longer crashes when an RTMP server returns a connect error without
  a description. *All*, 2026-10-09. Issue
  [#57](https://github.com/obs-rust/obs-studio/issues/57), PR
  [#64](https://github.com/obs-rust/obs-studio/pull/64), upstream
  [obsproject/obs-studio#13144](https://github.com/obsproject/obs-studio/issues/13144).
- OBS no longer reads past the end of malformed or unusual AV1 packets, and
  AV1 headers with an extension byte and no size field get the correct size.
  *All*, 2026-10-10. PR
  [#103](https://github.com/obs-rust/obs-studio/pull/103).
- An encoder header that no HEVC, H.264 or AV1 configuration can be built
  from is logged as an error. Hybrid MP4/MOV, FLV and RTMP no longer write a
  configuration box or sequence start tag whose size counts bytes it does
  not hold, which made the rest of the file or stream unreadable. *All*,
  pending merge. Issue
  [#7862](https://github.com/obs-rust/obs-studio/issues/7862).
- Streaming over RTMP or recording to FLV no longer crashes on an empty
  packet on a secondary audio track. *All*, 2026-10-10. Issue
  [#101](https://github.com/obs-rust/obs-studio/issues/101), PR
  [#110](https://github.com/obs-rust/obs-studio/pull/110).
- FFmpeg VAAPI encoders start on the default device, with a log message,
  when the saved VAAPI device is not usable on this machine. *Linux*,
  2026-10-11. Issue
  [#197](https://github.com/obs-rust/obs-studio/issues/197), PR
  [#198](https://github.com/obs-rust/obs-studio/pull/198), upstream
  [obsproject/obs-studio#13773](https://github.com/obsproject/obs-studio/issues/13773).
- In Advanced output mode, recording and split file names have characters
  such as : replaced, the same as in Simple mode. *All*, 2026-10-11. Issue
  [#199](https://github.com/obs-rust/obs-studio/issues/199), PR
  [#200](https://github.com/obs-rust/obs-studio/pull/200), upstream
  [obsproject/obs-studio#13786](https://github.com/obsproject/obs-studio/issues/13786).
- Starting a recording or stream with a VAAPI texture encoder and a color
  format other than NV12 or P010 no longer crashes OBS; it uses the CPU
  VAAPI encoder instead. *Linux*, 2026-10-11. Issue
  [#206](https://github.com/obs-rust/obs-studio/issues/206), PR
  [#207](https://github.com/obs-rust/obs-studio/pull/207), upstream
  [obsproject/obs-studio#12731](https://github.com/obsproject/obs-studio/issues/12731).
- Recording with the FFmpeg VAAPI H.264 or HEVC encoder no longer crashes at
  the start when the first packet holds only headers. *Linux*, 2026-10-11.
  Issue [#216](https://github.com/obs-rust/obs-studio/issues/216), PR
  [#218](https://github.com/obs-rust/obs-studio/pull/218), upstream
  [obsproject/obs-studio#13316](https://github.com/obsproject/obs-studio/issues/13316).
- The replay buffer stops while a shared recording is paused, and OBS no
  longer hangs on exit in that case. *All*, 2026-10-11. Issue
  [#223](https://github.com/obs-rust/obs-studio/issues/223), PR
  [#224](https://github.com/obs-rust/obs-studio/pull/224), upstream
  [obsproject/obs-studio#7249](https://github.com/obsproject/obs-studio/issues/7249).
- WHIP streams at 23.976 or 59.94 fps no longer drift out of audio/video
  sync over time. *All*, 2026-10-11. Issue
  [#225](https://github.com/obs-rust/obs-studio/issues/225), PR
  [#226](https://github.com/obs-rust/obs-studio/pull/226), upstream
  [obsproject/obs-studio#13970](https://github.com/obsproject/obs-studio/issues/13970).
- When OBS renders on the CPU, the GPU dialog no longer marks a GPU as
  "OBS Active", and the status light's tooltip says that OBS renders on the
  CPU. *All platforms*, pending merge. Issue
  [#8332](https://github.com/obs-rust/obs-studio/issues/8332).
- When a stream fails to start, OBS shuts down its encoders and releases
  hardware encoder sessions such as NVENC. *All*, 2026-10-11. Issue
  [#236](https://github.com/obs-rust/obs-studio/issues/236), PR
  [#237](https://github.com/obs-rust/obs-studio/pull/237), upstream
  [obsproject/obs-studio#10651](https://github.com/obsproject/obs-studio/issues/10651).
- When the recording muxer process stops during a recording, OBS now sees
  the write failure instead of discarding all later data in silence. *Linux,
  macOS*, 2026-10-11. Issue
  [#264](https://github.com/obs-rust/obs-studio/issues/264), PR
  [#265](https://github.com/obs-rust/obs-studio/pull/265).
- A mono Opus audio track set above 256 kbps now starts (at 256 kbps, with a
  log warning) instead of failing. *All*, 2026-10-12. Issue
  [#295](https://github.com/obs-rust/obs-studio/issues/295), PR
  [#296](https://github.com/obs-rust/obs-studio/pull/296), upstream
  [obsproject/obs-studio#12753](https://github.com/obsproject/obs-studio/issues/12753).
- An encoder error during a recording no longer freezes OBS or leaves an
  output that shares the encoder unable to start. *All*, 2026-10-12. Issue
  [#298](https://github.com/obs-rust/obs-studio/issues/298), PR
  [#299](https://github.com/obs-rust/obs-studio/pull/299), upstream
  [obsproject/obs-studio#9946](https://github.com/obsproject/obs-studio/issues/9946).
- Recordings that start in the same second no longer write to the same file
  and overwrite each other. *All*, 2026-10-12. Issue
  [#308](https://github.com/obs-rust/obs-studio/issues/308), PR
  [#309](https://github.com/obs-rust/obs-studio/pull/309), upstream
  [obsproject/obs-studio#10750](https://github.com/obsproject/obs-studio/issues/10750).
- A custom FFmpeg recording to WebM/VP9 with the BGRA format now starts and
  keeps its alpha channel. *All*, 2026-10-12. Issue
  [#310](https://github.com/obs-rust/obs-studio/issues/310), PR
  [#311](https://github.com/obs-rust/obs-studio/pull/311), upstream
  [obsproject/obs-studio#13785](https://github.com/obsproject/obs-studio/issues/13785).
- When OBS draws on the processor with Mesa's llvmpipe, the GPU status dialog
  and the log say that this can crash OBS in rare cases, because of a bug in
  Mesa. *Linux*, pending merge. Issue
  [#8331](https://github.com/obs-rust/obs-studio/issues/8331).
- With Rescale Output on, Stats counts frames skipped due to encoding lag
  and the status bar warns about encoder overload. *All*, 2026-10-12. Issue
  [#336](https://github.com/obs-rust/obs-studio/issues/336), PR
  [#337](https://github.com/obs-rust/obs-studio/pull/337), upstream
  [obsproject/obs-studio#11078](https://github.com/obsproject/obs-studio/issues/11078).
- Caption text longer than 128 bytes, also from obs-websocket
  SendStreamCaption, is wrapped and paged instead of cut off. *All*,
  2026-10-12. PR [#341](https://github.com/obs-rust/obs-studio/pull/341).
- Stopping a Custom Output (FFmpeg) recording no longer crashes or freezes
  OBS, for example with libvpx. *All*, 2026-10-12. Issue
  [#354](https://github.com/obs-rust/obs-studio/issues/354), PR
  [#355](https://github.com/obs-rust/obs-studio/pull/355), upstream
  [obsproject/obs-studio#7536](https://github.com/obsproject/obs-studio/issues/7536).
- Remuxing an MKV recording to MP4 or MOV keeps the audio sample-accurate,
  so it no longer crackles in QuickTime and Final Cut Pro. *All*,
  2026-10-12. Issue
  [#359](https://github.com/obs-rust/obs-studio/issues/359), PR
  [#360](https://github.com/obs-rust/obs-studio/pull/360), upstream
  [obsproject/obs-studio#13249](https://github.com/obsproject/obs-studio/issues/13249).
- Another way for OBS to hang is gone: listing the scenes of a canvas, as
  saving, removing a scene and plugins do, no longer keeps other threads from
  using the canvas until it is done. A scene that was just removed is no longer
  visited, and a renamed scene keeps its place in the list. *All*, pending
  merge. Issues [#8020](https://github.com/obs-rust/obs-studio/issues/8020) and
  [#7702](https://github.com/obs-rust/obs-studio/issues/7702).
- A plugin that goes through all canvases can now delete or rename them on the
  way. Deleting the next one could crash OBS, and renaming each one made OBS
  hang. *All*, pending merge. Issue
  [#7702](https://github.com/obs-rust/obs-studio/issues/7702).
- In Advanced output mode, "Ignore streaming service setting
  recommendations" keeps your encoder settings, such as CQP or CRF. *All*,
  2026-10-12. Issue
  [#368](https://github.com/obs-rust/obs-studio/issues/368), PR
  [#369](https://github.com/obs-rust/obs-studio/pull/369), upstream
  [obsproject/obs-studio#4125](https://github.com/obsproject/obs-studio/issues/4125).
- FFmpeg output recordings that convert the pixel format no longer leak
  memory for each recording. *All*, 2026-10-12. PR
  [#375](https://github.com/obs-rust/obs-studio/pull/375).
- A caption character that EIA-608 cannot encode (for example CJK or emoji)
  becomes a gap, and the rest of the caption row is still sent. *All*,
  2026-10-12. Issue
  [#376](https://github.com/obs-rust/obs-studio/issues/376), PR
  [#412](https://github.com/obs-rust/obs-studio/pull/412).
- Hybrid MP4 recordings with 5.1 audio play with sound in VLC 3. *All*,
  2026-10-13. Issue
  [#494](https://github.com/obs-rust/obs-studio/issues/494), PR
  [#495](https://github.com/obs-rust/obs-studio/pull/495).
- A recording with Custom Output (FFmpeg) set to "Output to URL" is no
  longer stopped for low disk space. *All*, 2026-10-13. Issue
  [#526](https://github.com/obs-rust/obs-studio/issues/526), PR
  [#527](https://github.com/obs-rust/obs-studio/pull/527), upstream
  [obsproject/obs-studio#12952](https://github.com/obsproject/obs-studio/issues/12952).
- With dynamic bitrate on, a video bitrate that you change while live stays
  in effect after network congestion. *All*, 2026-10-13. Issue
  [#574](https://github.com/obs-rust/obs-studio/issues/574), PR
  [#575](https://github.com/obs-rust/obs-studio/pull/575), upstream
  [obsproject/obs-studio#12235](https://github.com/obsproject/obs-studio/issues/12235).
- A source with Subtract blending no longer shows black in a rescaled
  recording or stream. *All*, 2026-10-13. Issue
  [#580](https://github.com/obs-rust/obs-studio/issues/580), PR
  [#581](https://github.com/obs-rust/obs-studio/pull/581), upstream
  [obsproject/obs-studio#10746](https://github.com/obsproject/obs-studio/issues/10746).
- A saved replay uses the current filename settings, not the settings from
  when the replay buffer started. *All*, 2026-10-13. Issue
  [#583](https://github.com/obs-rust/obs-studio/issues/583), PR
  [#584](https://github.com/obs-rust/obs-studio/pull/584), upstream
  [obsproject/obs-studio#10923](https://github.com/obsproject/obs-studio/issues/10923).
- A recording started while the replay buffer runs starts at once, instead
  of waiting for the next keyframe or leaving an empty file. *All*,
  2026-10-13. Issues
  [#593](https://github.com/obs-rust/obs-studio/issues/593),
  [#597](https://github.com/obs-rust/obs-studio/issues/597), PRs
  [#594](https://github.com/obs-rust/obs-studio/pull/594),
  [#598](https://github.com/obs-rust/obs-studio/pull/598), upstream
  [obsproject/obs-studio#12069](https://github.com/obsproject/obs-studio/issues/12069).
- Tools > Output Timer shows Start again after its timer stopped the output
  while the dialog was closed. *All*, 2026-10-13. Issue
  [#600](https://github.com/obs-rust/obs-studio/issues/600), PR
  [#601](https://github.com/obs-rust/obs-studio/pull/601), upstream
  [obsproject/obs-studio#10900](https://github.com/obsproject/obs-studio/issues/10900).
- Restarting the same output no longer makes its interleaving batch limit
  grow each time. *All*, 2026-10-14. Issues
  [#487](https://github.com/obs-rust/obs-studio/issues/487),
  [#686](https://github.com/obs-rust/obs-studio/issues/686), PR
  [#704](https://github.com/obs-rust/obs-studio/pull/704).
- **HDR in P416 has the right colors.** Saturated colors were too strong: pure
  blue came out almost twice as bright. White and gray were right.
  *All platforms*, pending merge.
  Issue [#8319](https://github.com/obs-rust/obs-studio/issues/8319).
- A RIST stream that fails to open no longer can crash OBS by freeing its
  credentials twice. *All*, 2026-10-14. Issues
  [#482](https://github.com/obs-rust/obs-studio/issues/482),
  [#686](https://github.com/obs-rust/obs-studio/issues/686), PR
  [#705](https://github.com/obs-rust/obs-studio/pull/705).
- A GPU encoder that starts while the last one on the same video mix stops
  keeps getting frames; before, it could stop receiving frames. *All*,
  2026-10-14. PR [#736](https://github.com/obs-rust/obs-studio/pull/736).
- Quitting OBS while it records stops the recording correctly, so the end of
  the recording is not lost. *All*, 2026-10-15. Issue
  [#780](https://github.com/obs-rust/obs-studio/issues/780), PR
  [#781](https://github.com/obs-rust/obs-studio/pull/781).
- Start Recording no longer crashes OBS after an earlier attempt failed with
  "Unable to write to". *All*, 2026-10-15. Issue
  [#802](https://github.com/obs-rust/obs-studio/issues/802), PR
  [#803](https://github.com/obs-rust/obs-studio/pull/803), upstream
  [obsproject/obs-studio#11940](https://github.com/obsproject/obs-studio/issues/11940).
- When the stream server name cannot be resolved, the log shows the real
  lookup error instead of "Success". *All*, 2026-10-15. Issue
  [#903](https://github.com/obs-rust/obs-studio/issues/903), PR
  [#918](https://github.com/obs-rust/obs-studio/pull/918).
- With bitrate limiting on, the VideoToolbox encoder on macOS gets the
  configured limit values; before, it got wrong values. *macOS*, 2026-10-16.
  PR [#996](https://github.com/obs-rust/obs-studio/pull/996).
- **Docks are easier to resize.** The mouse grabs the line between two docks
  in 6 pixels instead of 2 to 4, and the System theme highlights it under the
  pointer. *All platforms*, pending merge.
  Issue [#8318](https://github.com/obs-rust/obs-studio/issues/8318).
- An SRT stream that fails to connect no longer disconnects the other SRT
  streams and Media Sources in OBS. *All*, 2026-10-16. Issue
  [#1101](https://github.com/obs-rust/obs-studio/issues/1101), PR
  [#1102](https://github.com/obs-rust/obs-studio/pull/1102), upstream
  [obsproject/obs-studio#12361](https://github.com/obsproject/obs-studio/issues/12361).
- A recording or stream through the Custom FFmpeg Output keeps its last
  second of video and audio when it stops. *All*, 2026-10-16. Issue
  [#1124](https://github.com/obs-rust/obs-studio/issues/1124), PR
  [#1125](https://github.com/obs-rust/obs-studio/pull/1125).
- With the replay buffer on, a hotkey change in Settings no longer makes OBS
  log "Failed reading json string" each time the replay buffer is created.
  *All*, 2026-10-17. Issue
  [#1137](https://github.com/obs-rust/obs-studio/issues/1137), PR
  [#1138](https://github.com/obs-rust/obs-studio/pull/1138), upstream
  [obsproject/obs-studio#14014](https://github.com/obsproject/obs-studio/issues/14014).
- Starting a Twitch, Amazon IVS or Dacast stream while their ingest server
  list cannot be downloaded no longer stalls 3 s before connecting (5 s in
  the Auto-Configuration Wizard): the wait ends as soon as the download
  fails. *All*, 2026-10-17. Issue
  [#1347](https://github.com/obs-rust/obs-studio/issues/1347), PR
  [#1353](https://github.com/obs-rust/obs-studio/pull/1353).
- Stop Streaming stops an SRT listener stream that is waiting for its caller
  to come back, and OBS quits while a listener waits; before, the stream
  never stopped and OBS never finished quitting. *All*, 2026-10-18. Issue
  [#1421](https://github.com/obs-rust/obs-studio/issues/1421), PR
  [#1422](https://github.com/obs-rust/obs-studio/pull/1422), upstream
  [obsproject/obs-studio#12250](https://github.com/obsproject/obs-studio/issues/12250).
- OBS no longer crashes when an SRT or RIST stream reconnects after its
  connection dropped; before, a packet left from the dropped connection could
  reach the new connection before its header and kill OBS. *All*,
  2026-10-19. Issue
  [#1423](https://github.com/obs-rust/obs-studio/issues/1423), PR
  [#1475](https://github.com/obs-rust/obs-studio/pull/1475).
- **Low-latency audio outputs play the mix.** With "Output Monitoring Mix"
  off, the PipeWire and JACK outputs were silent. *Linux*, pending merge.
  Issue [#8315](https://github.com/obs-rust/obs-studio/issues/8315).
- Automatic file splitting by time splits Hybrid MP4 recordings again: the
  next file starts at the first keyframe after the split time, as for MKV
  and MP4. Before, the recording stayed in one file unless a keyframe fell
  within 1 ms of the split time. *All*, 2026-10-19. Issue
  [#1476](https://github.com/obs-rust/obs-studio/issues/1476), PR
  [#1477](https://github.com/obs-rust/obs-studio/pull/1477), upstream
  [obsproject/obs-studio#14051](https://github.com/obsproject/obs-studio/issues/14051),
  port of
  [obsproject/obs-studio#14052](https://github.com/obsproject/obs-studio/pull/14052).
- Settings > Output (Advanced) with a profile that names a video encoder
  OBS does not have (a profile copied from a machine with an AMD encoder,
  for example) selects a fallback encoder, x264 for most, and shows its
  settings. Before, the encoder settings read "No properties available",
  the streaming list showed an encoder that was not in use, the recording
  list was empty and OK only said "No Encoder Selected". The profile changes
  only when the output settings are saved. *All*, 2026-10-20. Issue
  [#1490](https://github.com/obs-rust/obs-studio/issues/1490), PR
  [#1491](https://github.com/obs-rust/obs-studio/pull/1491), upstream
  [obsproject/obs-studio#3531](https://github.com/obsproject/obs-studio/issues/3531).
- Settings > Output (Advanced) recovers missing streaming and recording
  audio encoders when a compatible replacement is available, and only saves
  it on Apply or OK. If no compatible encoder can be selected, OBS takes
  the user to the affected audio control with a specific explanation.
  *All*, pending merge. Issue [#8083](https://github.com/obs-rust/obs-studio/issues/8083),
  PR [#8085](https://github.com/obs-rust/obs-studio/pull/8085).
- With Enhanced Broadcasting (multitrack video), the Broadcast Performance
  Metrics of a frame whose time falls on a whole second carry that time.
  Before, the time read 900 ms early (`…:32.1000Z` for `…:33.000Z`).
  *All*, 2026-10-20. Issue
  [#1505](https://github.com/obs-rust/obs-studio/issues/1505), PR
  [#1508](https://github.com/obs-rust/obs-studio/pull/1508).
- A plugin or libobs-based tool that builds a file name from a format with
  `%FPS`, `%CRES`, `%ORES` or `%VF` before video is set up gets `0`, `0x0`
  and `None` there. Before, those were formatted from uninitialized memory
  (names like `2880154539x2880154539`). *All*, 2026-10-20. Issue
  [#1509](https://github.com/obs-rust/obs-studio/issues/1509), PRs
  [#1562](https://github.com/obs-rust/obs-studio/pull/1562) and
  [#1565](https://github.com/obs-rust/obs-studio/pull/1565).
- Streaming over RTMP no longer leaks memory each time the server drops the
  connection before the first video frame is sent, or sends a message OBS
  can't read before it drops the connection. *All*, 2026-10-20. Issue
  [#1573](https://github.com/obs-rust/obs-studio/issues/1573), PR
  [#1574](https://github.com/obs-rust/obs-studio/pull/1574), upstream
  [obsproject/obs-studio#9972](https://github.com/obsproject/obs-studio/issues/9972).
  [#1509](https://github.com/obs-rust/obs-studio/issues/1509), PRs
  [#1562](https://github.com/obs-rust/obs-studio/pull/1562) and
  [#1565](https://github.com/obs-rust/obs-studio/pull/1565).
- **Small-format plugin textures are right at every width.** With OpenGL, a
  mask or another texture of 1 or 2 bytes per pixel came out skewed at most
  odd widths. *Linux, macOS (OpenGL)*, pending merge.
  Issue [#8314](https://github.com/obs-rust/obs-studio/issues/8314).
- With a stream delay, a stream started again after it stopped on its own
  (the connection dropped with Automatically Reconnect off, or an encoder
  error) shows as streaming again. Before, OBS and obs-websocket never
  reported it as started, and the delayed output passed packets on before
  it had connected. *All*, 2026-10-20. Issue
  [#1571](https://github.com/obs-rust/obs-studio/issues/1571), PR
  [#1572](https://github.com/obs-rust/obs-studio/pull/1572).
- An output whose only video encoder is not in the first slot (a plugin
  that sets one with `obs_output_set_video_encoder2()` and an index above 0)
  starts on its first keyframe, with its timestamps starting at 0. Before,
  the first keyframe was never sent and the output started on a frame that
  is not a keyframe. *All*, 2026-10-21. Issue
  [#1611](https://github.com/obs-rust/obs-studio/issues/1611), PR
  [#1612](https://github.com/obs-rust/obs-studio/pull/1612).
- Captions sent to an output whose video codec cannot carry them (not
  H.264, HEVC or AV1, for example ProRes or a plugin's codec) no longer
  leak a copy of a video frame for each caption. *All*, 2026-10-22. Issue
  [#1777](https://github.com/obs-rust/obs-studio/issues/1777), PR
  [#1778](https://github.com/obs-rust/obs-studio/pull/1778).
- A plugin or script that adds an encoder region of interest (ROI) that is
  upside down (bottom above top, or right left of left) or has a NaN
  priority gets it refused, as a too small one is; before, it was stored and
  passed to the encoder's quality map. An ROI edge that an upscaled
  encoder scales past the largest value an edge can hold gets that value
  instead of an undefined one, and a NULL encoder no longer crashes OBS. *All*, pending merge. Issue
  [#1959](https://github.com/obs-rust/obs-studio/issues/1959), PR
  [#1964](https://github.com/obs-rust/obs-studio/pull/1964).
- Changing the bitrate of a QSV encoder while streaming no longer races the
  other QSV encoders: the reset now takes the lock they share. A device that
  stays busy or stops finishing frames now stops the output with an error
  instead of leaving it connected at 0 kbps. Live bitrate changes now also
  apply in VBR and in CBR with "low" or "normal" latency, and settings that
  leave the bitrate alone no longer reset the encoder. *Linux, Windows*,
  pending merge. Issue
  [#2291](https://github.com/obs-rust/obs-studio/issues/2291), upstream
  [obsproject/obs-studio#13228](https://github.com/obsproject/obs-studio/issues/13228).
- Removing the video encoder from an output that has a rescale size set
  no longer logs a NULL parameter for `obs_encoder_set_scaled_size()`, and
  an encoder set on an output while it is being destroyed no longer leaves
  a caption track behind in the slot it could not take. *All*, pending
  merge. Issue
  [#2491](https://github.com/obs-rust/obs-studio/issues/2491).
- **10-bit RGB capture has all its greens.** Green from a DeckLink card in
  10-bit RGB had 64 levels instead of 1024, which shows as banding. Very
  bright pixels no longer overflow in I010 output, and opaque 12-bit video
  with alpha is fully opaque. *All platforms*, pending merge.
  Issue [#8311](https://github.com/obs-rust/obs-studio/issues/8311).
- A Windows stream to an `rtmps://` service keeps "Enable network
  optimizations" and low-latency mode instead of turning both off with a log
  line. The optimized socket loop now waits for the TLS layer (a full buffer
  or a pending handshake) instead of spinning, reports a TLS failure with the
  Mbed TLS reason, and no longer drops queued bytes when it retries a write
  the transport had not accepted. *Windows*, pending merge. Issue
  [#2220](https://github.com/obs-rust/obs-studio/issues/2220), PR
  [#2778](https://github.com/obs-rust/obs-studio/pull/2778).
- With Enhanced Broadcasting (multitrack video), an encoder rung that runs at
  a lower frame rate than the canvas (a frame rate divisor above 1) starts on
  the group's start frame instead of sending no frames at all. *All*, pending
  merge. Issue [#2920](https://github.com/obs-rust/obs-studio/issues/2920),
  PR [#2926](https://github.com/obs-rust/obs-studio/pull/2926).
- A stream whose reconnect settings come from a script, a plugin or a
  hand-edited profile no longer waits longer than 15 minutes before its
  first reconnect attempt, nor about 49 days for a negative delay, and a
  negative retry count stops the stream on a disconnect instead of starting
  a reconnect that gives up at once. Every wait between attempts now stays
  between 0 and 15 minutes. *All*, 2026-10-30. Issue
  [#2990](https://github.com/obs-rust/obs-studio/issues/2990).
- Pausing a recording whose one audio encoder a script or plugin set on
  two tracks no longer hangs OBS, and pausing an output in a libobs host
  that never set up video no longer crashes it. *All*, 2026-10-30. Issue
  [#3020](https://github.com/obs-rust/obs-studio/issues/3020).
- A recording paused and resumed in quick succession (a double press of the
  pause hotkey, a script or a websocket client) keeps its audio after the
  resume instead of losing it for the rest of the recording, and an encoder
  with a frame rate divisor resumes its video instead of staying paused. In
  both cases the output can be paused again. *All*, 2026-10-30. Issue
  [#3033](https://github.com/obs-rust/obs-studio/issues/3033).
- **WHIP streams end where you stop them.** The last 0.8 s were missing: a
  stop closed the connection before the encoder had given out its last
  frames. A forced stop still ends at once. *All platforms*, pending merge.
  Issue [#8310](https://github.com/obs-rust/obs-studio/issues/8310).
- A stream or recording that the CPU converts to a 4:2:0 format (NV12,
  I420, P010 and the like) at an odd output height no longer has a
  wrong-coloured bottom row: the scaler now copies the last chroma row it
  writes instead of leaving that row of the frame unwritten. *All*,
  2026-10-31. Issue
  [#3159](https://github.com/obs-rust/obs-studio/issues/3159).
- An SRT Media Source in listener mode reconnects while a recording runs;
  before, on Windows, it reconnected only after the recording stopped. The
  helper processes OBS starts, such as the recording's muxer, no longer
  inherit OBS's sockets and open files, so a socket a source closed is
  really closed. *All*, 2026-11-01. Issue
  [#3449](https://github.com/obs-rust/obs-studio/issues/3449), upstream
  [obsproject/obs-studio#4596](https://github.com/obsproject/obs-studio/issues/4596).
- With "Remember these settings" on in the YouTube broadcast dialog, the
  "Automatically stop" checkbox comes back as it was saved, instead of as
  whatever "Automatically start" was, so a broadcast no longer ends, or
  stays live, against the user's choice. *All*, 2026-11-01. Issue
  [#3448](https://github.com/obs-rust/obs-studio/issues/3448), upstream
  obs-studio issue 13856.
- OBS no longer hangs on exit when a recording was stopped before it got
  any data, such as a Source Record recording of a source whose audio had
  not started yet. Such a recording now stops at once and can start
  again. *All*, 2026-11-06. Issue
  [#3739](https://github.com/obs-rust/obs-studio/issues/3739).
- **The stream bitrate that OBS shows counts every audio track.** RTMP left
  out all but the first, for example Twitch's track for past broadcasts. And
  dynamic bitrate no longer raises the bitrate on a slow connection, or sets
  it to 0, with some bitrate tables of a service. *All platforms*, pending
  merge. Issue [#8166](https://github.com/obs-rust/obs-studio/issues/8166).
- OBS no longer crashes when a recording stops or fails right after it was
  started, before it got any data, with an older Source Record filter
  (before 0.5.0): such a stop sent the output's stop signal twice, and the
  filter freed its data twice. *All*, 2026-11-13. Issue
  [#3799](https://github.com/obs-rust/obs-studio/issues/3799).
- An encoder that fails before its recording or stream got any data, such
  as a hardware encoder failing on its first frame, is now stopped once:
  the stop no longer also shuts the encoder down from the output's own end
  of capture at the same moment, depending on timing. *All*, 2026-12-09.
  Issue [#6381](https://github.com/obs-rust/obs-studio/issues/6381).
- OBS no longer hangs on exit after a stream was stopped while it waited to
  reconnect, such as an SRT stream (from OBS or from a Source Record filter)
  to a server that does not answer. The stop now finishes at once.
  *All*, 2026-11-07. Issue
  [#3739](https://github.com/obs-rust/obs-studio/issues/3739).
- A recording format or quality changed while OBS runs, such as an
  obs-websocket `SetProfileParameter`, now applies at the next start instead
  of half-applying: the file is named for the muxer the recording output was
  built with, and a Stream to HQ change no longer leaves the recording
  unable to start. OBS logs one line per start when the change waits for a
  restart. *All*, 2026-12-01. Issue
  [#6078](https://github.com/obs-rust/obs-studio/issues/6078).

- Changing the streaming encoder while OBS runs now waits for the next start
  instead of feeding the old encoder the new encoder's preset (which logged
  `Invalid preset`); OBS says which encoder it is still using. Issue
  [#6091](https://github.com/obs-rust/obs-studio/issues/6091), PR
  [#6092](https://github.com/obs-rust/obs-studio/pull/6092).
- WHIP uses the TURN over TLS (`turns:`) servers a WHIP server offers,
  instead of dropping them with `Invalid ICE server URL`. *All*, pending
  merge. Issue [#6139](https://github.com/obs-rust/obs-studio/issues/6139),
  upstream
  [obsproject/obs-studio#14283](https://github.com/obsproject/obs-studio/issues/14283).
- **SRT and RIST streams end where you stop them.** The last second was
  missing: a stop closed the connection before the encoder had given out its
  last frames. A forced stop still ends at once. *All platforms*, pending
  merge. Issue
  [#8307](https://github.com/obs-rust/obs-studio/issues/8307).
- When a streaming server rejects the stream (for example TikTok after a
  stale stream key), the output error now gives the server's reason and says
  to check the stream key, instead of failing without one. *All*, pending
  merge. Issue [#6158](https://github.com/obs-rust/obs-studio/issues/6158).
- OBS no longer crashes (or freezes its window) when a stream output that
  failed to connect is released right away, as Aitum Multistream does after a
  rejected TikTok key or an unreachable server. *All*, pending merge. Issue
  [#6157](https://github.com/obs-rust/obs-studio/issues/6157).
- Starting a RIST stream again after stopping it, or opening a second
  `rist://` Media Source, no longer can crash OBS: librist's log messages
  went through the first RIST session's freed memory. *All*, pending merge.
  Issue [#6514](https://github.com/obs-rust/obs-studio/issues/6514).
- A recording made with B-frames no longer loses the frames shown just
  before its last frame when it is stopped: the last frame used to follow a
  gap of up to one frame per B-frame. The replay buffer, Hybrid MP4/MOV, FLV,
  HLS, SRT/RIST and RTMP outputs stop the same way. *All*, pending merge.
  Issue [#6584](https://github.com/obs-rust/obs-studio/issues/6584),
  upstream
  [obsproject/obs-studio#14320](https://github.com/obsproject/obs-studio/issues/14320).
- Resuming a paused Custom Output (FFmpeg) recording whose audio codec uses
  8-bit, mono 16-bit or planar 16-bit samples no longer records a stretch of
  audio from the wrong place (with garbage read from past the audio buffer)
  at each resume; stereo float and multichannel formats no longer get a
  shuffled first block. *All*, pending merge. Issue
  [#6502](https://github.com/obs-rust/obs-studio/issues/6502).
- **Intel Quick Sync takes bitrates over 65535 kbps.** The settings allowed
  them, but the encoder got the value cut to 16 bits: 34464 instead of 100000
  kbps. It also was told 54.41 fps instead of 119.88. *Windows and Linux*,
  pending merge. Issue
  [#8301](https://github.com/obs-rust/obs-studio/issues/8301).
- Two outputs with the same Rescale Output size that start at the same
  moment (a stream and a recording started together, say) no longer leave
  one of them on a rescale mix that is freed when the other stops, which
  froze that output's video and could crash OBS. *All*, pending merge.
  Issue [#6508](https://github.com/obs-rust/obs-studio/issues/6508).
- Ending a running transition, by starting the next one or by moving the
  manual T-bar back to 0, no longer uses a scene or source that another
  thread (a second obs-websocket client, a script) removed at the same
  moment, which could crash OBS. *All*, pending merge. Issue
  [#6510](https://github.com/obs-rust/obs-studio/issues/6510).
- An output that a plugin, a script or the shutdown order releases while it
  waits to reconnect is now stopped first. Before, it was freed while its
  reconnect thread still waited, and that thread then restarted the freed
  output, which could crash OBS. *All*, pending merge. Issue
  [#6503](https://github.com/obs-rust/obs-studio/issues/6503).
- Stopping an output whose reconnect attempt is still running, after an
  attempt that failed at once (a stream server that refuses the
  connection), now waits for that attempt. Before, the failed attempt's
  thread let go of the next one, so the stop returned while it still ran
  on the output, and removing the output then could crash OBS. *All*,
  pending merge. Issue
  [#6503](https://github.com/obs-rust/obs-studio/issues/6503).
- An output started again just as it stops (a script, a plugin or a
  "stop" handler that restarts it), whose new start fails, now reports
  that failure. Before, the stop that was ending could reset the error code
  after the new start set it, so the failed start could look like a normal
  stop with no error shown. *All*, pending merge. Issue
  [#7086](https://github.com/obs-rust/obs-studio/issues/7086).
- **AMD encoder: recordings at 59.94, 29.97 and 23.976 fps keep their frames.**
  With B-frames, which are on by default for H.264 where the card has them, most
  packets got a wrong decode time, and the file lost these frames without an
  error. *Windows*, pending merge. Issue
  [#8164](https://github.com/obs-rust/obs-studio/issues/8164).
- Stopping two outputs that share GPU encoding at the same moment (a
  stream and a recording with hardware encoders, stopped together) no
  longer can crash OBS: the last one to stop freed the GPU encoding pool
  while the other one could still be about to wait on it. *All*, pending
  merge. Issue [#7093](https://github.com/obs-rust/obs-studio/issues/7093).
- An encoder error while an output is being stopped (a hardware encoder
  that fails just as you stop recording or streaming) no longer runs the
  output's stop twice at the same time. Before, both stops freed the same
  memory, which could crash OBS; now the second stop runs right after the
  first. *All*, pending merge. Issue
  [#6491](https://github.com/obs-rust/obs-studio/issues/6491).
- Removing an output (closing OBS, a plugin or script dropping its
  recording or stream) while that output is still being stopped on another
  thread, for example after an encoder error, now waits for the stop to
  finish. Before, OBS could free the output while the stop still used it,
  which could crash OBS, or wait forever for a stop that had already
  ended, so OBS did not close. *All*, pending merge. Issue
  [#6678](https://github.com/obs-rust/obs-studio/issues/6678).
- Force-stopping a stream or recording that has a stream delay, after it
  was stopped and started again within the delay (or when an encoder fails
  or the output is removed at that moment), now ends it. Before, the
  forced stop could be lost and the delayed output kept running. *All*,
  pending merge. Issue
  [#6682](https://github.com/obs-rust/obs-studio/issues/6682).
- Removing an output while a stop of it ends on another thread no longer
  frees the output just before that stop reads it one last time. Before,
  the stop let removal go ahead and then still checked whether a forced
  stop was waiting, which could crash OBS. *All*, pending merge. Issue
  [#7032](https://github.com/obs-rust/obs-studio/issues/7032).
- A plugin or script that asks about an encoder type with no ID (NULL),
  for its name, codec, type, caps, defaults or properties, or that
  registers an encoder type with no ID, no longer crashes OBS once any
  encoder is registered; the type is not found, as with an unknown ID. An
  encoder or output type a plugin registered with no ID no longer crashes
  the next lookup of an encoder or output type; it is never found. *All*,
  pending merge. Issue
  [#6661](https://github.com/obs-rust/obs-studio/issues/6661).
- The status bar's "Reconnecting in N seconds" and the "reconnect" signal
  show the delay of the attempt that is starting. When an attempt failed
  before its start returned, the attempt before it could report the next,
  longer delay instead. *All*, pending merge. Issue
  [#7014](https://github.com/obs-rust/obs-studio/issues/7014).
- An output that is stopped by force while it does not run, by a plugin or a
  script for example, no longer hangs OBS at its next start or its release.
  *All*, pending merge. Issue
  [#8298](https://github.com/obs-rust/obs-studio/issues/8298).
- NVENC HEVC and AV1 HDR (Rec. 2100 PQ or HLG) recordings and streams
  carry the right P3-D65 mastering display primaries. Before, the red,
  green and blue coordinates were each written into the next primary's
  slot, so a player reading the bitstream disagreed with the container.
  *Windows, Linux*, pending merge. Issue
  [#7393](https://github.com/obs-rust/obs-studio/issues/7393), upstream
  [obsproject/obs-studio#14354](https://github.com/obsproject/obs-studio/issues/14354).
- An RTMP stream whose encoder reports no header data stops with an encoding
  error that names the encoder. Before, OBS reconnected again and again without a
  reason. *All*, pending merge. Issue
  [#8033](https://github.com/obs-rust/obs-studio/issues/8033).
- An RTMP stream or FLV recording whose video encoder runs at a fraction of
  the OBS frame rate, as Enhanced Broadcasting can ask for, announces the
  encoder's frame rate in its metadata. Before, it announced the full OBS
  frame rate (60 for a 30 fps track). *All*, pending merge. PR
  [#7506](https://github.com/obs-rust/obs-studio/pull/7506), upstream
  [obsproject/obs-studio@2c85e92](https://github.com/obsproject/obs-studio/commit/2c85e9212).
- An RTMP stream with the new network code ("Enable new networking code")
  sizes its send buffer from the bitrate of every audio track. Before, it
  counted the first audio track six times and ignored the others, so the
  buffer was too big for one track and could be too small for several
  tracks of different bitrates. *All*, pending merge. Issue
  [#7538](https://github.com/obs-rust/obs-studio/issues/7538).
- Nimo TV and SHOWROOM streaming services synchronize their ingest cache
  accesses with a mutex and return caller-owned copies so concurrent
  refreshes, cache growth or plugin unload cannot leave callers reading
  freed memory, and Nimo TV no longer crashes if URL-escaping the stream
  key fails. *All*, pending merge. Issue
  [#7539](https://github.com/obs-rust/obs-studio/issues/7539).
- **A very short recording keeps its frames.** A recording that was stopped
  before the encoder had given out its first packet left no file, and no error:
  with SVT-AV1 anything under about 2.5 s at 30 fps, with x264 under about 1 s.
  Stopping now waits for these packets. *All*, pending merge. Issue
  [#8296](https://github.com/obs-rust/obs-studio/issues/8296).
- OBS no longer hangs or crashes on exit when a script or plugin keeps a
  reference to an active output, such as the replay buffer: outputs still
  running at exit stop while video and audio still run. *All*, pending
  merge. Issue [#7577](https://github.com/obs-rust/obs-studio/issues/7577).
- A plugin or host that calls `obs_shutdown()` from inside an output's stop
  (the output plugin's `stop`, or a "stop" signal handler) now gets an error
  in the log, and OBS keeps running. Before, the shutdown waited for that
  stop forever. *All*, pending merge. Issue
  [#7878](https://github.com/obs-rust/obs-studio/issues/7878).
- When a stream or recording failed (a dropped connection, a full disk) just
  as it was being stopped, or while a stop was forcing it to end, OBS could
  report a normal stop and show no error, or show "disconnected" for a stream
  the user stopped while it waited to reconnect. The reason of each stop is
  now kept in one place under a lock: an error is not replaced by the stop
  that comes after it. *All*, pending merge. Issue
  [#7884](https://github.com/obs-rust/obs-studio/issues/7884).
- A Hybrid MP4 or MOV recording could lose its last video frame or last
  audio packet, for example when it was stopped right after a keyframe. *All*,
  pending merge. Issue [#7883](https://github.com/obs-rust/obs-studio/issues/7883).
- A replay whose file could not be completed, for example because the disk was
  full, was reported as saved. *All*, pending merge. Issue
  [#7979](https://github.com/obs-rust/obs-studio/issues/7979).
- When a replay could not be saved, the status bar says so. Before, only the log
  did. The replay buffer keeps running. *All*, pending merge. Issue
  [#8015](https://github.com/obs-rust/obs-studio/issues/8015).
- **A recording that joins a running encoder starts at once with AV1 VA-API and
  OpenH264 too.** OBS asks these encoders for a keyframe now, instead of waiting
  for the next one. A profile with a rate control that the VA-API encoders do
  not know uses CBR; OBS crashed on it. *Linux* (OpenH264: *All*), pending merge.
  Issue [#8164](https://github.com/obs-rust/obs-studio/issues/8164).
- Recordings that put the index at the start of the file, through the custom
  muxer settings `movflags=faststart` (MP4, MOV), `cues_to_front=1` (MKV) or
  `flvflags=add_keyframe_index` (FLV), no longer lose or damage the end of
  the recording. Mostly short recordings were affected. *All*, pending merge.
  Issue [#7970](https://github.com/obs-rust/obs-studio/issues/7970).
- A Hybrid MP4 or MOV recording still opens when its H.264 or HEVC encoder
  reports no header data. Before, players refused the whole file, the sound
  included. The log names the encoder. *All*, pending merge. Issue
  [#8033](https://github.com/obs-rust/obs-studio/issues/8033).
- A recording that could not be completed at its end, for example because the
  disk was full, is reported as a recording error instead of as saved. A
  recording split into several files goes on with the next file. *All*, pending
  merge. Issue [#7971](https://github.com/obs-rust/obs-studio/issues/7971).
- An FLV recording with H.264 video no longer leaks the video header of its
  first track (about 60 bytes per recording). *All*, pending merge. Issue
  [#8039](https://github.com/obs-rust/obs-studio/issues/8039).
- In an FLV recording with several tracks, a video encoder that reports no
  header data no longer costs the other tracks their headers, without which they
  cannot be played. The log names the encoder. *All*, pending merge. Issue
  [#8033](https://github.com/obs-rust/obs-studio/issues/8033).
- A replay buffer save requested while the previous replay was still being
  prepared is no longer dropped when the earlier save starts. Requests are
  matched by their microsecond timestamp, not a sequence number, so two
  requests with the same timestamp can still coalesce; this is not a
  separate-save guarantee for every keypress. *All*, pending merge. Issue
  [#8046](https://github.com/obs-rust/obs-studio/issues/8046).
- **A recording of a second canvas has its own colors and frame rate.** The
  standard recording, the replay buffer and HLS wrote the color space, color
  range and frame rate of the main canvas into the file. If the second canvas
  uses other colors, a player that trusts the file showed them wrong. An encoder
  that takes only every second frame was marked with the full rate. An HDR
  stream of a second canvas over Enhanced RTMP sends its own HDR values too.
  *All*, pending merge. Issue
  [#8164](https://github.com/obs-rust/obs-studio/issues/8164).
- A chapter set just before a Hybrid MP4 or MOV recording stopped could be
  missing from the chapter list, and the chapter before it could end too
  early. This happened mostly when the encoder used B-frames.
  *All*, pending merge. Issue
  [#7887](https://github.com/obs-rust/obs-studio/issues/7887).
- **A moving region of interest no longer uses more and more memory with
  x264.** Each time a plugin changed the regions that get extra quality, the
  x264 encoder lost the map of the ones before: about 32 KB at 1080p, or 2 MB a
  second for a region that follows something at 60 fps. *All*, pending merge.
  Issue [#8164](https://github.com/obs-rust/obs-studio/issues/8164).
- A stream could go live without ever sending a packet: when a recording on the
  same encoder stopped while the stream was still connecting, the encoder was
  shut down and the stream did not start it again. *All*, pending merge.
  Issue [#8375](https://github.com/obs-rust/obs-studio/issues/8375).

### Sources and filters

- The color grade filter loads 1D .cube LUTs correctly, and a .cube file
  with a very large size no longer crashes OBS or writes out of bounds.
  *All*, 2026-10-10. Issue
  [#94](https://github.com/obs-rust/obs-studio/issues/94), PR
  [#113](https://github.com/obs-rust/obs-studio/pull/113).
- Text (FreeType 2) sources read UTF-16 text files correctly, without
  garbage characters, crashes or a stray byte-order mark. *All*, 2026-10-11.
  Issue [#95](https://github.com/obs-rust/obs-studio/issues/95), PR
  [#121](https://github.com/obs-rust/obs-studio/pull/121).
- A Media Source playing an RTSP camera that goes silent now times out after
  about 10 seconds and reconnects when the camera comes back. *All*,
  2026-10-11. Issue
  [#189](https://github.com/obs-rust/obs-studio/issues/189), PR
  [#193](https://github.com/obs-rust/obs-studio/pull/193), upstream
  [obsproject/obs-studio#12958](https://github.com/obsproject/obs-studio/issues/12958).
- A Text (FreeType 2) source whose text changes often no longer stops
  drawing new letters after a while. *All*, 2026-10-11. Issue
  [#195](https://github.com/obs-rust/obs-studio/issues/195), PR
  [#196](https://github.com/obs-rust/obs-studio/pull/196), upstream
  [obsproject/obs-studio#11819](https://github.com/obsproject/obs-studio/issues/11819).
- A Media Source that restarts when it becomes active no longer flashes its
  old last frame and shows its first frame at once. *All*, 2026-10-11.
  Issues [#249](https://github.com/obs-rust/obs-studio/issues/249),
  [#321](https://github.com/obs-rust/obs-studio/issues/321), PRs
  [#250](https://github.com/obs-rust/obs-studio/pull/250),
  [#322](https://github.com/obs-rust/obs-studio/pull/322), upstream
  [obsproject/obs-studio#4667](https://github.com/obsproject/obs-studio/issues/4667),
  [obsproject/obs-studio#10488](https://github.com/obsproject/obs-studio/issues/10488).
- A Text (FreeType 2) source that reads from a file shows the whole file,
  also when the file contains NUL bytes. *All*, 2026-10-12. Issue
  [#292](https://github.com/obs-rust/obs-studio/issues/292), PR
  [#293](https://github.com/obs-rust/obs-studio/pull/293), upstream
  [obsproject/obs-studio#7595](https://github.com/obsproject/obs-studio/issues/7595).
- A Media Source that plays once (Loop off), such as a GIF, now shows its
  last frames. *All*, 2026-10-12. Issue
  [#306](https://github.com/obs-rust/obs-studio/issues/306), PR
  [#307](https://github.com/obs-rust/obs-studio/pull/307), upstream
  [obsproject/obs-studio#10425](https://github.com/obsproject/obs-studio/issues/10425).
- Seeking in an audio file with embedded cover art continues from the new
  position instead of ending playback. *All*, 2026-10-12. Issue
  [#312](https://github.com/obs-rust/obs-studio/issues/312), PR
  [#313](https://github.com/obs-rust/obs-studio/pull/313), upstream
  [obsproject/obs-studio#11195](https://github.com/obsproject/obs-studio/issues/11195).
- Changing the audio track, subtitle track or network caching of a VLC Video
  Source takes effect every time. *All*, 2026-10-12. Issue
  [#314](https://github.com/obs-rust/obs-studio/issues/314), PR
  [#315](https://github.com/obs-rust/obs-studio/pull/315), upstream
  [obsproject/obs-studio#8346](https://github.com/obsproject/obs-studio/issues/8346).
- A VLC Video Source no longer shows subtitles while "Enable subtitles" is
  off, also when the file has a default subtitle track or a subtitle file
  beside it. *All*, 2026-11-18. Issue
  [#5102](https://github.com/obs-rust/obs-studio/issues/5102), PR
  [#5105](https://github.com/obs-rust/obs-studio/pull/5105), upstream
  [obsproject/obs-studio#14199](https://github.com/obsproject/obs-studio/issues/14199).
- Yadif 2x deinterlacing shows bottom-field-first video in the correct
  order. *All*, 2026-10-12. Issue
  [#316](https://github.com/obs-rust/obs-studio/issues/316), PR
  [#317](https://github.com/obs-rust/obs-studio/pull/317), upstream
  [obsproject/obs-studio#6061](https://github.com/obsproject/obs-studio/issues/6061).
- Scale filtering works on rotated scene items instead of aliasing or making
  them transparent. *All*, 2026-10-12. Issue
  [#371](https://github.com/obs-rust/obs-studio/issues/371), PR
  [#372](https://github.com/obs-rust/obs-studio/pull/372), upstream
  [obsproject/obs-studio#12625](https://github.com/obsproject/obs-studio/issues/12625).
- A Stinger transition plays its whole clip when the clip's header gives a
  short or no duration. *All*, 2026-10-12. Issue
  [#373](https://github.com/obs-rust/obs-studio/issues/373), PR
  [#374](https://github.com/obs-rust/obs-studio/pull/374), upstream
  [obsproject/obs-studio#9755](https://github.com/obsproject/obs-studio/issues/9755).
- A Stinger transition set to "Monitor Only" before 33.0 no longer plays
  into the stream and recordings after the upgrade: it loads with its
  monitoring restored and muted, the 33.0 form of monitor-only. A
  transition saved by 33.0 is unchanged. A new or edited Stinger can be
  set to Monitor Only again: "Monitor Only (mute output)" under "Audio
  Monitoring" keeps its clip in the monitor and out of the stream and
  recordings. *All*, pending merge. Issues
  [#2638](https://github.com/obs-rust/obs-studio/issues/2638),
  [#5391](https://github.com/obs-rust/obs-studio/issues/5391), upstream
  [obsproject/obs-studio@646836a](https://github.com/obsproject/obs-studio/commit/646836a3118ca961653c69da1ece902bc3dd9f92),
  [obsproject/obs-studio#14144](https://github.com/obsproject/obs-studio/issues/14144).
- Changing a Stinger's clip, track matte file or audio fade style while
  OBS runs (the properties dialog, obs-websocket) no longer writes the new
  clip source and mix callbacks under the audio thread and the child
  listings without a lock: the update publishes them whole under a mutex
  and each reader takes its own reference. *All*, pending merge. Issue
  [#7017](https://github.com/obs-rust/obs-studio/issues/7017).
- Double-rate deinterlacing (Yadif 2x, Linear 2x, Discard 2x) shows every
  field when the source field rate is not the canvas rate, so 50i on a 60
  fps canvas is no longer choppy. *All*, 2026-10-12. Issue
  [#394](https://github.com/obs-rust/obs-studio/issues/394), PR
  [#395](https://github.com/obs-rust/obs-studio/pull/395), upstream
  [obsproject/obs-studio#3402](https://github.com/obsproject/obs-studio/issues/3402).
- A FreeType 2 Text source set to "Read from file" shows a file that is
  created after the source is loaded, without a restart. *All*, 2026-10-12.
  Issue [#396](https://github.com/obs-rust/obs-studio/issues/396), PR
  [#397](https://github.com/obs-rust/obs-studio/pull/397), upstream
  [obsproject/obs-studio#3196](https://github.com/obsproject/obs-studio/issues/3196).
- A Media Source no longer leaks memory each time a read fails, for example
  on a network timeout or at the end of a file. *All*, 2026-10-13. Issue
  [#463](https://github.com/obs-rust/obs-studio/issues/463), PR
  [#466](https://github.com/obs-rust/obs-studio/pull/466).
- A Media Source seek (seek bar or obs-websocket SetMediaInputCursor) goes
  to the requested time, not to the keyframe before it. *All*, 2026-10-13.
  Issue [#478](https://github.com/obs-rust/obs-studio/issues/478), PR
  [#479](https://github.com/obs-rust/obs-studio/pull/479), upstream
  [obsproject/obs-websocket#1190](https://github.com/obsproject/obs-websocket/issues/1190).
- Play after Stop or after the end of the file starts a Media Source again
  from the beginning, from the hotkey or obs-websocket
  TriggerMediaInputAction. Stop and Play sent together no longer leave the
  playing source reported as Ended. *All*, 2026-10-13. Issues
  [#504](https://github.com/obs-rust/obs-studio/issues/504),
  [#7000](https://github.com/obs-rust/obs-studio/issues/7000), PRs
  [#505](https://github.com/obs-rust/obs-studio/pull/505),
  [#7004](https://github.com/obs-rust/obs-studio/pull/7004), upstream
  [obsproject/obs-websocket#1046](https://github.com/obsproject/obs-websocket/issues/1046).
- A Media Source follows a stream whose frame size or pixel format changes,
  and the picture no longer freezes or becomes garbled. *All*, 2026-10-13.
  Issue [#517](https://github.com/obs-rust/obs-studio/issues/517), PR
  [#518](https://github.com/obs-rust/obs-studio/pull/518), upstream
  [obsproject/obs-studio#5010](https://github.com/obsproject/obs-studio/issues/5010).
- An Image source reloads an image file that is replaced within the same
  second. *All*, 2026-10-13. Issues
  [#547](https://github.com/obs-rust/obs-studio/issues/547),
  [#564](https://github.com/obs-rust/obs-studio/issues/564), PRs
  [#548](https://github.com/obs-rust/obs-studio/pull/548),
  [#565](https://github.com/obs-rust/obs-studio/pull/565), upstream
  [obsproject/obs-studio#10700](https://github.com/obsproject/obs-studio/issues/10700).
- A cropped Media Source with show/hide transitions plays again when it is
  shown after it played to its end. *All*, 2026-10-13. Issue
  [#572](https://github.com/obs-rust/obs-studio/issues/572), PR
  [#573](https://github.com/obs-rust/obs-studio/pull/573), upstream
  [obsproject/obs-studio#10852](https://github.com/obsproject/obs-studio/issues/10852).
- A looped Media Source plays an .mp3 or a file that does not start at 0
  again without a gap of silence and a held picture. *All*, 2026-10-13.
  Issue [#576](https://github.com/obs-rust/obs-studio/issues/576), PR
  [#577](https://github.com/obs-rust/obs-studio/pull/577), upstream
  [obsproject/obs-studio#12028](https://github.com/obsproject/obs-studio/issues/12028).
- An Image Slide Show set to an aspect ratio such as 16:9 gets a real size
  instead of 0x0. *All*, 2026-10-13. Issue
  [#578](https://github.com/obs-rust/obs-studio/issues/578), PR
  [#579](https://github.com/obs-rust/obs-studio/pull/579), upstream
  [obsproject/obs-studio#11696](https://github.com/obsproject/obs-studio/issues/11696).
- Changing Antialiasing on a Text (FreeType 2) source that reads from a file
  no longer blanks its characters. *All*, 2026-10-14. Issues
  [#484](https://github.com/obs-rust/obs-studio/issues/484),
  [#686](https://github.com/obs-rust/obs-studio/issues/686), PR
  [#711](https://github.com/obs-rust/obs-studio/pull/711).
- A local Media Source that closes when inactive plays again when it is
  restarted at its end, instead of showing nothing. *All*, 2026-10-14. PR
  [#732](https://github.com/obs-rust/obs-studio/pull/732).
- Changing the settings of a Media Source no longer can crash OBS while the
  old file is still opening. *All*, 2026-10-14. PR
  [#733](https://github.com/obs-rust/obs-studio/pull/733).
- Undo and Redo in the Filters dialog step through each change correctly
  when two settings change within half a second. *All*, 2026-10-14. Issue
  [#765](https://github.com/obs-rust/obs-studio/issues/765), PR
  [#766](https://github.com/obs-rust/obs-studio/pull/766), upstream
  [obsproject/obs-studio#10628](https://github.com/obsproject/obs-studio/issues/10628).
- Seeking a paused local Media Source shows the new frame at once, also when
  it caches the file. *All*, 2026-10-15. PR
  [#731](https://github.com/obs-rust/obs-studio/pull/731).
- An emptied legacy slideshow clears and reports its end also in manual,
  paused and deactivated modes, without a deadlock. *All*, 2026-10-15. PR
  [#735](https://github.com/obs-rust/obs-studio/pull/735).
- Next on the last slide of an Image Slide Show in "Once" mode ends the
  slideshow instead of going back to the first slide. *All*, 2026-10-15.
  Issue [#792](https://github.com/obs-rust/obs-studio/issues/792), PR
  [#793](https://github.com/obs-rust/obs-studio/pull/793).
- The Scroll filter shows sources wider or taller than 16384 pixels, such as
  long text tickers; before, they disappeared. *All*, 2026-10-15. Issue
  [#797](https://github.com/obs-rust/obs-studio/issues/797), PR
  [#798](https://github.com/obs-rust/obs-studio/pull/798), upstream
  [obsproject/obs-studio#10034](https://github.com/obsproject/obs-studio/issues/10034).
- Image Source and Image Slide Show follow the EXIF orientation with FFmpeg
  8.1 and later, so portrait photos are no longer sideways. *All*,
  2026-10-15. Issue
  [#821](https://github.com/obs-rust/obs-studio/issues/821), PR
  [#822](https://github.com/obs-rust/obs-studio/pull/822), upstream
  [obsproject/obs-studio#5223](https://github.com/obsproject/obs-studio/issues/5223).
- When you close a VST plug-in window with its own close button, the filter
  shows Open Plug-in Interface again and you can reopen the editor. *All*,
  2026-10-16. Issue
  [#1105](https://github.com/obs-rust/obs-studio/issues/1105), PR
  [#1106](https://github.com/obs-rust/obs-studio/pull/1106), upstream
  [obsproject/obs-studio#13580](https://github.com/obsproject/obs-studio/issues/13580).
- OBS no longer crashes when you pick a file, font or color in Properties
  after the source refreshed its properties while the dialog was open.
  *All*, 2026-10-16. Issue
  [#1112](https://github.com/obs-rust/obs-studio/issues/1112), PR
  [#1113](https://github.com/obs-rust/obs-studio/pull/1113), upstream
  [obsproject/obs-studio#10423](https://github.com/obsproject/obs-studio/issues/10423).
- A Media Source playing a file whose timestamps do not start at 0, such as
  MPEG-TS, shows the correct time and seeks to the correct position. *All*,
  2026-10-16. Issue
  [#1122](https://github.com/obs-rust/obs-studio/issues/1122), PR
  [#1123](https://github.com/obs-rust/obs-studio/pull/1123).
- A Media Source playing a WebM with alpha from a URL shows the video, not
  only the audio. *All*, 2026-10-16. Issue
  [#1131](https://github.com/obs-rust/obs-studio/issues/1131), PR
  [#1132](https://github.com/obs-rust/obs-studio/pull/1132).
- A Color Correction filter at its default settings leaves a high-precision
  (16-bit) source such as macOS Screen Capture as it is; before, it turned
  saturated colours (reds, greens) black or transparent. 8-bit sources look
  the same as before. *All*, 2026-10-19. Issue
  [#1471](https://github.com/obs-rust/obs-studio/issues/1471), PR
  [#1472](https://github.com/obs-rust/obs-studio/pull/1472), upstream
  [obsproject/obs-studio#10403](https://github.com/obsproject/obs-studio/issues/10403).
- An Image source given a picture larger than the GPU's texture size limit
  fails at once, with a log line that gives the size and the limit, instead
  of using gigabytes of memory and freezing OBS for seconds. *All*,
  2026-10-19. Issue
  [#1473](https://github.com/obs-rust/obs-studio/issues/1473), PR
  [#1474](https://github.com/obs-rust/obs-studio/pull/1474), upstream
  [obsproject/obs-studio#3427](https://github.com/obsproject/obs-studio/issues/3427).
- HDR Tone Mapping (and any filter that reads the colour space of what is
  below it) works whatever the filter order: an audio filter such as Gain
  or Noise Suppression below it no longer makes an HDR source look SDR.
  *All*, 2026-10-19. Issue
  [#1492](https://github.com/obs-rust/obs-studio/issues/1492), PR
  [#1493](https://github.com/obs-rust/obs-studio/pull/1493), port of
  [obsproject/obs-studio#13761](https://github.com/obsproject/obs-studio/pull/13761).
- Stopping a VLC Video Source playlist just as a track ends no longer crashes
  OBS, and no longer lets the next item start playing after the Stop.
  *All*, 2026-10-21. Issue
  [#1677](https://github.com/obs-rust/obs-studio/issues/1677), PR
  [#1678](https://github.com/obs-rust/obs-studio/pull/1678).
- Double-rate deinterlacing (Yadif 2x, Linear 2x, Discard 2x) shows both
  fields of the first frame when a source starts, restarts or comes back
  after a pause, instead of skipping the second field or holding the frame
  too long (an unbuffered source still moves straight on when its next
  frame is already waiting). *All*, pending merge. Issue
  [#1965](https://github.com/obs-rust/obs-studio/issues/1965), PR
  [#1995](https://github.com/obs-rust/obs-studio/pull/1995).
- Double-rate deinterlacing (Yadif 2x, Linear 2x, Discard 2x) shows every
  frame of a buffered source after it falls behind and catches up, instead
  of sometimes skipping the fields of a later frame and showing the frame
  after it a frame early. *All*, pending merge. Issue
  [#2009](https://github.com/obs-rust/obs-studio/issues/2009), PR
  [#2048](https://github.com/obs-rust/obs-studio/pull/2048).
- A camera, capture card or media source whose deinterlace mode is not one
  OBS knows (from an edited or generated scene collection, a plugin or a
  script) is drawn with deinterlacing off, instead of drawing nothing, and
  its Deinterlacing menu shows Disable. *All*, pending merge. Issue
  [#2090](https://github.com/obs-rust/obs-studio/issues/2090).
- Turning on deinterlacing for a camera, capture card or media source (from
  the menu or obs-websocket's SetInputDeinterlaceMode) while its video
  changes size or format no longer can freeze OBS. *All*, pending merge.
  Issue [#6494](https://github.com/obs-rust/obs-studio/issues/6494).
- Removing or adding a filter (from the Filters window, a script or
  obs-websocket) while its source is being shown, hidden, activated or
  deactivated no longer can make OBS use a filter that was just freed, or
  skip one filter and notify another twice. *All*, pending merge. Issue
  [#6497](https://github.com/obs-rust/obs-studio/issues/6497).
- Removing a filter that is below another filter (from the Filters window,
  a script or obs-websocket) while the source is on screen no longer can
  crash OBS: the filter above keeps it alive until it has drawn it. *All*,
  pending merge. Issue
  [#7736](https://github.com/obs-rust/obs-studio/issues/7736).
- Removing a source's last filter while the source is on screen no longer
  can make OBS draw the removed filter once more, which could reach a freed
  filter. *All*, pending merge. Issue
  [#7746](https://github.com/obs-rust/obs-studio/issues/7746).
- Removing an audio source while its late audio makes OBS add audio
  buffering no longer can crash OBS: the audio thread keeps the source until
  it has logged its name. *All*, pending merge. Issue
  [#7708](https://github.com/obs-rust/obs-studio/issues/7708).

- Display Capture can follow the same monitor after a dock or output change
  during a session when its EDID manufacturer, product and serial identify
  exactly one connected display. *Windows*, pending hardware validation and merge.
  Issues [#2839](https://github.com/obs-rust/obs-studio/issues/2839),
  [#2224](https://github.com/obs-rust/obs-studio/issues/2224), PR
  [#2847](https://github.com/obs-rust/obs-studio/pull/2847).
- Screen Capture (XSHM) keeps capturing the monitor it was set to when
  another monitor is unplugged or plugged in: it saves the RandR monitor's
  name, not only its place in the list, and shows no other monitor when its
  own goes away. *Linux*, 2026-10-25. Issue
  [#2261](https://github.com/obs-rust/obs-studio/issues/2261), upstream
  [obsproject/obs-studio#5502](https://github.com/obsproject/obs-studio/issues/5502).
- On macOS, a first browser source created by obs-websocket (`CreateInput`)
  renders. Before, CEF started on obs-websocket's thread, and no browser
  source rendered for the rest of the session, also ones added in the UI
  later. If that first source arrives while OBS quits, after Qt's main loop
  has stopped, OBS leaves CEF uninitialized and quits, instead of hanging.
  *macOS*, 2026-10-25 (the quit part pending merge). Issues
  [#2387](https://github.com/obs-rust/obs-studio/issues/2387),
  [#2391](https://github.com/obs-rust/obs-studio/issues/2391), PRs
  [#2390](https://github.com/obs-rust/obs-studio/pull/2390),
  [obs-rust/obs-browser#10](https://github.com/obs-rust/obs-browser/pull/10),
  [obs-rust/obs-browser#11](https://github.com/obs-rust/obs-browser/pull/11).
- A frame of an animated GIF whose last LZW code ends on a byte boundary at
  the end of the frame's data no longer loses its last pixels (backport of
  libnsgif 2255b2f74). *All*, 2026-10-26. Issue
  [#2465](https://github.com/obs-rust/obs-studio/issues/2465), PR
  [#2468](https://github.com/obs-rust/obs-studio/pull/2468).
- Image sources report the memory their picture uses again, and an Image
  Slide Show saved before the slideshow rework keeps no more than about
  400 MiB of slides decoded: the slides past that are loaded only around
  the one on screen, and every slide is still shown in order. Newer
  slideshows are unchanged. *All*, pending merge. Issue
  [#2279](https://github.com/obs-rust/obs-studio/issues/2279), upstream
  [obsproject/obs-studio#14076](https://github.com/obsproject/obs-studio/issues/14076).
- In such a slideshow, Next and Previous report the new slide's index (the
  `current_index` procedure) only once its transition has started, not
  while a slide past the memory cap is still being decoded. *All*, pending
  merge. Issue [#3789](https://github.com/obs-rust/obs-studio/issues/3789).
- Shader effects that give an `int` or `bool` parameter a default value (in
  a plugin's shader filter or a custom `.effect` file) now draw with that
  default on Linux and macOS, instead of 0 or false with a "Size of shader
  param does not match" error in the log. *Linux, macOS*, 2026-10-27.
  Issue [#2548](https://github.com/obs-rust/obs-studio/issues/2548).
- **Effect int values past the int range.** An `int` default or an array
  size in a shader effect (a plugin's shader filter or a custom `.effect`
  file) past the `int` range now reads as the nearest `int` on every
  platform: `3000000000` gives 2147483647 instead of -1294967296 on Linux and
  macOS, and `-2147483648` gives -2147483648 instead of -2147483647 on
  Windows. The same holds for the `int` defaults of a plain shader, read by
  the shader parser, while a plain shader's array size past the range is now
  a parse error, as a size that is not a number is, instead of wrapping to
  another size. Values inside the range are unchanged.
  *All*, 2026-11-02. Issues
  [#3464](https://github.com/obs-rust/obs-studio/issues/3464) and
  [#3468](https://github.com/obs-rust/obs-studio/issues/3468).
- A frame read in parts, the way a Media Source scans an animated GIF, no
  longer makes the rest of the frame decode as a separate block when the read
  stops at the end of the frame's data: the next scan starts the frame again,
  so the frames after it decode instead of coming out corrupted. *All*,
  2026-10-27. Issue
  [#2515](https://github.com/obs-rust/obs-studio/issues/2515), PR
  [#2516](https://github.com/obs-rust/obs-studio/pull/2516).
- A plugin source that lists its child sources only as "all sources" (not
  as active ones) is now checked for loops: setting or starting a
  transition to it while it holds that transition, moving a scene item
  into a scene it holds, or adding it as an active child of a source it
  holds is refused, instead of being accepted and risking a hang. *All*,
  2026-10-29. Issue
  [#2942](https://github.com/obs-rust/obs-studio/issues/2942).
- Undoing a filter change on a source that has a filter from a plugin that
  isn't loaded no longer brings that filter back as a public source (one that
  takes a place among the source names, and is renamed if a source already
  has its name). A script or plugin can no longer put one filter on two
  sources at once, leave a source's filters locked for good by adding a
  filter that is being destroyed, or set off a reorder of a source's filters
  with a movement that doesn't exist. *All*, 2026-10-30. Issue
  [#2981](https://github.com/obs-rust/obs-studio/issues/2981).
- A shader effect (a plugin's shader filter or a custom `.effect` file)
  whose pass names a vertex or pixel function the file doesn't define now
  fails only that shader. The pass's other shader no longer leaves out the
  parameters the bad call named, so the log shows no extra
  undeclared-identifier errors pointing away from the typo, and loading the
  effect no longer leaks a little memory each time. *All*, 2026-11-04.
  Issue [#3625](https://github.com/obs-rust/obs-studio/issues/3625).
- Media Source status queries from the UI or scripts now synchronize with
  decoding when reporting playback time, frame count, stream availability
  and playback state. *All*, 2026-11-05. Issue
  [#3572](https://github.com/obs-rust/obs-studio/issues/3572), PR
  [#3643](https://github.com/obs-rust/obs-studio/pull/3643).
- A shader effect (a plugin's shader filter or a custom `.effect` file)
  whose vertex or pixel function takes two or more separately mapped
  parameters, such as `float4 pos : POSITION, float2 uv : TEXCOORD0`, now
  compiles. The generated `main()` used to run them together with no comma,
  so the shader failed with a syntax error in code the file doesn't
  contain. *All*, 2026-11-06. Issue
  [#3768](https://github.com/obs-rust/obs-studio/issues/3768).
- A browser runtime that never finishes starting no longer leaves OBS waiting
  forever at quit. A startup warning names the CEF version and explains why
  browser sources and docks are unavailable. A slow runtime can still recover.
  *Linux*, 2026-11-07. Issue
  [#3833](https://github.com/obs-rust/obs-studio/issues/3833).
- A new Image Slide Show plays the images of a folder in name order on Linux
  and macOS too (slide2 before slide10), instead of the filesystem's order.
  A Folder Order setting chooses Name (natural), Name (A-Z) or Filesystem
  order; slideshows saved before keep filesystem order. *All*, pending
  merge. Issue [#3451](https://github.com/obs-rust/obs-studio/issues/3451),
  upstream
  [obsproject/obs-studio#10382](https://github.com/obsproject/obs-studio/issues/10382).
- A Media Source whose file or stream fails to open no longer risks crashing
  OBS when its duration or frame count is asked for while it opens (the
  Properties timeline, a stinger transition, obs-websocket
  `GetMediaInputStatus`). *All*, pending merge. Issue
  [#6496](https://github.com/obs-rust/obs-studio/issues/6496).
- A playing Media Source no longer risks a crash when its duration or frame
  count is asked for while it reads an MPEG-TS or FLV stream that adds
  streams as it goes: the answer now comes from what the file reported when
  it opened. *All*, pending merge. Issue
  [#6702](https://github.com/obs-rust/obs-studio/issues/6702).
- Browser sources are no longer black on a Linux system without a GPU, for
  example a virtual machine. With a software renderer (llvmpipe), browser
  hardware acceleration is now off, and the log says so. *Linux*, pending
  merge. Issue
  [#7268](https://github.com/obs-rust/obs-studio/issues/7268), PR
  [obs-rust/obs-browser#23](https://github.com/obs-rust/obs-browser/pull/23).
- Browser sources no longer flicker or stay black on X11 with browser hardware
  acceleration on. The browser now submits each frame to the GPU before OBS
  reads it. When OBS renders on a GPU that cannot read the browser's pictures,
  the source is painted on the CPU instead, and the log says so. *Linux*,
  pending merge. Issue
  [#7208](https://github.com/obs-rust/obs-studio/issues/7208), PR
  [obs-rust/obs-browser#24](https://github.com/obs-rust/obs-browser/pull/24),
  [obs-rust/obs-browser#25](https://github.com/obs-rust/obs-browser/pull/25).
- Plugins that upload DXT-compressed textures (for example HAP video) show
  their image with the OpenGL renderer instead of black, including textures
  whose width or height is not a multiple of 4. *Linux, macOS*, pending
  merge. Issue
  [#7427](https://github.com/obs-rust/obs-studio/issues/7427), upstream
  [obsproject/obs-studio#14343](https://github.com/obsproject/obs-studio/issues/14343).
- Hardware decoding of a Media Source skips a frame that cannot be copied to
  memory instead of ending the stream, and tries software once when the
  hardware decoder fails to open. *All*, pending merge. Issue
  [#7779](https://github.com/obs-rust/obs-studio/issues/7779).
- With OpenGL, the SDR on HDR filter could be added, but did nothing and had
  no settings. *Linux, macOS*, pending merge. Issue
  [#7815](https://github.com/obs-rust/obs-studio/issues/7815).
- A Media Source no longer leaks a packet when a seek, or the loop back to
  the start, meets one that is only half decoded. *All*, pending merge.
  Issue [#7691](https://github.com/obs-rust/obs-studio/issues/7691).
- A plugin that set a shader's texture itself with `gs_shader_set_texture()`
  drew without that texture on Direct3D 11. Effects were not affected.
  *Windows*, pending merge. Issue
  [#8023](https://github.com/obs-rust/obs-studio/issues/8023).
- The editor of a VST3 effect that gives no size until its window exists,
  such as Yamaha's BasicFX, opens at a default size instead of not opening
  at all. *All*, pending merge. Issue
  [#8186](https://github.com/obs-rust/obs-studio/issues/8186).
- A Stinger or Media Source preloaded into memory whose file has an audio
  track with no sound in it plays to its end instead of crashing OBS there.
  *All*, pending merge. Issue
  [#8266](https://github.com/obs-rust/obs-studio/issues/8266).

### Scenes and UI

- On Wayland, the keypad's Home, End, arrow, Page Up, Page Down, Insert,
  Delete and 5 keys can be set as hotkeys with Num Lock off. Settings >
  Hotkeys stayed empty when you pressed one; each now counts as its twin in
  the main block (keypad 1 is End). *Linux (Wayland)*, pending merge. Issue
  [#8425](https://github.com/obs-rust/obs-studio/issues/8425), upstream
  [obsproject/obs-studio#9244](https://github.com/obsproject/obs-studio/issues/9244).
- Edit > Undo is no longer clickable when there is nothing to undo; it was
  enabled again after loading a scene collection or closing the Filters
  dialog, even with an empty history. *All*, 2026-10-24. Issue
  [#2222](https://github.com/obs-rust/obs-studio/issues/2222).
- Undo and Redo of a new source added from the Add Source dialog no longer
  leave copies behind: Redo brings back the same source, so Undo, Redo,
  Undo, Redo ends with one source instead of two. *All*, pending merge.
  Issue [#7651](https://github.com/obs-rust/obs-studio/issues/7651),
  upstream
  [obsproject/obs-studio#14377](https://github.com/obsproject/obs-studio/pull/14377).
- Theme metadata, theme string variables and effect annotation strings that
  contain escape characters no longer end with a stray closing quote. *All*,
  2026-10-09. Issue [#48](https://github.com/obs-rust/obs-studio/issues/48),
  PR [#54](https://github.com/obs-rust/obs-studio/pull/54).
- Hotkeys from saved files or plugins can no longer be bound to the left or
  right mouse button, so a normal click does not trigger a hotkey. *All*,
  2026-10-09. PR [#56](https://github.com/obs-rust/obs-studio/pull/56),
  upstream
  [obsproject/obs-studio#13403](https://github.com/obsproject/obs-studio/issues/13403).
- A source moved into or out of a hidden group now becomes active or
  inactive correctly, so it no longer plays audio while hidden or stays
  silent while visible. *All*, 2026-10-11. Issue
  [#241](https://github.com/obs-rust/obs-studio/issues/241), PR
  [#242](https://github.com/obs-rust/obs-studio/pull/242), upstream
  [obsproject/obs-studio#9961](https://github.com/obsproject/obs-studio/issues/9961).
- Moving one child of a group no longer moves the other children of the
  group across the canvas. *All*, 2026-10-11. Issue
  [#279](https://github.com/obs-rust/obs-studio/issues/279), PR
  [#280](https://github.com/obs-rust/obs-studio/pull/280), upstream
  [obsproject/obs-studio#9298](https://github.com/obsproject/obs-studio/issues/9298).
- Moving a scene into a group that the scene contains is refused instead of
  crashing OBS. *All*, 2026-10-12. Issue
  [#303](https://github.com/obs-rust/obs-studio/issues/303), PR
  [#304](https://github.com/obs-rust/obs-studio/pull/304), upstream
  [obsproject/obs-studio#10466](https://github.com/obsproject/obs-studio/issues/10466).
- Hiding a group now stops children that have show/hide transitions, so a
  hidden media source no longer plays. *All*, 2026-10-12. Issue
  [#324](https://github.com/obs-rust/obs-studio/issues/324), PR
  [#325](https://github.com/obs-rust/obs-studio/pull/325), upstream
  [obsproject/obs-studio#5551](https://github.com/obsproject/obs-studio/issues/5551).
- The Studio Mode Program view, a duplicated scene and an ungrouped item now
  draw scene items at the correct size. *All*, 2026-10-12. Issue
  [#345](https://github.com/obs-rust/obs-studio/issues/345), PR
  [#346](https://github.com/obs-rust/obs-studio/pull/346), upstream
  [obsproject/obs-studio#12171](https://github.com/obsproject/obs-studio/issues/12171).
- In Studio Mode, the Program view follows the window to a screen with
  another pixel ratio (for example from a Retina display to an external
  display) and keeps its size and position, instead of keeping the old
  layout until the window is resized. Projectors and other previews follow
  too. *All* (seen on macOS), 2026-11-08. Issue
  [#4010](https://github.com/obs-rust/obs-studio/issues/4010), PR
  [#4052](https://github.com/obs-rust/obs-studio/pull/4052).
- On X11 with a second keyboard layout, hotkeys on keys like [ and ] use the
  correct key instead of a number key. *Linux*, 2026-10-12. Issue
  [#349](https://github.com/obs-rust/obs-studio/issues/349), PR
  [#350](https://github.com/obs-rust/obs-studio/pull/350), upstream
  [obsproject/obs-studio#12941](https://github.com/obsproject/obs-studio/issues/12941).
- In Studio Mode, hiding a source that is only in the Preview now hides it,
  so "Shutdown source when not visible" works. *All*, 2026-10-12. Issue
  [#357](https://github.com/obs-rust/obs-studio/issues/357), PR
  [#358](https://github.com/obs-rust/obs-studio/pull/358), upstream
  [obsproject/obs-studio#4120](https://github.com/obsproject/obs-studio/issues/4120).
- Copy Transform and Paste Transform work with items inside groups and use
  canvas positions. *All*, 2026-10-12. Issue
  [#361](https://github.com/obs-rust/obs-studio/issues/361), PR
  [#362](https://github.com/obs-rust/obs-studio/pull/362), upstream
  [obsproject/obs-studio#5478](https://github.com/obsproject/obs-studio/issues/5478).
- Paste Filters pastes into every selected source, not only one. *All*,
  2026-10-12. Issue
  [#365](https://github.com/obs-rust/obs-studio/issues/365), PR
  [#366](https://github.com/obs-rust/obs-studio/pull/366), upstream
  [obsproject/obs-studio#4290](https://github.com/obsproject/obs-studio/issues/4290).
- The time in the media controls follows the media time, also on long files.
  *All*, 2026-10-12. Issue
  [#381](https://github.com/obs-rust/obs-studio/issues/381), PR
  [#382](https://github.com/obs-rust/obs-studio/pull/382), upstream
  [obsproject/obs-studio#11183](https://github.com/obsproject/obs-studio/issues/11183).
- A source added to an empty group with a bounding box keeps a valid
  transform and is drawn in the group's box. *All*, 2026-10-12. Issue
  [#387](https://github.com/obs-rust/obs-studio/issues/387), PR
  [#388](https://github.com/obs-rust/obs-studio/pull/388), upstream
  [obsproject/obs-studio#4245](https://github.com/obsproject/obs-studio/issues/4245).
- A fresh profile no longer logs a false "Failed to rename basic scene
  collection file" error. *All*, 2026-10-13. Issue
  [#155](https://github.com/obs-rust/obs-studio/issues/155), PR
  [#419](https://github.com/obs-rust/obs-studio/pull/419).
- The Decklink Captions and Decklink Output tools show their real menu and
  button text instead of raw text keys. *All*, 2026-10-13. Issue
  [#157](https://github.com/obs-rust/obs-studio/issues/157), PR
  [#421](https://github.com/obs-rust/obs-studio/pull/421).
- A normal shutdown no longer logs the warning "Tried to call
  obs_frontend_remove_event_callback with no callbacks!". *All*, 2026-10-13.
  Issue [#156](https://github.com/obs-rust/obs-studio/issues/156), PR
  [#425](https://github.com/obs-rust/obs-studio/pull/425).
- Turning Studio Mode off no longer sends scene-changed events for scenes
  that did not go live, so obs-websocket clients and Advanced Scene Switcher
  see no false CurrentProgramSceneChanged. *All*, 2026-10-13. PR
  [#481](https://github.com/obs-rust/obs-studio/pull/481), upstream
  [obsproject/obs-websocket#1150](https://github.com/obsproject/obs-websocket/issues/1150).
- Switching scenes quickly when a scene has a transition override no longer
  locks the program output on one scene. *All*, 2026-10-13. Issue
  [#555](https://github.com/obs-rust/obs-studio/issues/555), PR
  [#556](https://github.com/obs-rust/obs-studio/pull/556), upstream
  [obsproject/obs-studio#11914](https://github.com/obsproject/obs-studio/issues/11914).
- In Studio Mode, a preview scene set while a transition runs stays in the
  preview and is not replaced by the old program scene. *All*, 2026-10-13.
  Issue [#560](https://github.com/obs-rust/obs-studio/issues/560), PR
  [#561](https://github.com/obs-rust/obs-studio/pull/561), upstream
  [obsproject/obs-websocket#1320](https://github.com/obsproject/obs-websocket/issues/1320).
- In Studio Mode, a program switch that is refused because a transition is
  still running no longer becomes the current program scene: the frontend
  API and obs-websocket keep naming the scene on the program, and turning
  Studio Mode off no longer cuts to the refused scene. *All*, 2026-11-18.
  Issue [#5017](https://github.com/obs-rust/obs-studio/issues/5017), PR
  [#5020](https://github.com/obs-rust/obs-studio/pull/5020), upstream
  [obsproject/obs-studio#14217](https://github.com/obsproject/obs-studio/issues/14217).
- On the Advanced Streaming tab, the Rescale Output resolution is greyed out
  when Rescale Output is Disabled. *All*, 2026-10-13. Issue
  [#585](https://github.com/obs-rust/obs-studio/issues/585), PR
  [#586](https://github.com/obs-rust/obs-studio/pull/586), upstream
  [obsproject/obs-studio#11908](https://github.com/obsproject/obs-studio/issues/11908).
- Profile and scene collection names that contain '&' show correctly in the
  menus. *All*, 2026-10-13. Issue
  [#587](https://github.com/obs-rust/obs-studio/issues/587), PR
  [#588](https://github.com/obs-rust/obs-studio/pull/588), upstream
  [obsproject/obs-studio#12853](https://github.com/obsproject/obs-studio/issues/12853).
- The selected built-in transition stays selected when you change the UI
  language. *All*, 2026-10-13. Issue
  [#590](https://github.com/obs-rust/obs-studio/issues/590), PR
  [#591](https://github.com/obs-rust/obs-studio/pull/591), upstream
  [obsproject/obs-studio#11844](https://github.com/obsproject/obs-studio/issues/11844).
- The Add Source dialog lists existing sources of a type by name again.
  *All*, 2026-10-13. Issue
  [#604](https://github.com/obs-rust/obs-studio/issues/604), PR
  [#605](https://github.com/obs-rust/obs-studio/pull/605), upstream
  [obsproject/obs-studio#13947](https://github.com/obsproject/obs-studio/issues/13947).
- In Settings > Stream, "Show all..." in the Service list no longer enables
  Apply or causes a false unsaved-changes prompt. *All*, 2026-10-13. Issue
  [#608](https://github.com/obs-rust/obs-studio/issues/608), PR
  [#609](https://github.com/obs-rust/obs-studio/pull/609), upstream
  [obsproject/obs-studio#9860](https://github.com/obsproject/obs-studio/issues/9860).
- OBS finishes starting before it shows its tray icon. macOS once never
  answered that request, and OBS then hung before its window appeared. A tray
  icon that is turned off no longer appears for a moment at startup. *All*,
  pending merge. Issue
  [#3241](https://github.com/obs-rust/obs-studio/issues/3241).
- Show Transition and Hide Transition from the Sources context menu apply to
  all selected sources, not only one. *All*, 2026-10-14. Issue
  [#757](https://github.com/obs-rust/obs-studio/issues/757), PR
  [#758](https://github.com/obs-rust/obs-studio/pull/758), upstream
  [obsproject/obs-studio#10448](https://github.com/obsproject/obs-studio/issues/10448).
- **Long source names end in an ellipsis.** A name that is too long for the Sources list was cut in the middle of a letter. *All platforms*, pending merge. Issue [#7798](https://github.com/obs-rust/obs-studio/issues/7798).
- The Replay Buffer memory estimate in Settings > Output goes back to the
  normal colour when it is under the limit again. *All*, 2026-10-14. Issue
  [#759](https://github.com/obs-rust/obs-studio/issues/759), PR
  [#760](https://github.com/obs-rust/obs-studio/pull/760), upstream
  [obsproject/obs-studio#13171](https://github.com/obsproject/obs-studio/issues/13171).
- A Settings > Hotkeys field records Alt+C and Alt+O; before, these keys
  pressed Cancel or OK on KDE and GNOME. *Linux*, 2026-10-14. Issue
  [#763](https://github.com/obs-rust/obs-studio/issues/763), PR
  [#764](https://github.com/obs-rust/obs-studio/pull/764), upstream
  [obsproject/obs-studio#13385](https://github.com/obsproject/obs-studio/issues/13385).
- In Studio Mode with "Duplicate Sources", editing a source inside a group
  in Preview no longer changes Program before the transition. *All*,
  2026-10-15. Issue
  [#823](https://github.com/obs-rust/obs-studio/issues/823), PR
  [#824](https://github.com/obs-rust/obs-studio/pull/824), upstream
  [obsproject/obs-studio#4309](https://github.com/obsproject/obs-studio/issues/4309),
  [obsproject/obs-studio#6977](https://github.com/obsproject/obs-studio/issues/6977).
- Safe Mode and --only-bundled-plugins no longer show the Plugin Errors
  dialog, and removing a Missing plugin in the Plugin Manager removes the
  correct plugin. *All*, 2026-10-16. Issue
  [#1079](https://github.com/obs-rust/obs-studio/issues/1079), PR
  [#1080](https://github.com/obs-rust/obs-studio/pull/1080), upstream
  [obsproject/obs-studio#13948](https://github.com/obsproject/obs-studio/issues/13948),
  [obsproject/obs-studio#14005](https://github.com/obsproject/obs-studio/issues/14005).
- Shift+Tab out of a hotkey field in Settings > Hotkeys only moves the focus
  and no longer binds Shift to that action. *All*, 2026-10-16. Issue
  [#1114](https://github.com/obs-rust/obs-studio/issues/1114), PR
  [#1115](https://github.com/obs-rust/obs-studio/pull/1115), upstream
  [obsproject/obs-studio#12475](https://github.com/obsproject/obs-studio/issues/12475).
- In a tall Settings window, the audio track buttons on the Output page stay
  next to their Audio Track label. *All*, 2026-10-17. Issue
  [#1135](https://github.com/obs-rust/obs-studio/issues/1135), PR
  [#1136](https://github.com/obs-rust/obs-studio/pull/1136), upstream
  [obsproject/obs-studio#13286](https://github.com/obsproject/obs-studio/issues/13286).
- Screenshot (Source) of a 10-bit or 12-bit source saves the colors that OBS
  shows, not a much darker picture. *Linux, macOS*, 2026-10-17. Issue
  [#1143](https://github.com/obs-rust/obs-studio/issues/1143), PR
  [#1144](https://github.com/obs-rust/obs-studio/pull/1144), upstream
  [obsproject/obs-studio#13209](https://github.com/obsproject/obs-studio/issues/13209).
- Recording to a network or NAS path that stops responding no longer
  freezes the window every second: the free-space check while recording and
  in the Stats window runs off the UI thread. *All*, 2026-10-17. Issue
  [#1282](https://github.com/obs-rust/obs-studio/issues/1282), PR
  [#1336](https://github.com/obs-rust/obs-studio/pull/1336).
- Quitting OBS while recording no longer freezes the window while the
  recording finishes: OBS waits for the recording's stop signal with the
  event loop running (still up to 5 s, then a forced stop) instead of
  sleeping on the UI thread. *All*, 2026-10-17. Issue
  [#1283](https://github.com/obs-rust/obs-studio/issues/1283), PR
  [#1342](https://github.com/obs-rust/obs-studio/pull/1342).
- Recording shutdown waits until the output actually reports inactive,
  including the interval after its deactivate signal; a signal alone no
  longer permits premature shutdown. The UI keeps processing events within
  the existing timeout. *All*, 2026-10-18. Issue
  [#1391](https://github.com/obs-rust/obs-studio/issues/1391).
- Output deactivation publishes the inactive state before notifying signal
  consumers, preventing a shutdown observer from seeing an active output
  after deactivation. *All*, 2026-10-21. PR
  [#1643](https://github.com/obs-rust/obs-studio/pull/1643).
- Exit in the tray menu quits OBS when it was started with
  `--minimize-to-tray` and its window was never shown; before, nothing
  happened. *Linux (Wayland)*, 2026-10-18. Issue
  [#1400](https://github.com/obs-rust/obs-studio/issues/1400), upstream
  [obsproject/obs-studio#13494](https://github.com/obsproject/obs-studio/issues/13494).
- A source set to Darken blending leaves the background where it is
  transparent; before, it drew black there and cut a hole in the scene's
  alpha. *All*, 2026-10-18. Issue
  [#1404](https://github.com/obs-rust/obs-studio/issues/1404), upstream
  [obsproject/obs-studio#6591](https://github.com/obsproject/obs-studio/issues/6591).
- The Text (FreeType 2) source uses the font face that was picked when it
  is not the first face of its file: Bold and other styles of variable
  fonts, and the language faces of font collections such as Noto Sans CJK.
  Before, these rendered as the file's first face. *Linux*, 2026-10-18.
  Issue [#1409](https://github.com/obs-rust/obs-studio/issues/1409),
  upstream [obsproject/obs-studio#11819](https://github.com/obsproject/obs-studio/issues/11819).
- Help > Crash Reports > Upload Last Crash Report with no crash log to
  upload shows "No file to upload found or file was empty." Before, the
  dialog stayed at "Uploading..." for good. *Windows, macOS*, 2026-10-19.
  Issue [#1482](https://github.com/obs-rust/obs-studio/issues/1482), PR
  [#1483](https://github.com/obs-rust/obs-studio/pull/1483), upstream
  [obsproject/obs-studio#13401](https://github.com/obsproject/obs-studio/issues/13401),
  port of
  [obsproject/obs-studio#13414](https://github.com/obsproject/obs-studio/pull/13414).
- A plugin that reads or releases the Studio Mode T-Bar while Studio Mode is
  off (at startup, for example) no longer crashes OBS: the T-Bar reads as 0
  and a release does nothing. *All*, 2026-10-19. Issue
  [#1478](https://github.com/obs-rust/obs-studio/issues/1478), PR
  [#1479](https://github.com/obs-rust/obs-studio/pull/1479), port of
  [obsproject/obs-studio#13128](https://github.com/obsproject/obs-studio/pull/13128).
- Studio Mode with "Duplicate Scene" no longer logs "Attempted to add Scene
  without specifying a canvas!" on every transition, and a plugin's private
  copy of a scene on a second canvas (a vertical canvas, for example) is
  sized for that canvas instead of the main one. *All*, 2026-10-19. Issue
  [#1480](https://github.com/obs-rust/obs-studio/issues/1480), PR
  [#1481](https://github.com/obs-rust/obs-studio/pull/1481), port of
  [obsproject/obs-studio#12824](https://github.com/obsproject/obs-studio/pull/12824).
- Hotkey entries that bind nothing (no key and no modifier, saved as
  `{"key":"OBS_KEY_NONE"}`) are dropped when a profile or scene collection
  loads, so they are no longer saved back; such files still load as before.
  A load that clears a hotkey's bindings now tells Settings > Hotkeys and
  the Wayland global shortcuts. *All*, 2026-10-21. Issue
  [#1648](https://github.com/obs-rust/obs-studio/issues/1648), PR
  [#1649](https://github.com/obs-rust/obs-studio/pull/1649).
- On Linux, Settings > Hotkeys shows the arrow keys (Left, Right, Up, Down)
  in the chosen language; before, they were always in English. On every
  platform, a locale file or plugin with an empty numpad or mouse button
  name template no longer crashes OBS at startup; those keys keep their
  English names. *All*, 2026-10-21. Issue
  [#1656](https://github.com/obs-rust/obs-studio/issues/1656), PR
  [#1673](https://github.com/obs-rust/obs-studio/pull/1673).
- A scene collection with a negative scene item crop (edited by hand or
  written by another tool) loads with that crop at 0, as the Edit
  Transform dialog and obs-websocket set it; before, the item was drawn
  2 pixels wide or high. A crop past the integer range, the crop of a
  nested scene that grows far, and the size of a group whose sources are
  very far apart now get the nearest value in range instead of a wrong
  one. *All*, 2026-10-22. Issue
  [#1839](https://github.com/obs-rust/obs-studio/issues/1839), PR
  [#1840](https://github.com/obs-rust/obs-studio/pull/1840).
- A scene collection whose transition has an unknown scale type (edited by
  hand or written by another tool) loads with the default, which only
  scales sources down to fit; before, the transition drew its scenes with
  an undefined scale. *All*, pending merge. Issue
  [#2064](https://github.com/obs-rust/obs-studio/issues/2064), PR
  [#2080](https://github.com/obs-rust/obs-studio/pull/2080).

- The docks keep the sizes you gave them. OBS saves the width of each dock
  in its row and the depth of each dock area (`BasicWindow/DockSizes`, next
  to the layout in `BasicWindow/DockState`). Only you change them: drag a
  separator, or move, float, hide, show or tab a dock. A window change does
  not change them: when the window narrows, a tiling window manager (for
  example Hyprland) retiles it, or a floated dock takes half the tile, the
  docks keep their shares of the row, and the Scenes/Sources column keeps its
  width while the preview has room. A quit from a small window saves the
  layout you set, not the squeezed one. A start with no saved sizes (the
  first start after the update, a layout from upstream OBS, Reset Docks, a
  Twitch, Restream or YouTube layout) shows the saved layout again at each
  window change until the window shows it in full or you change a dock.
  Upstream OBS reads the same `DockState`. *All*, pending merge. Issues
  [#2225](https://github.com/obs-rust/obs-studio/issues/2225),
  [#3740](https://github.com/obs-rust/obs-studio/issues/3740),
  [#5230](https://github.com/obs-rust/obs-studio/issues/5230), PRs
  [#2727](https://github.com/obs-rust/obs-studio/pull/2727),
  [#2731](https://github.com/obs-rust/obs-studio/pull/2731),
  [#2743](https://github.com/obs-rust/obs-studio/pull/2743),
  [#3796](https://github.com/obs-rust/obs-studio/pull/3796),
  [#4841](https://github.com/obs-rust/obs-studio/pull/4841),
  [#5245](https://github.com/obs-rust/obs-studio/pull/5245),
  [#5362](https://github.com/obs-rust/obs-studio/pull/5362),
  [#5411](https://github.com/obs-rust/obs-studio/pull/5411).
- Docks that share a tab group keep their sizes too. A click on a tab
  resized the docks beside it after a separator had been dragged, and a
  dock area with a tab group stayed small after the window had been narrow,
  for example in a tiling window manager. *All*, pending merge. Issue
  [#7665](https://github.com/obs-rust/obs-studio/issues/7665).

- A layout saved before the dock sizes existed (a `BasicWindow/DockState`
  with no `BasicWindow/DockSizes` next to it) that hides every dock is what
  OBS wrote while it was still starting, not a layout you chose: OBS now
  shows the default docks instead of restoring a window with no docks at
  all. A layout you made that hides every dock keeps a `DockSizes` record
  and is left alone. The same guard stops OBS from saving its startup
  layout before it has restored the docks. Issue
  [#5230](https://github.com/obs-rust/obs-studio/issues/5230), PR
  [#6075](https://github.com/obs-rust/obs-studio/pull/6075).

- Importing a profile from a folder path that ends in a slash (as the
  macOS folder dialog returns it) creates the profile in a folder of its
  own; before, its files were copied into the profiles folder itself and no
  profile showed up. *All*, pending merge. Issue
  [#2295](https://github.com/obs-rust/obs-studio/issues/2295), upstream
  [obsproject/obs-studio#13862](https://github.com/obsproject/obs-studio/issues/13862).
- On Linux, Settings > Hotkeys names the Volume Up and Volume Down keys
  correctly; before, each showed and saved as the other, so a profile moved
  from Windows, or a binding from a script or plugin, fired on the other
  key. Existing hotkeys keep firing on the key they were set with.
  *Linux*, 2026-10-27. Issue
  [#2635](https://github.com/obs-rust/obs-studio/issues/2635).

- A flipped item without a bounding box is now placed where x86-64 puts it on
  arm64 too: the negative scaled size no longer saturates to zero, which
  offset the item by half or all of its size on Apple Silicon and arm64
  Linux. *Linux, macOS*, pending merge. Issue
  [#2637](https://github.com/obs-rust/obs-studio/issues/2637), PRs
  [#2654](https://github.com/obs-rust/obs-studio/pull/2654).
- On macOS, a hotkey bound to a mouse button follows that button: Mouse 1
  is the left button, Mouse 2 the right, and so on. Before, OBS tested an
  unrelated bit of the pressed buttons, so the hotkey's state was arbitrary.
  *macOS*, 2026-10-29. Issue
  [#2914](https://github.com/obs-rust/obs-studio/issues/2914).
- On X11, a mouse-button hotkey also follows a raw button event that
  carries X's send-event mark, and no longer takes three unrelated kinds of
  X event for a mouse button. A mouse button numbered 0
  is logged as unsupported instead of being stored outside OBS's button
  table, and a script or plugin asking the name of a value that isn't a key
  gets no name instead of a read past the key table. *Linux, FreeBSD*,
  2026-10-30. Issue
  [#3098](https://github.com/obs-rust/obs-studio/issues/3098).
- Duplicating a scene that holds a group no longer names the group's copy
  `__unnamed0000`, `__unnamed0001`, ...: the copy of group "G" is "G 2".
  *All*, 2026-11-18. Issue
  [#4991](https://github.com/obs-rust/obs-studio/issues/4991), upstream
  [obsproject/obs-studio#14145](https://github.com/obsproject/obs-studio/issues/14145).
- Cmd+Q, logoff and shutdown quit OBS when a main dock (Scenes, Sources,
  Audio Mixer, Scene Transitions, Controls) floats; before, the quit could
  be cancelled, and OBS then stayed open for the rest of the session, also
  for File → Exit. *All*, 2026-11-21. Issue
  [#5406](https://github.com/obs-rust/obs-studio/issues/5406), PR
  [#5410](https://github.com/obs-rust/obs-studio/pull/5410).
- On macOS a floating dock (for example Scenes or Stats on a second display)
  stays visible while another app is in front; before, it disappeared until
  OBS was active again. *macOS*, 2026-11-21. Issue
  [#5409](https://github.com/obs-rust/obs-studio/issues/5409), PR
  [#5412](https://github.com/obs-rust/obs-studio/pull/5412).
- After a floating dock is moved, the main window still lays out its docks:
  they follow a resize, and a dock that is docked again goes back to its
  place. Before, on macOS, the docks stayed as they were, and a docked dock
  kept its floating position outside the window until Reset Docks. *macOS*,
  2026-11-21. Issue
  [#5416](https://github.com/obs-rust/obs-studio/issues/5416).
- Closing the window of a floating main dock (Scenes, Sources, Audio Mixer,
  Scene Transitions, Controls) puts the dock back into the main window; before,
  the dock stayed open and OBS showed "You just closed a dockable window". The
  close key (Cmd+W on macOS, Ctrl+W or Ctrl+F4 elsewhere) closes the focused
  floating dock: a main dock goes back, other docks hide. In the main window
  the key does nothing. *All*, 2026-11-22. Issue
  [#5408](https://github.com/obs-rust/obs-studio/issues/5408).
- The dock layout of a logged-in service (Twitch, YouTube, Restream) keeps the
  sizes you gave its docks: OBS saves them with the layout
  (`<service>/DockSizes`, a new key that upstream OBS ignores). Before, each
  login started that layout without its dock sizes. *All*, 2026-11-22. Issue
  [#5455](https://github.com/obs-rust/obs-studio/issues/5455).
- The Plugin Manager lists the sources, outputs, encoders and services that a
  plugin registers after all plugins have loaded (in `obs_module_post_load`)
  under that plugin. Before, they belonged to no plugin. *All*, 2026-11-28.
  Issue [#5879](https://github.com/obs-rust/obs-studio/issues/5879).
- Duplicating a scene gives each copied source the original's name, made
  unique (`Mic` becomes `Mic 2`), instead of `__unnamedNNNN`. *All*,
  2026-12-03. Issue
  [#6115](https://github.com/obs-rust/obs-studio/issues/6115), upstream
  [obsproject/obs-studio#14149](https://github.com/obsproject/obs-studio/issues/14149).
- A saved fullscreen projector draws after OBS restarts, including on a large
  monitor; before, the display was created before it was ready and could stay
  blank. *All*, 2026-12-05. Issue
  [#6179](https://github.com/obs-rust/obs-studio/issues/6179), upstream
  [obsproject/obs-studio#14045](https://github.com/obsproject/obs-studio/issues/14045).
- Changing a source's Show or Hide transition while the scene is on screen
  no longer frees the old transition while it is being drawn, which could
  crash OBS. *All*, pending merge. Issue
  [#6509](https://github.com/obs-rust/obs-studio/issues/6509).
- Changing or clearing a source's Show or Hide transition while its scene is
  playing audio no longer frees the old transition while the audio mix is
  still using it, which could crash OBS. *All*, pending merge. Issue
  [#7772](https://github.com/obs-rust/obs-studio/issues/7772).
- Removing a source while its scene is on screen and playing audio no longer
  frees the scene item while the audio mix is still reading it, which could
  crash OBS. *All*, pending merge. Issue
  [#7764](https://github.com/obs-rust/obs-studio/issues/7764).
- In a window that is smaller than its minimum size, which a tiling window
  manager can cause, the docks no longer cover each other and the status bar.
  What does not fit is cut off at the right and the bottom. *All*, pending
  merge. Issue [#7799](https://github.com/obs-rust/obs-studio/issues/7799).
- Pressing F2 in a source's Filters window while its filter list is empty no
  longer crashes OBS. *All*, pending merge. Issue
  [#7893](https://github.com/obs-rust/obs-studio/issues/7893)
  (obsproject/obs-studio#14379).
- In the Add Source dialog, hovering a source or scene shows its whole name,
  so sources whose names start the same can be told apart; the name under
  the thumbnail is cut off. Screen readers get the new name after a rename.
  *All*, pending merge. Issue
  [#8209](https://github.com/obs-rust/obs-studio/issues/8209)
  (obsproject/obs-studio#14391).
- A spin box no longer cuts off its own text when its window is made small:
  at the main window's minimum size, Scene Transitions showed `300 r`
  instead of `300 ms`. A spin box is now never narrower than Qt's own
  minimum for it, so the main window's minimum width goes from 719 to
  765 px at the default density, and a narrower saved window opens at
  765 px. *All*, pending merge. Issue
  [#7798](https://github.com/obs-rust/obs-studio/issues/7798).
- The tabs of two docks in one tab group both fit in a narrow dock. Before,
  the second name was cut off and Qt added scroll arrows. *All platforms*,
  pending merge. Issue
  [#7798](https://github.com/obs-rust/obs-studio/issues/7798).

### Scripting

- **Scene collections no longer run scripts from network shares.** Loading a
  scene collection that names a script on a network path
  (`\\server\share\x.lua`, `//server/...`, `\\?\UNC\...`) skips that script
  and logs why; copy it to this computer and add it in Tools > Scripts.
  Scripts on this computer load as before. *All*, pending merge. Issue
  [#6488](https://github.com/obs-rust/obs-studio/issues/6488).

- A source type a Lua script registers is named after the script in the source
  profiler's late line and plugin totals, instead of after `frontend-tools`.
  *All*, 2026-11-30. Issue
  [#5906](https://github.com/obs-rust/obs-studio/issues/5906).

- A busy Lua source no longer makes the graphics thread poll its locks. OBS
  uses cached dimensions or skips that source's render call until the lock is
  available, allowing the rest of the frame to proceed. All; pending merge.
  Issue [#1275](https://github.com/obs-rust/obs-studio/issues/1275).

- A Python script that adds a tick callback (`obs_add_tick_callback`) while
  another Python callback runs no longer freezes OBS, and removing one while
  it is about to run no longer crashes. As in Lua, the callback starts a
  moment after the call returns. *All*, pending merge. Issue
  [#7943](https://github.com/obs-rust/obs-studio/issues/7943).
- Loading a Python script with a `script_tick` no longer freezes OBS when
  another script's `script_tick` waits at that moment, for example in
  `time.sleep()`. The first `script_tick` now comes after `script_load` has
  returned, as in Lua. *All*, pending merge. Issue
  [#7946](https://github.com/obs-rust/obs-studio/issues/7946).
- A Python script that lists sources, filters or scene items, connects a
  signal, registers a hotkey, or calls an `obs_frontend_*` function no longer
  freezes OBS when another script is called at that moment. *All*, pending
  merge. Issue [#7946](https://github.com/obs-rust/obs-studio/issues/7946).
- A Python script's calls and log lines are no longer taken for another
  script's, and no longer fail with "No active script", when two scripts run
  at the same time. On a thread that a script starts itself, the functions
  that add or remove a timer, callback, hotkey or button (such as `timer_add`
  or `obs_add_tick_callback`) work while OBS runs a function of that script,
  for example when `script_update` waits for the thread. Later they raise a
  `RuntimeError` that names the function; before, they crashed OBS, failed with
  "No active script", or registered with another script. They also raise it when
  the thread runs such a function directly, as in
  `threading.Thread(target=obs.timer_add)`: call it from a small Python function
  instead. Timers and callbacks that a script adds in `script_unload`, or before
  it fails to load, now end with the script. *All*, pending merge. Issue
  [#7948](https://github.com/obs-rust/obs-studio/issues/7948).
- quat_set, which Lua and Python scripts can call, now stores the x, y, z
  and w values in the correct order. *All*, 2026-10-10. PR
  [#86](https://github.com/obs-rust/obs-studio/pull/86).
- In Python scripts, sys.stdout and sys.stderr behave like normal text
  streams, so libraries that call isatty() and similar methods work. *All*,
  2026-10-11. Issue
  [#234](https://github.com/obs-rust/obs-studio/issues/234), PR
  [#235](https://github.com/obs-rust/obs-studio/pull/235), upstream
  [obsproject/obs-studio#4628](https://github.com/obsproject/obs-studio/issues/4628).
- A Lua script that makes a video source and enters graphics no longer
  freezes OBS; the source skips one frame instead. *All*, 2026-10-11. Issue
  [#238](https://github.com/obs-rust/obs-studio/issues/238), PR
  [#239](https://github.com/obs-rust/obs-studio/pull/239), upstream
  [obsproject/obs-studio#6674](https://github.com/obsproject/obs-studio/issues/6674).
- A plugin or script that calls gs_matrix_scale3f outside a graphics
  context no longer crashes OBS; the call logs and returns, as the other
  gs_matrix functions do. *All*, pending merge. Issue
  [#2518](https://github.com/obs-rust/obs-studio/issues/2518), PR
  [#2520](https://github.com/obs-rust/obs-studio/pull/2520).
- After a plugin or script resets the blend state with
  gs_reset_blend_state, the blend op is back to add; a subtract, min or
  max op set before no longer carries over into later drawing. *All*,
  pending merge. Issue
  [#2519](https://github.com/obs-rust/obs-studio/issues/2519), PR
  [#2528](https://github.com/obs-rust/obs-studio/pull/2528).
- A plugin or script that draws with gs_render_start no longer reads or
  writes past OBS's arrays: a texture coordinate for a unit outside 0-15,
  or above 0 in immediate mode, is ignored; a saved vertex buffer with a
  shorter normal, colour or texture array draws only the vertices those
  arrays cover; and a stop or save with no vertex no longer frees the
  vertex data twice or leaks its arrays. *All*, 2026-10-31. Issue
  [#3132](https://github.com/obs-rust/obs-studio/issues/3132).
- Python scripts can call obs_source_enum_filters to get a list of the
  filters on a source. *All*, 2026-10-11. Issue
  [#282](https://github.com/obs-rust/obs-studio/issues/282), PR
  [#283](https://github.com/obs-rust/obs-studio/pull/283), upstream
  [obsproject/obs-studio#12116](https://github.com/obsproject/obs-studio/issues/12116).
- Lua and Python scripts can read the obs-defs.h constants, such as
  OBS_ALIGN_*. *All*, 2026-10-12. Issue
  [#383](https://github.com/obs-rust/obs-studio/issues/383), PR
  [#384](https://github.com/obs-rust/obs-studio/pull/384), upstream
  [obsproject/obs-studio#8936](https://github.com/obsproject/obs-studio/issues/8936).
- A Lua or Python script that switches scenes from a timer no longer hangs
  OBS when it also has a frontend event callback; the scene changes right
  after the timer returns. *All*, 2026-10-18. Issue
  [#1416](https://github.com/obs-rust/obs-studio/issues/1416), PR
  [#1417](https://github.com/obs-rust/obs-studio/pull/1417), upstream
  [obsproject/obs-studio#3385](https://github.com/obsproject/obs-studio/issues/3385).
- A Python script that calls obs_enter_graphics no longer freezes OBS when
  the graphics thread calls another Python signal handler at that moment.
  *All platforms*, pending merge. Issue
  [#8201](https://github.com/obs-rust/obs-studio/issues/8201).
- A script or plugin can no longer lose or misplace a scene item through the
  scene order calls: an unknown order movement leaves the item where it is,
  a reorder list that leaves items out, repeats them or names items from
  elsewhere is refused, removing an item from a group it is not in does
  nothing, asking the position of, or ungrouping, an item that is in no
  scene returns instead of crashing, and inserting a group with an empty
  item list adds an empty group on top instead of crashing or placing it
  after an unrelated item. *All*, 2026-10-29. Issues
  [#2895](https://github.com/obs-rust/obs-studio/issues/2895),
  [#2945](https://github.com/obs-rust/obs-studio/issues/2945).
- A plugin or script that asks obs_key_to_virtual_key for a key OBS doesn't
  have gets 0 on X11 and Windows, as for a key with no keysym or virtual
  key, or 0xFF on macOS, as for a key with no virtual key code, instead of
  an arbitrary number or a value read past the key table. *Linux, macOS,
  Windows*, 2026-10-29. Issues
  [#2901](https://github.com/obs-rust/obs-studio/issues/2901),
  [#2914](https://github.com/obs-rust/obs-studio/issues/2914),
  [#3076](https://github.com/obs-rust/obs-studio/issues/3076).
- Duplicating a scene from a script or plugin, or in Studio Mode with
  "Duplicate Sources", no longer gives an item the wrong source when a
  source used by several items follows an item that could not be copied,
  and duplicating a source that fails to initialize returns nothing
  instead of crashing. *All*, 2026-10-29. Issue
  [#2905](https://github.com/obs-rust/obs-studio/issues/2905).
- A plugin or script that asks obs_transition_get_size about a missing
  transition now gets a debug log line naming obs_transition_get_size,
  instead of one naming obs_transition_set_size. *All*, 2026-11-03. Issue
  [#3540](https://github.com/obs-rust/obs-studio/issues/3540).
- A plugin or script that hands obs_transition_get_time or
  obs_transition_force_stop a missing transition no longer crashes OBS,
  and one that hands them a source that is not a transition no longer
  gets a made-up time or a stray transition stop on that source: the time
  is 0 and the force stop does nothing. *All*, 2026-11-08. Issue
  [#4032](https://github.com/obs-rust/obs-studio/issues/4032).
- A plugin or script that hands obs_transition_video_get_color_space a
  missing transition no longer crashes OBS, and one that hands it a source
  that is not a transition gets sRGB instead of a space made up from that
  source's unused fields; obs_transition_video_render_direct's debug line
  for a missing transition now names obs_transition_video_render_direct
  instead of obs_transition_video_render. *All*, 2026-11-09. Issue
  [#4091](https://github.com/obs-rust/obs-studio/issues/4091).
- A script or plugin that adds a tick callback from inside a tick callback
  no longer makes another callback miss that frame, and one that removes a
  newer callback no longer runs itself twice in that frame; a callback
  added during a frame first runs in the next one. *All*, 2026-12-15.
  Issue [#6898](https://github.com/obs-rust/obs-studio/issues/6898),
  upstream
  [obsproject/obs-studio#14338](https://github.com/obsproject/obs-studio/issues/14338).

### Stability

- **Scene items that go away during another change to the scene.** A plugin,
  script or obs-websocket request that adds, removes, moves, groups or
  ungroups scene items while another one (or the video render) removes the
  same items no longer crashes OBS or leaves a removed item in the scene.
  Ungrouping a group that holds a source that was just removed leaves that
  source out instead of crashing, and a plugin or script may remove an item
  or its group while the group is ungrouped, or a new item while its scene
  is duplicated. *All*, pending merge. Issues
  [#7737](https://github.com/obs-rust/obs-studio/issues/7737), [#7738](https://github.com/obs-rust/obs-studio/issues/7738), [#7739](https://github.com/obs-rust/obs-studio/issues/7739),
  [#7740](https://github.com/obs-rust/obs-studio/issues/7740),
  [#7814](https://github.com/obs-rust/obs-studio/issues/7814),
  [#7852](https://github.com/obs-rust/obs-studio/issues/7852) and
  [#7853](https://github.com/obs-rust/obs-studio/issues/7853).
- **Plugins and scripts that look at a scene while items are grouped.** A
  plugin, script or source that goes through the scene's items while some of
  them are put into a group no longer sends OBS into an endless loop that
  crashes it, and it may remove, move or group items at that moment.
  `obs_scene_insert_group()` and `obs_scene_insert_group2()` now return NULL
  when the list of items has the same item twice, which could crash OBS or
  lose an item, and when the new group, or an item before it has moved, is
  taken away during the call. *All*, pending merge. Issues [#7925](https://github.com/obs-rust/obs-studio/issues/7925) and
  [#7954](https://github.com/obs-rust/obs-studio/issues/7954).
- **Signed downloads from servers with LF-only headers.** The update and
  What's New checks no longer read past an empty header line, which aborted
  OBS builds with standard-library assertions on (common in distribution
  packages) when a server ended its headers with a bare line feed. Same
  report upstream as obsproject/obs-studio PR 14366. *All*, pending merge.
  Issue [#7569](https://github.com/obs-rust/obs-studio/issues/7569).
- **Showing a Media Source right after switching it to a taller video.** A
  Media Source with "Restart playback when source becomes active" whose
  file changes to a taller video and that is shown at once (for example
  from an obs-websocket batch) no longer crashes OBS: the frame on screen
  is drawn into a texture of its own size instead of one made for the
  new, taller first frame. Fixes upstream obsproject/obs-studio#14359.
  *All*, pending merge. Issue
  [#7435](https://github.com/obs-rust/obs-studio/issues/7435).
- **Looking up a source, canvas, output, encoder or service while it is
  removed.** A plugin, script or obs-websocket request that looks one up by
  name or UUID while OBS is destroying it now gets nothing back, as if it
  were already gone, instead of a pointer without a reference that crashes
  OBS when the caller releases it or the destroy finishes. *All*, pending
  merge. Issue [#6486](https://github.com/obs-rust/obs-studio/issues/6486).
- **Video output formats without a GPU conversion.** A plugin or script
  that resets video (or creates a canvas or view) with GPU conversion off,
  or with an output format OBS has no GPU conversion for, no longer
  corrupts memory or crashes. Without the GPU conversion OBS writes a
  4-byte-a-pixel picture into the frame; for a frame too small to hold it
  (Y800, YUY2, BGR3, V210, a very short planar frame) it now leaves the
  frame's contents alone instead of writing past its end.
  *All*, pending merge. Issue
  [#6506](https://github.com/obs-rust/obs-studio/issues/6506).
- **Cube textures that cannot have mipmaps.** A plugin that creates a cube
  texture with initial data, a size that is not a power of two and several
  mip levels no longer makes the graphics backend read past the ends of its
  smaller mip images: the texture is cut to one level as before, and the
  data laid out for the other levels is dropped. *All*, pending merge. Issue
  [#6498](https://github.com/obs-rust/obs-studio/issues/6498).
- **Static vertex buffers and texture copies on OpenGL.** A plugin that
  flushes a vertex buffer it created without `GS_DYNAMIC` gets the error
  "vertex buffer is not dynamic" instead of crashing OBS. Copying regions of
  different sizes from one texture without `GL_ARB_copy_image` (macOS) no
  longer leaks a framebuffer per size, staging a texture on macOS no longer
  crashes when GL cannot make a framebuffer, and a texture coordinate buffer
  is no longer leaked when GL fails to fill it. *Linux, macOS*, pending
  merge. Issues [#7890](https://github.com/obs-rust/obs-studio/issues/7890),
  [#7909](https://github.com/obs-rust/obs-studio/issues/7909).
- **Shaders and textures destroyed while in use on OpenGL.** A plugin that
  destroys the shader or texture it last loaded, or a texture still set on
  another shader, no longer leaves the OpenGL backend with a pointer to freed
  memory, which could crash OBS or draw the wrong texture. A pixel shader
  with more than 8 samplers no longer corrupts the backend's state; beyond 8
  textures or samplers it logs one error when it is created. A sampler set
  for a shader's next draw and destroyed before it is no longer used by that
  draw; the shader's own sampler is. *Linux, macOS*, pending merge. Issues
  [#7977](https://github.com/obs-rust/obs-studio/issues/7977),
  [#8037](https://github.com/obs-rust/obs-studio/issues/8037).
- **Cube textures on OpenGL.** A cube texture a plugin creates with initial
  data now shows that data on Linux and macOS: the OpenGL backend bound it
  the wrong way, so every face stayed black, and it would have given faces
  1-5 the wrong images, the last read past the end of the plugin's data.
  *Linux, macOS*, pending merge. Issue
  [#6498](https://github.com/obs-rust/obs-studio/issues/6498).
- **`gs_shader_set_vec3()` on OpenGL.** A plugin that sets a float3 parameter
  of a shader directly now has the value reach the shader on Linux and macOS.
  The OpenGL backend rejected it and logged an error for every draw. Effects
  were not affected. *Linux, macOS*, pending merge. Issue
  [#8018](https://github.com/obs-rust/obs-studio/issues/8018).
- **Compressed volume and cube textures on OpenGL.** A plugin that creates a
  DXT1, DXT3 or DXT5 volume texture, or a compressed cube texture whose side
  is not a multiple of 4, now gets the texture on Linux and macOS. The OpenGL
  backend told GL a size of 0 bytes for every volume level and left the
  partial 4x4 blocks out of a cube face, so GL refused them and the create
  returned null. *Linux, macOS*, pending merge. Issue
  [#7908](https://github.com/obs-rust/obs-studio/issues/7908).
- **Cube render targets and destroyed targets on OpenGL.** A plugin that
  draws to the sides of a cube texture one after another now draws to each
  side on Linux and macOS; the OpenGL backend sent every draw to the first
  side. A target set again without its depth buffer no longer keeps drawing
  with it, and destroying the current render target or depth buffer no
  longer leaves the backend with a pointer to freed memory, which could
  crash OBS or skip drawing to a new target. *Linux, macOS*, pending merge.
  Issue [#8040](https://github.com/obs-rust/obs-studio/issues/8040).
- **Signal handlers restart interrupted calls.** The frontend's POSIX
  signal handlers install with `SA_RESTART`, so a handled signal (for
  example a child exiting) no longer makes an in-progress file or socket
  call fail with `EINTR`. *Linux, macOS*, pending merge. Issue
  [#6189](https://github.com/obs-rust/obs-studio/issues/6189), upstream
  [obsproject/obs-studio#14168](https://github.com/obsproject/obs-studio/pull/14168).
- **Video reset keeps its locks.** Changing the base or output resolution
  or the FPS in Settings > Video while audio runs no longer risks a crash:
  the video reset no longer destroys and re-creates locks that the audio
  thread, queued graphics tasks and encoders keep using. *All*, pending
  merge. Issue [#5096](https://github.com/obs-rust/obs-studio/issues/5096),
  upstream
  [obsproject/obs-studio#14192](https://github.com/obsproject/obs-studio/issues/14192).
- **Loaded module log without a core.** An embedder, plugin or script that
  calls obs_log_loaded_modules before obs_startup or after obs_shutdown no
  longer crashes OBS; with no core it logs nothing. *All*, 2026-11-10. Issue
  [#4465](https://github.com/obs-rust/obs-studio/issues/4465).
- An embedder or plugin that leaves a scene alive no longer crashes shutdown
  when the scene still owns input sources or nested groups. *All*, pending
  merge. Issue [#3458](https://github.com/obs-rust/obs-studio/issues/3458), PR
  [#3535](https://github.com/obs-rust/obs-studio/pull/3535).
- A scene item with a bounds type OBS doesn't know (a hand-edited or
  foreign scene collection, undo data, a plugin) no longer draws inside a
  phantom bounding box; it is loaded and set as no bounds. *All*, pending
  merge. Issue [#2281](https://github.com/obs-rust/obs-studio/issues/2281).
- Restoring a source's filters (undo, paste, scene collection load) no longer
  crashes when the source's size is read while a filter is being attached; a
  filter with no target yet reports a size of 0. *All*, 2026-10-24. Issue
  [#2172](https://github.com/obs-rust/obs-studio/issues/2172).
- Desktop Audio (`coreaudio_output_capture`) on a device with no capture
  stream (the built-in speakers while they are the system default output) no
  longer crashes OBS while the scene collection loads. The device reports zero
  channels, which reached a zero-size allocation that libobs turns into an
  abort; initialization now fails with a warning in the log and the reconnect
  thread retries with backoff. *macOS*, pending merge. Issue
  [#2482](https://github.com/obs-rust/obs-studio/issues/2482).
- DeckLink output no longer crashes when a saved output mode is one the
  device doesn't offer (settings from another card or firmware); the start
  fails with an error in the log. An HDR start with no video conversion
  starts as SDR instead of crashing. *All*, 2026-10-24. Issue
  [#2144](https://github.com/obs-rust/obs-studio/issues/2144).
- Upload Previous Log File no longer aborts OBS when no previous log exists;
  it reports that there is no log file. *Linux*, 2026-10-22. Issue
  [#1768](https://github.com/obs-rust/obs-studio/issues/1768), PR
  [#1824](https://github.com/obs-rust/obs-studio/pull/1824).

- OBS detects when writing a configuration file to disk fails, instead of
  treating the save as successful. *All*, 2026-10-10. PRs
  [#70](https://github.com/obs-rust/obs-studio/pull/70),
  [#71](https://github.com/obs-rust/obs-studio/pull/71),
  [#72](https://github.com/obs-rust/obs-studio/pull/72).
- Settings no longer crashes when no output supports the stream protocol.
  *All*, 2026-10-11. Issue
  [#217](https://github.com/obs-rust/obs-studio/issues/217), PR
  [#219](https://github.com/obs-rust/obs-studio/pull/219), upstream
  [obsproject/obs-studio#12843](https://github.com/obsproject/obs-studio/issues/12843).
- OBS on X11 no longer crashes in the hotkey thread when the X connection
  closes, for example at shutdown. *Linux*, 2026-10-11. Issue
  [#126](https://github.com/obs-rust/obs-studio/issues/126), PR
  [#231](https://github.com/obs-rust/obs-studio/pull/231).
- OBS no longer exits at startup on a Wayland desktop with more than one
  seat. *Linux*, 2026-10-11. Issue
  [#243](https://github.com/obs-rust/obs-studio/issues/243), PR
  [#244](https://github.com/obs-rust/obs-studio/pull/244), upstream
  [obsproject/obs-studio#12929](https://github.com/obsproject/obs-studio/issues/12929).
- OBS no longer crashes on text that the current locale cannot convert, such
  as a Latin-1 X11 window title in a UTF-8 locale. *Linux, Windows*,
  2026-10-11. Issue
  [#262](https://github.com/obs-rust/obs-studio/issues/262), PR
  [#263](https://github.com/obs-rust/obs-studio/pull/263).
- OBS also detects a crash or hang in the first session after installation
  and offers recovery on the next launch. *All*, 2026-10-13. Issue
  [#154](https://github.com/obs-rust/obs-studio/issues/154), PR
  [#424](https://github.com/obs-rust/obs-studio/pull/424).
- OBS no longer crashes when it quits after video initialization failed.
  *All*, 2026-10-13. Issue
  [#127](https://github.com/obs-rust/obs-studio/issues/127), PR
  [#432](https://github.com/obs-rust/obs-studio/pull/432).
- Changing the video resolution or profile no longer leaves raw outputs on
  freed memory, so obs-websocket GetOutputList and plugin outputs such as
  DistroAV no longer crash after it. *All*, 2026-10-13. Issue
  [#469](https://github.com/obs-rust/obs-studio/issues/469), PR
  [#470](https://github.com/obs-rust/obs-studio/pull/470), upstream
  [obsproject/obs-studio#1344](https://github.com/obsproject/obs-studio/issues/1344).
- Quitting OBS with a PipeWire camera source no longer prints thread
  warnings or crashes with a double free. *Linux*, 2026-10-13. Issue
  [#512](https://github.com/obs-rust/obs-studio/issues/512), PR
  [#513](https://github.com/obs-rust/obs-studio/pull/513).
- Two quick Start Streaming requests (obs-websocket StartStream or a deck
  button) no longer crash OBS. *All*, 2026-10-13. Issue
  [#538](https://github.com/obs-rust/obs-studio/issues/538), PR
  [#539](https://github.com/obs-rust/obs-studio/pull/539), upstream
  [obsproject/obs-studio#13283](https://github.com/obsproject/obs-studio/issues/13283).
- Starting OBS with --disable-missing-files-check no longer leaks memory on
  each scene collection load. *All*, 2026-10-13. Issue
  [#542](https://github.com/obs-rust/obs-studio/issues/542), PR
  [#543](https://github.com/obs-rust/obs-studio/pull/543), upstream
  [obsproject/obs-studio#11074](https://github.com/obsproject/obs-studio/issues/11074).
- Renaming or duplicating a fresh profile and then opening Settings no
  longer crashes OBS. *All*, 2026-10-13. Issue
  [#552](https://github.com/obs-rust/obs-studio/issues/552), PR
  [#553](https://github.com/obs-rust/obs-studio/pull/553), upstream
  [obsproject/obs-studio#12458](https://github.com/obsproject/obs-studio/issues/12458).
- OBS no longer can crash when the portal sleep inhibitor is destroyed while
  a reply is pending. *Linux*, 2026-10-13. Issue
  [#471](https://github.com/obs-rust/obs-studio/issues/471), PR
  [#656](https://github.com/obs-rust/obs-studio/pull/656).
- A script or plugin that removes scene items while it walks a scene no
  longer can make OBS use freed items. *All*, 2026-10-14. Issue
  [#490](https://github.com/obs-rust/obs-studio/issues/490), PR
  [#708](https://github.com/obs-rust/obs-studio/pull/708).
- On macOS 27.2, OBS no longer crashes on launch: the bundled Qt carries the
  QTBUG-147602 backport (obs-deps 2026-10-25, as upstream OBS 33.0.0).
  *macOS*, 2026-10-25. Issue
  [#2290](https://github.com/obs-rust/obs-studio/issues/2290).
- On macOS, OBS no longer hangs when a window gets focus while the system
  looks up a generic app icon. *macOS*, 2026-10-14. Issues
  [#635](https://github.com/obs-rust/obs-studio/issues/635),
  [#725](https://github.com/obs-rust/obs-studio/issues/725), PR
  [#727](https://github.com/obs-rust/obs-studio/pull/727).
- A transition that is started towards a destination that already contains
  it is refused; before, OBS hung. *All*, 2026-10-14. PR
  [#737](https://github.com/obs-rust/obs-studio/pull/737).
- OBS starts when one core module cannot be loaded (for example obs-browser
  without CEF), logs a warning, and loads the other core modules. *Linux*,
  2026-10-14. Issues
  [#404](https://github.com/obs-rust/obs-studio/issues/404),
  [#749](https://github.com/obs-rust/obs-studio/issues/749), PR
  [#750](https://github.com/obs-rust/obs-studio/pull/750).
- A caller that retries obs_load_core_modules() after a failed load no longer
  gets every core module that did load opened a second time: already loaded
  core modules are skipped, so their types are registered once. *All*,
  2026-10-28. Issue
  [#2730](https://github.com/obs-rust/obs-studio/issues/2730).
- OBS no longer crashes when a stream or recording starts, or obs-websocket
  lists outputs, after a resolution change. *All*, 2026-10-16. Issue
  [#1108](https://github.com/obs-rust/obs-studio/issues/1108), PR
  [#1109](https://github.com/obs-rust/obs-studio/pull/1109), upstream
  [obsproject/obs-studio#12213](https://github.com/obsproject/obs-studio/issues/12213).

- Browser panels no longer crash during cold startup with CEF 150, and
  closing OBS while its browser engine starts no longer hangs. *Linux*,
  2026-10-17. PR [#1333](https://github.com/obs-rust/obs-studio/pull/1333),
  dependency [obs-browser#1](https://github.com/obs-rust/obs-browser/pull/1).
- SIGTERM while recording or streaming quits OBS and finishes the
  recording, even with "Show confirmation on exit while outputs are
  active" on, and SIGTERM while a dialog is open (also during startup)
  quits too; before, OBS waited until the sender killed it and the
  recording was cut off. *Linux, macOS*, 2026-10-18. Issue
  [#1402](https://github.com/obs-rust/obs-studio/issues/1402), upstream
  [obsproject/obs-studio#10011](https://github.com/obsproject/obs-studio/issues/10011).
- A plugin or script that resets the video to an output width of 2 or 3
  gets an invalid-parameter error and keeps the current video; before, the
  reset failed with no video left, and OBS could then crash. *All*,
  2026-10-22. Issue
  [#1713](https://github.com/obs-rust/obs-studio/issues/1713), PR
  [#1734](https://github.com/obs-rust/obs-studio/pull/1734).
- A plugin or script that renames a source to no name (NULL) no longer
  crashes OBS; the source gets an unnamed name, as with an empty name. A
  rename to a name that is taken now logs the requested name as the
  duplicate, not the source's old name. *All*, 2026-10-22. Issue
  [#1787](https://github.com/obs-rust/obs-studio/issues/1787), PR
  [#1804](https://github.com/obs-rust/obs-studio/pull/1804).
- A plugin or script that asks whether a NULL output protocol is registered,
  or lists the outputs for one, no longer crashes OBS; no output supports a
  protocol that is not there. The auto-configuration wizard's bandwidth test
  reports that no output fits, instead of crashing, when its stream service
  could not be created (for example without the rtmp-services plugin).
  *All*, 2026-10-22. Issue
  [#1827](https://github.com/obs-rust/obs-studio/issues/1827), PR
  [#1828](https://github.com/obs-rust/obs-studio/pull/1828).
- A tool or plugin host that adds module search paths with
  obs_add_module_path() gets a defined module type for the modules found
  there (undefined: neither core nor legacy), so the disabled list applies
  to them; before, the type was whatever was in memory. *All*, 2026-10-23.
  Issue [#1900](https://github.com/obs-rust/obs-studio/issues/1900), PR
  [#1906](https://github.com/obs-rust/obs-studio/pull/1906).
- A source type that a plugin fails to register (libobs rejects it, for
  example a composite audio source or one without a name) is no longer
  counted as that plugin's: its sources show as missing in the Sources list
  instead of as provided by a loaded plugin, and the type is not credited to
  the plugin if something else registers it later. A plugin or script that
  adds a type id to no module (NULL) no longer leaks a copy of it. *All*,
  pending merge. Issue [#1953](https://github.com/obs-rust/obs-studio/issues/1953), PR
  [#1960](https://github.com/obs-rust/obs-studio/pull/1960).
- A plugin or script that gives an output an audio mixer index OBS does not
  have (6 or more) no longer changes the output's mixers; the call is
  ignored with a warning. A raw output with a preferred (scaled) size but no
  video no longer crashes OBS when asked for its video conversion; it has
  none. *All*, pending merge. Issue
  [#2127](https://github.com/obs-rust/obs-studio/issues/2127).
- A canvas that a plugin or script creates, or that a scene collection
  (edited by hand or written by another tool) loads, keeps only the public
  canvas flags. Before, a removed bit in its flags made the canvas count as
  removed from the start, so removing it later did not tell OBS or other
  plugins, which kept it; unknown bits were saved back. A canvas that fails
  to set up is no longer leaked. *All*, pending merge. Issue
  [#2141](https://github.com/obs-rust/obs-studio/issues/2141).
- When the system cannot set up a lock or start a thread, OBS reports it
  instead of carrying on as if it had worked: a source, output or other
  object whose lock fails is not created, and a source that fails to set up
  no longer crashes OBS while it is cleaned up; an output whose reconnect
  thread does not start no longer stays "reconnecting" for good; and the
  screen saver inhibitor reports that it could not start. *All*, pending
  merge. Issue [#2152](https://github.com/obs-rust/obs-studio/issues/2152).
- A filter that is removed (in the Filters dialog, by a script or by
  obs-websocket) while OBS is drawing it no longer crashes OBS when it has
  nothing to draw (for example while it is disabled or has a size of 0); it
  draws nothing for that frame. *All*, pending merge. Issue
  [#2160](https://github.com/obs-rust/obs-studio/issues/2160).
- When the system cannot set up the event that OBS waits on, OBS no
  longer crashes on it: a task that OBS hands to another of its threads
  still runs once and is waited for; recording through the buffered file
  writer or ffmpeg-mux, macOS window capture and the screen saver
  inhibitor fail to start instead; macOS display and screen capture do not
  start their stream; and a streaming service's ingest list refresh is not
  waited for. macOS display and screen capture also no longer free the
  same event twice after an update that could not restart them. *All*,
  pending merge. Issue [#2164](https://github.com/obs-rust/obs-studio/issues/2164).
- A plugin that registers a source, output, encoder or service with a
  structure size that ends partway through its type data fields no longer
  crashes OBS when the registration is refused; the type data is freed only
  when the size holds both fields whole. *All*, pending merge. Issue
  [#2195](https://github.com/obs-rust/obs-studio/issues/2195).
- A plugin that registers a source, output, encoder or service with a
  structure size that ends partway through a callback or its type data no
  longer leaves that field partly copied, which crashed OBS when it was
  called later or at shutdown; a field is kept only when the size holds it
  whole. *All*, pending merge. Issue
  [#2203](https://github.com/obs-rust/obs-studio/issues/2203).
- A plugin, script or headless tool that creates an output before OBS has
  set up video no longer crashes OBS; the output has no video until one is
  set, and it cannot start without it. *All*, pending merge. Issue
  [#2237](https://github.com/obs-rust/obs-studio/issues/2237).
- A plugin, script or headless tool that asks for the main texture, adds or
  removes a raw video callback, asks whether NV12 or P010 texture output is
  active, or reads the position or scale of a scene item that is no longer
  in a scene before OBS has set up video no longer crashes OBS; it gets no
  texture, a refused callback with a warning, "not active" and a 0x0
  canvas. *All*, pending merge. Issue
  [#2253](https://github.com/obs-rust/obs-studio/issues/2253).
- **Video levels, audio info and texture checks with no core.** A plugin,
  script or headless tool that reads the SDR white level, the HDR nominal
  peak level or the audio settings, or asks whether NV12 or P010 texture
  output is active, before OBS has started or after it has shut down no
  longer crashes; it gets 300 and 1000 nits, "no audio" and "not active",
  as it already did with no video or audio set up. Setting the video
  levels then is ignored with a warning in the log. *All*, pending merge.
  Issues [#2566](https://github.com/obs-rust/obs-studio/issues/2566),
  [#3397](https://github.com/obs-rust/obs-studio/issues/3397).
- An SDR white level or HDR nominal peak level of 0, below 0, NaN or
  infinite (from an edited profile, a plugin or a script) no longer makes
  HDR and scRGB sources draw solid white, black or garbage: the level is
  ignored with a warning in the log and the previous one stays. With
  graphics up, the levels also start at 300 and 1000 nits instead of 0
  until something sets them. *All*, pending merge. Issue
  [#2209](https://github.com/obs-rust/obs-studio/issues/2209).
- A plugin or script that resets an effect parameter to its default with
  a parameter it failed to look up no longer crashes OBS; the call logs an
  error and does nothing, like the other effect parameter setters. *All*,
  pending merge. Issue
  [#2210](https://github.com/obs-rust/obs-studio/issues/2210).
- Asking whether a video encoder uses NV12 or P010 texture input no longer
  crashes OBS when the encoder has no video yet, or when its video belonged
  to a canvas that has been removed; the answer is "not active", so an
  encoder plugin falls back to raw frames. *All*, pending merge. Issue
  [#2267](https://github.com/obs-rust/obs-studio/issues/2267).
- A source set to "Monitor Only" through obs-websocket's
  SetInputAudioMonitorType, or by a plugin or script through the
  deprecated monitoring type call, no longer plays into the stream and
  recordings: it is monitored and muted, the 33.0 form of monitor-only,
  and reads back as Monitor Only. Setting it back to no monitoring undoes
  that mute. *All*, pending merge. Issue
  [#2447](https://github.com/obs-rust/obs-studio/issues/2447).
- A scene shown in Program or a projector, and the sources in it, no longer
  stop when a plugin or script sets a transition inside that scene to the
  scene itself and then to another source; before, the second set took the
  scene's active reference away, and a source set after it was never shown.
  *All*, pending merge. Issue
  [#2484](https://github.com/obs-rust/obs-studio/issues/2484).
- A scene shown in Program or a projector, and the sources in it, no longer
  stop when the transition is changed to one that this scene contains and a
  source is then set on it; before, the swap marked the scene as held by the
  new transition although it was not, and the next set took the scene's
  active reference away. *All*, pending merge. Issue
  [#2486](https://github.com/obs-rust/obs-studio/issues/2486).
- Drawing a camera or media source from another thread no longer freezes OBS.
  When a plugin drew such a source on its own thread and the source changed
  its size or format at the same moment, both threads could wait for each
  other. A new picture that arrived during such a draw could also be skipped.
  *All*, pending merge. Issue
  [#7690](https://github.com/obs-rust/obs-studio/issues/7690).
- The log now names a filter that can freeze OBS. A filter plugin that uses
  the graphics card at the wrong moment can freeze it; a warning with the
  filter's id appears the first time that happens, and the plugin
  documentation says how to avoid it. *All*, pending merge. Issue
  [#7690](https://github.com/obs-rust/obs-studio/issues/7690).
- OBS no longer hangs when a plugin or script sets a transition to a scene
  that contains that transition (or to the transition itself); the set is
  refused with a warning in the log, as loading such a transition already
  was, and the transition keeps its source.
  *All*, pending merge. Issue
  [#2487](https://github.com/obs-rust/obs-studio/issues/2487).
- OBS no longer hangs when the transition is changed while the old one
  holds a scene that contains the new transition (or holds the new
  transition itself) and that scene is then shown; the new transition is
  left without that source, with a warning in the log, instead of holding
  a loop back to itself. *All*, pending merge. Issue
  [#2499](https://github.com/obs-rust/obs-studio/issues/2499).
- Logging into Twitch with Connect Account no longer crashes OBS when the
  login window closes itself after the login (Restream uses the same
  window); the window now reacts to the browser's address and title changes
  after the browser has finished handling them. *macOS*, pending merge. Issue
  [#2523](https://github.com/obs-rust/obs-studio/issues/2523), upstream
  [obsproject/obs-studio#14072](https://github.com/obsproject/obs-studio/pull/14072).
- OBS no longer crashes at startup when a browser dock (most often the
  Twitch Chat dock) was closed before OBS quit: the dock creates its
  browser after the saved dock layout has been restored, not in the
  middle of it. *Windows*, pending merge. Issue
  [#2524](https://github.com/obs-rust/obs-studio/issues/2524), PR
  [obs-rust/obs-browser#13](https://github.com/obs-rust/obs-browser/pull/13), upstream
  [obsproject/obs-studio#14088](https://github.com/obsproject/obs-studio/issues/14088),
  [obsproject/obs-browser#554](https://github.com/obsproject/obs-browser/pull/554).
- OBS no longer freezes when a script uses the graphics card while OBS asks
  one of its sources or filters for its size. The size question held a lock
  that the graphics thread waited for, while the script waited for the
  graphics thread. *All*, pending merge. Issue
  [#7921](https://github.com/obs-rust/obs-studio/issues/7921).
- OBS no longer freezes when a script uses the graphics card while filters are
  pasted onto a source that has a script's filter. OBS saves the filters for
  undo then, and held the same lock as in the size question above. *All*,
  pending merge.
  Issue [#7921](https://github.com/obs-rust/obs-studio/issues/7921).
- A filter that you remove while OBS asks a source's filters for their color
  space is no longer freed while it is still in use, which could crash OBS.
  Upstream frees it. Issue
  [#8352](https://github.com/obs-rust/obs-studio/issues/8352).
- A filter that you remove is no longer freed at the moment OBS starts to draw
  it for an async filter such as Video Delay (Async), which could crash OBS.
  Upstream has the same gap. Issue
  [#7703](https://github.com/obs-rust/obs-studio/issues/7703).
- With a YouTube account connected, OBS no longer freezes (often seconds
  after launch, or while logging in) when the YouTube Live Control Panel
  dock navigates: the dock reacts to the new address after the browser has
  finished handling the navigation, not inside it. *macOS*, pending merge.
  Issue [#2527](https://github.com/obs-rust/obs-studio/issues/2527), PR
  [obs-rust/obs-browser#14](https://github.com/obs-rust/obs-browser/pull/14), upstream
  [obsproject/obs-studio#14082](https://github.com/obsproject/obs-studio/issues/14082),
  [obsproject/obs-browser#556](https://github.com/obsproject/obs-browser/pull/556).
- On macOS, looking up a libobs data file no longer crashes when libobs
  is loaded from a framework without a bundle identifier (no
  `Info.plist`); the lookup searches the data paths instead. *macOS*,
  pending merge. Issue
  [#2538](https://github.com/obs-rust/obs-studio/issues/2538).
- A source that a plugin or script puts into a transition while a scene
  collection is still loading is no longer kept forever, and no longer
  stays active (or shown in Program) after the loaded transition replaces
  it; loading the transition lets go of it, as clearing the transition
  does. *All*, 2026-10-27. Issue
  [#2582](https://github.com/obs-rust/obs-studio/issues/2582).
- An unreachable update host no longer holds the application open on exit.
  The service-list update (and every other file-updater fetch) gives up after
  a connect/transfer deadline instead of waiting out the operating system's
  TCP connect timeout — about 75 s on macOS, longer on Linux — while shutdown
  joins the in-flight fetch. *All*, pending merge. Issue
  [#2672](https://github.com/obs-rust/obs-studio/issues/2672), PR
  [#2673](https://github.com/obs-rust/obs-studio/pull/2673);
  obsproject/obs-studio `shared/file-updater`.
- A WebSocket client that never answers the close frame no longer keeps OBS
  from quitting. The obs-websocket server waits for its sessions to close on a
  condition variable read under the session mutex, bounded at 5 s, and logs
  which clients did not close, instead of polling the session list with no lock
  (a data race with the IO thread's erase) and spinning forever. *All*, pending
  merge. Issue
  [#2713](https://github.com/obs-rust/obs-studio/issues/2713);
  obs-rust/obs-websocket
  [#22](https://github.com/obs-rust/obs-websocket/pull/22).
- A WebSocket client that disconnects while the server is closing no longer
  crashes OBS. `onClose()` looks the handle up and returns when the session is
  already gone, instead of default-constructing and inserting a null session it
  then dereferences. *All*, pending merge. Issue
  [#2720](https://github.com/obs-rust/obs-studio/issues/2720);
  obs-rust/obs-websocket
  [#23](https://github.com/obs-rust/obs-websocket/pull/23).
- A crash whose stack has a long function name no longer spoils the crash
  report. The crash handler's symbol buffer holds the 256 wide characters it
  tells DbgHelp it has, instead of 256 bytes, so long C++ names (Qt, the
  browser) are no longer written past its end while the report is built. The
  CPU name it reads is always terminated, and its registry key is closed.
  *Windows*, 2026-10-28. Issue
  [#2819](https://github.com/obs-rust/obs-studio/issues/2819).
- A plugin built against an older OBS registers its sources and encoders
  as what they are. A source no longer gets past the duplicate check under
  a version it doesn't have, so it can't be listed twice, and an encoder is
  no longer refused, or asked for texture callbacks, because of caps it
  never set. *All*, 2026-10-29. Issue
  [#2841](https://github.com/obs-rust/obs-studio/issues/2841).
- Listing the audio monitoring devices, or matching a source's device to
  the monitoring device, no longer crashes when memory for the device list
  can't be allocated; the list comes back empty instead. *macOS*,
  2026-10-29. Issue
  [#2862](https://github.com/obs-rust/obs-studio/issues/2862).
- A keyboard layout that OBS's keyboard library can't read no longer
  crashes OBS on Wayland, at startup or when the layout changes. Hotkeys
  keep the last layout that loaded, and the log says the new one was
  skipped. *Linux*, 2026-10-29. Issue
  [#2975](https://github.com/obs-rust/obs-studio/issues/2975).
- Unregistering a hotkey while one of its bindings is still pressed no
  longer reads freed memory. The release now runs while the hotkey is
  alive, so a held hotkey's release callback is delivered instead of a
  hotkey that stays down after its source, output or plugin goes away.
  *All*, 2026-10-30. Issue
  [#3044](https://github.com/obs-rust/obs-studio/issues/3044), PR
  [#3045](https://github.com/obs-rust/obs-studio/pull/3045).
- A hotkey pair (such as Start and Stop, or Show and Hide) whose action
  removes the pair itself, for example a plugin or script that removes
  the pair's source from its own hotkey, no longer writes into freed
  memory. That write could latch a hotkey pair registered right after,
  which then ignored its other key. *All*, 2026-12-11. Issue
  [#6517](https://github.com/obs-rust/obs-studio/issues/6517).
- Looking up a source or canvas by UUID no longer reads past a string
  shorter than a UUID. Loading a scene collection saved before canvases
  existed looked up an empty canvas UUID for every scene, and an
  obs-websocket request could pass any string. A string that only starts
  with a UUID no longer finds that source either. *All*, 2026-12-12.
  Issue [#6513](https://github.com/obs-rust/obs-studio/issues/6513).
- An image source pointed at a `.gif` that is not a GIF, or that ends
  before its first frame (a cut-off download), no longer hangs the thread
  that loads it. It now fails with the "possible file corruption" warning,
  like other broken GIFs. *All*, pending merge. Issue
  [#6521](https://github.com/obs-rust/obs-studio/issues/6521).
- A `#define` that refers to itself, directly (`#define A A`) or through
  other defines (`#define A B` with `#define B A`), no longer crashes OBS
  with a stack overflow when an effect, shader or theme file uses it. The
  preprocessor now follows the C rule: a name is not expanded again inside
  its own expansion, so it is left as a plain name. *All*, pending merge.
  Issue [#6525](https://github.com/obs-rust/obs-studio/issues/6525).
- An effect, shader or theme file that ends inside a comment or a string
  with a line-continuation backslash (`\` at the end of the last line) is
  read up to its end and no further. Before, the tokenizer stepped one byte
  past the end of the text. *All*, pending merge.
  Issue [#6501](https://github.com/obs-rust/obs-studio/issues/6501).
- Three more effect, shader and theme inputs no longer crash the C
  preprocessor: a function-like macro named without `(` at the end of a
  `#define` (the error is reported at the file's start), a macro name with
  a missing `(` at the very end of the text, and the graphics name
  (`_OPENGL`, `_D3D11`) used outside `#ifdef`, which now expands to
  nothing. *All*, pending merge.
  Issue [#6523](https://github.com/obs-rust/obs-studio/issues/6523).
- An effect, shader or theme file that includes itself, directly or through
  other files, no longer crashes OBS with a stack overflow: a file is not
  included again inside its own `#include`. An empty included file adds
  nothing; it was reported as "Could not open file". *All*, pending merge.
  Issue [#6524](https://github.com/obs-rust/obs-studio/issues/6524).
- An effect, shader or theme file with very deep nesting no longer crashes
  OBS with a stack overflow: long chains of `#define`, macro calls inside
  macro arguments, and nested `#if` blocks. `#if` also finds the value of a
  name through more than 32 defines. *All*, pending merge.
  Issue [#6500](https://github.com/obs-rust/obs-studio/issues/6500).
- `decompress_422()`, exported for plugins, now reads and writes only the
  rows of packed 4:2:2 (UYVY or YUY2) it is given. It read and wrote
  twice each row, so the last rows of a frame ran past the caller's
  buffers. Nothing in OBS calls it. *All*, 2026-10-30. Issue
  [#3031](https://github.com/obs-rust/obs-studio/issues/3031).
- An audio sample rate of 0 (a hand-edited profile, a plugin or a
  script) no longer crashes OBS with a divide by zero while it logs the
  audio settings; the audio reset fails with "Invalid audio parameters
  specified" in the log. A buffering above about 44 seconds is logged,
  and reported by `obs_get_audio_info2()`, as its real length instead of
  an overflowed number. *All*, 2026-10-31. Issue
  [#3272](https://github.com/obs-rust/obs-studio/issues/3272).
- A plugin or script that queues a task with a task type OBS does not
  know no longer hangs when it waits for the task, or loses it without a
  word when it does not: the call logs an error naming the type and
  returns without running the task. *All*, 2026-11-01. Issue
  [#3397](https://github.com/obs-rust/obs-studio/issues/3397).
- Quitting OBS or switching scene collections no longer crashes now and
  then while the Sources dock is torn down, when a source is destroyed
  at the same moment as its name label. *All*, 2026-11-01. Issue
  [#3450](https://github.com/obs-rust/obs-studio/issues/3450).
- Starting a recording or stream with an audio encoder whose plugin
  reports a sample rate of 0 no longer crashes OBS with a divide by zero
  while its audio lines up with the video; that audio waits for the
  video, or starts after it, without dropping any of its frames. *All*,
  2026-11-02. Issue
  [#3487](https://github.com/obs-rust/obs-studio/issues/3487).
- A plugin or script that sets a transition's manual time or torque with
  no transition no longer crashes OBS, and one that passes a source that
  is not a transition no longer changes that source; the call is ignored,
  as the other transition setters do. *All*, 2026-11-04. Issue
  [#3605](https://github.com/obs-rust/obs-studio/issues/3605).
- A plugin or script that queues a graphics task with no function no
  longer crashes OBS on its graphics thread: the empty task is skipped and
  the tasks queued after it still run. *All*, 2026-11-12. Issue
  [#4408](https://github.com/obs-rust/obs-studio/issues/4408).
- A plugin or script that asks about a source type with no ID (NULL), for
  its name, flags, defaults, properties or icon, or that creates a source
  with no ID, no longer crashes OBS; the type is not found, as with an
  unknown ID. *All*, 2026-11-10. Issue
  [#4606](https://github.com/obs-rust/obs-studio/issues/4606).
- A plugin or script that adds or removes a packet callback, or sets a
  reconnect callback, with no output (NULL) no longer crashes OBS; the
  call is ignored with a debug line, as the other output calls do. *All*,
  2026-11-12. Issue
  [#4754](https://github.com/obs-rust/obs-studio/issues/4754).
- A plugin or script that sets a scene item's bounds size with no size
  (NULL) no longer crashes OBS while holding the scene's lock; the call is
  ignored and logged, as the crop setter does. *All*, 2026-11-14. Issue
  [#4392](https://github.com/obs-rust/obs-studio/issues/4392).
- Quitting OBS with active audio sources in the Audio Mixer no longer
  risks a crash: a mixer control whose source is already gone at shutdown
  no longer reads the source's freed UUID. *All*, pending merge. Issue
  [#5809](https://github.com/obs-rust/obs-studio/issues/5809), upstream
  [obsproject/obs-studio#14262](https://github.com/obsproject/obs-studio/issues/14262).
- GPU timing of the per-source profiler (for example from a source
  profiler dock) no longer leaks memory on OpenGL, about four allocations
  per frame while it ran, and the profiler's timers are freed at exit.
  *Linux, macOS*, pending merge. Issue
  [#5892](https://github.com/obs-rust/obs-studio/issues/5892).
- Quitting OBS with a group in a scene no longer risks a crash: freeing a
  canvas no longer reads a group that releasing its scene had already
  freed. *All*, pending merge. Issue
  [#6439](https://github.com/obs-rust/obs-studio/issues/6439).
- A script or plugin that sets a scene item's blend mode to a value
  outside the seven modes (`obs_sceneitem_set_blending_mode(item, 99)`)
  no longer makes rendering read past the blend table: the item draws
  with Normal blending. *All*, pending merge. Issue
  [#6770](https://github.com/obs-rust/obs-studio/issues/6770).
- The QSV encoder on Linux (VA-API) no longer writes 7 bytes past the end
  of the surface list it allocates when an encode starts. *Linux*, pending
  merge. Issue [#6772](https://github.com/obs-rust/obs-studio/issues/6772).
- A plugin that asks `ms_get_obfuscated_func()` for a function name of
  128 bytes or more (or a NULL name) gets NULL instead of a copy past a
  stack buffer. *Windows*, pending merge. Issue
  [#6773](https://github.com/obs-rust/obs-studio/issues/6773).
- Captions on an HEVC output no longer read past the end of a video
  packet shorter than its start code and NAL header (an encoder plugin's
  empty or truncated packet): such a packet now gets no caption.
  *All*, pending merge. Issue
  [#6771](https://github.com/obs-rust/obs-studio/issues/6771).
- An HEVC stream or recording from an encoder that writes HRD parameters
  with a fixed picture rate (x265 with `hrd=1`, for example) now gets the
  right spatial segmentation and parallelism type in its `hvcC` record,
  which a decoder can use to choose its threads. *All*, pending merge.
  Issue [#7863](https://github.com/obs-rust/obs-studio/issues/7863).
- A Lua script that registers a source with an id a plugin already uses
  (`color_source`, `image_source`, ...), or with a type or flags OBS
  rejects, no longer corrupts memory and risks a crash at shutdown. The
  OBS log now says the source type was refused, and the plugin's source
  is still credited to the plugin, not the script. *All*, pending merge.
  Issue [#6507](https://github.com/obs-rust/obs-studio/issues/6507).
- Closing a scene collection, or reloading hotkeys, no longer stalls OBS
  when a hotkey has thousands of bindings: they are removed in one pass,
  not one at a time. A hotkey callback that rebinds another hotkey while
  its own bindings are removed no longer loses one of the new bindings.
  *All*, pending merge. Issue
  [#6516](https://github.com/obs-rust/obs-studio/issues/6516).
- Dragging a filter in the Filters dialog while a script, plugin or
  obs-websocket client removes a filter from the same source no longer
  risks a crash, and neither does a script or plugin that calls
  `obs_source_filter_set_index()` with an index past the last filter:
  such a move is ignored. *All*, pending merge. Issue
  [#6511](https://github.com/obs-rust/obs-studio/issues/6511).
- Windows Game Capture no longer crashes if converting or formatting the
  inject-helper paths or allocating its command line fails, or if growing
  the IPC log-pipe read buffer runs out of memory: both paths now bail out
  cleanly without dereferencing NULL or leaking buffers. *Windows*, pending
  merge. Issues [#7540](https://github.com/obs-rust/obs-studio/issues/7540),
  [#7541](https://github.com/obs-rust/obs-studio/issues/7541).
- Launching OBS as administrator on Windows (or from another working
  directory outside `bin\64bit`) no longer fails on startup with
  `Failed to find locale/en-US.ini`: Windows startup now sets the working
  directory to the executable's folder and falls back to executable-relative
  data lookups if the working directory changes later. *Windows*, pending
  merge. Issue [#7603](https://github.com/obs-rust/obs-studio/issues/7603).
- When two obs-websocket clients, plugins or scripts rename the same source
  or canvas at the same time, each rename event now carries its own old and new name;
  before, an event could carry a name of the other rename. *All*, pending
  merge. Issues [#7748](https://github.com/obs-rust/obs-studio/issues/7748),
  [#7768](https://github.com/obs-rust/obs-studio/issues/7768).
- A plugin that releases the last reference to an output from the output's
  own "reconnect" handler, or while that output is stopping, no longer hangs
  OBS or leaves the output running for good. *All*, pending merge. Issue
  [#7705](https://github.com/obs-rust/obs-studio/issues/7705).
- When two threads end the same output at the same moment, for example a stop
  and a lost connection, OBS no longer starts two shutdown threads and loses
  track of one. *All*, pending merge. Issue
  [#7903](https://github.com/obs-rust/obs-studio/issues/7903).
- A plugin may release the last reference to an output from a handler of any
  of its signals, and wait for the destroy queue there, without a crash or a
  hang. For plugin authors: when the last reference goes while another thread
  is still inside a call on the output, such as a stop, the release returns
  first and the output is destroyed soon after, on the destroy queue. *All*,
  pending merge. Issue
  [#7919](https://github.com/obs-rust/obs-studio/issues/7919).
- Stopping a stream or recording right after its connection dropped, while OBS
  still ends the old connection's encoding, always reports the stop. Before,
  outputs whose stop only sets a flag never did, and OBS stayed at "stopping".
  A plugin that answers late no longer causes a second "stop" signal. *All*,
  pending merge. Issue
  [#7927](https://github.com/obs-rust/obs-studio/issues/7927).
- A program or plugin that resets the audio (`obs_reset_audio()`,
  `obs_reset_audio2()`) while sources send audio no longer crashes: the
  reset waits for the audio packets already on their way, and a packet sent
  while the audio is closed is dropped. Before, a packet could read the
  freed audio output. *All*, pending merge. Issue
  [#7877](https://github.com/obs-rust/obs-studio/issues/7877).
- After the audio is reset to another sample rate or speaker layout (for
  example stereo to 5.1 in Settings > Audio), a source that keeps sending
  audio in its old format no longer crashes OBS: its next packet is converted
  to the new format. *All*, pending merge. Issue
  [#8195](https://github.com/obs-rust/obs-studio/issues/8195).
- Stopping a stream at the very moment its connection drops now stops it.
  Before, OBS could reconnect a few seconds later and go on streaming after
  the stop. *All*, pending merge. Issue
  [#7880](https://github.com/obs-rust/obs-studio/issues/7880).
- Stopping a stream in the instant after its connection dropped, before OBS
  begins to reconnect, or in the instant a reconnect succeeds, now stops it.
  Before, the stop was ignored and the stream reconnected or went on.
  *All*, pending merge. Issue
  [#8048](https://github.com/obs-rust/obs-studio/issues/8048).
- Renaming a hotkey or a scene item's show/hide hotkeys (ungrouping a
  group duplicates its items and renames theirs) while another thread
  removes hotkeys, for example while a source is destroyed, no longer risks
  reading or writing a freed hotkey: the name and description setters hold
  the hotkey lock. *All*, pending merge. Issue
  [#7945](https://github.com/obs-rust/obs-studio/issues/7945).
- A plugin that moves a scene with groups to another canvas
  (`obs_canvas_move_scene()`) no longer risks a deadlock with the renderer or
  with a move the other way: the groups move after the scene is unlocked, so
  the scene's lock is never held while the old canvas's other scenes are
  locked. *All*, pending merge. Issue
  [#8021](https://github.com/obs-rust/obs-studio/issues/8021).
- One way for OBS to hang is gone: listing all sources, as the audio mixer,
  scripts and obs-websocket do, no longer keeps other threads from using the
  list until it is done. *All*, pending merge. Issue
  [#8020](https://github.com/obs-rust/obs-studio/issues/8020).
- When two obs-websocket clients, plugins or scripts add to the same scene at
  the same time, every item gets its own id; before, two items could get the
  same one, and a request with that id reached only one of them. *All*,
  pending merge. Issue
  [#7765](https://github.com/obs-rust/obs-studio/issues/7765).
- When a script, an obs-websocket client or a dialog changes a video source
  again while OBS still applies the change before, the newer value stays;
  before, the source could write its older value over it, and OBS could read
  freed memory. *All*, pending merge. Issue
  [#8143](https://github.com/obs-rust/obs-studio/issues/8143).
- **A plugin's audio capture callback can add or remove callbacks.** When a plugin did that from inside the callback, for the same source, the audio of that source stopped for good and OBS could freeze. *All platforms*, pending merge. Issue [#7708](https://github.com/obs-rust/obs-studio/issues/7708).

### Security hardening

- **Stream secrets left out of the log.** When an SRT, RIST, MPEG-TS or
  custom FFmpeg output fails to connect or close, the log shows the server's
  address and port but no longer its passphrase, stream ID, user name and
  password, or stream key, so a log shared for help does not give them away.
  *All*, pending merge. Issue
  [#6932](https://github.com/obs-rust/obs-studio/issues/6932).
- **Settings private to their user.** OBS's settings folder, which holds
  stream keys, service sign-in tokens and the obs-websocket password, and a
  profiles folder moved elsewhere, are no longer readable by other users of
  the computer. Existing installs are fixed on their next start. Another
  account or a shared group that used to read OBS's settings or logs can no
  longer do so. *Linux, macOS, FreeBSD*, pending merge. Issue
  [#6526](https://github.com/obs-rust/obs-studio/issues/6526).
- **Scene collections load VST3 effects only from the VST3 folders.** A
  scene collection that names a VST3 effect this computer doesn't have no
  longer loads the module from the path saved in the collection unless that
  path is in a VST3 folder (the folders the plug-in list is built from). The
  filter stays empty, the log says why, and picking the effect again in the
  filter's properties loads it. *All*, pending merge. Issue
  [#6488](https://github.com/obs-rust/obs-studio/issues/6488).
- Malformed data from an RTMP server (a zero or negative chunk size, deep or
  broken AMF data, oversized fields) can no longer hang the stream, crash
  OBS or corrupt memory. *All*, 2026-10-11. Issues
  [#100](https://github.com/obs-rust/obs-studio/issues/100),
  [#102](https://github.com/obs-rust/obs-studio/issues/102),
  [#173](https://github.com/obs-rust/obs-studio/issues/173),
  [#209](https://github.com/obs-rust/obs-studio/issues/209), PRs
  [#115](https://github.com/obs-rust/obs-studio/pull/115),
  [#116](https://github.com/obs-rust/obs-studio/pull/116),
  [#188](https://github.com/obs-rust/obs-studio/pull/188),
  [#228](https://github.com/obs-rust/obs-studio/pull/228),
  [#230](https://github.com/obs-rust/obs-studio/pull/230),
  [#232](https://github.com/obs-rust/obs-studio/pull/232).
- obs-websocket closes a connection that sends deeply nested JSON or
  MessagePack before authentication, and OBS no longer crashes from it.
  *All*, 2026-10-13. Issue
  [#99](https://github.com/obs-rust/obs-studio/issues/99), PRs
  [#477](https://github.com/obs-rust/obs-studio/pull/477),
  [#497](https://github.com/obs-rust/obs-studio/pull/497),
  [#502](https://github.com/obs-rust/obs-studio/pull/502),
  [#503](https://github.com/obs-rust/obs-studio/pull/503).

- Rust graphics preserves separate C trigonometric calls on macOS and signaling
  NaN rounding on macOS/Windows. *macOS, Windows*, 2026-10-18.
  PR [#1398](https://github.com/obs-rust/obs-studio/pull/1398).
- Downloads and remote text requests no longer ask servers for brotli: what
  comes back can no longer reach a Brotli decoder with a public
  out-of-bounds write while the packaged libraries still carry it. *All*,
  2026-10-24. Issue
  [#2211](https://github.com/obs-rust/obs-studio/issues/2211), PR
  [#2213](https://github.com/obs-rust/obs-studio/pull/2213).
- The Windows, macOS and Flatpak packages bundle libsrt 1.5.7 and Mbed TLS
  3.6.7, and the Windows package curl 8.23.0: the public advisories in SRT,
  in the RTMPS certificate checks and in curl no longer apply. A build of
  these packages with an older libsrt or Mbed TLS stops at configure.
  *Linux, Windows, macOS*, 2026-10-25. Issues
  [#2372](https://github.com/obs-rust/obs-studio/issues/2372),
  [#1121](https://github.com/obs-rust/obs-studio/issues/1121),
  [#2374](https://github.com/obs-rust/obs-studio/issues/2374), PRs
  [#2427](https://github.com/obs-rust/obs-studio/pull/2427),
  [#2455](https://github.com/obs-rust/obs-studio/pull/2455).
- The Linux AppImage no longer bundles OpenSSL 1.1.1: Qt is built without
  its GSSAPI/SPNEGO auth delegate, so the base's krb5 libraries — the last
  thing that pulled in `libcrypto.so.1.1` — are not linked at all. *Linux*,
  2026-10-28. Issue
  [#2815](https://github.com/obs-rust/obs-studio/issues/2815), PRs
  [obs-studio-libs#25](https://github.com/obs-rust/obs-studio-libs/pull/25),
  [#2831](https://github.com/obs-rust/obs-studio/pull/2831).
- A crafted JPEG XR image (`.jxr`) whose width times height overflows
  32 bits no longer loads into an image source with a far smaller buffer
  behind it: OBS logs "WIC: unsupported image size" and the image fails
  to load. *Windows*, pending merge. Issue
  [#6499](https://github.com/obs-rust/obs-studio/issues/6499).
- **Scene collections load VST 2.x plug-ins only from the plug-in folders.**
  A VST 2.x filter whose saved plug-in path is outside the folders the
  filter's plug-in list comes from (or `VST_PATH` on Linux) no longer loads
  it: the filter stays empty, the log says why, and picking the plug-in
  again in the filter's properties loads it. On macOS, plug-ins in
  `~/Library/Audio/Plug-Ins/VST` now show up in that list. *All*, pending
  merge. Issue [#6488](https://github.com/obs-rust/obs-studio/issues/6488).

### Building from source

- Building with `-DENABLE_CORE_MODULES=OFF` works again: libobs no longer
  fails to compile a core module list that was never generated. *All*,
  pending merge. Issue
  [#2280](https://github.com/obs-rust/obs-studio/issues/2280);
  obsproject/obs-studio#14013.
- obs-nvenc-test builds again against nv-codec-headers master, whose new
  `dynlink_nvml.h` declares the same NVML types. *Linux, Windows*, pending
  merge. Issue [#2462](https://github.com/obs-rust/obs-studio/issues/2462);
  obsproject/obs-studio#14075.

## Development builds

- **Idle Dell capacity for member PRs.** Maintainers can opt in with
  `DELL_PR_ROUTING=on`; only same-repository PRs by verified active obs-rust
  members qualify. `MQ_PR_RESERVE` keeps queue capacity free, and uncertain
  eligibility or capacity stays hosted. Default off. *Linux CI*, 2026-11-19.
  Issue [#4896](https://github.com/obs-rust/obs-studio/issues/4896).

- **Fewer scene collection saves while editing.** Changes to scenes, sources and filters within half a second are written to disk once instead of once each, so quick edits no longer stop the window for a save every time. Closing OBS and switching, copying or exporting a scene collection still save at once. Issue [#7457](https://github.com/obs-rust/obs-studio/issues/7457).

- **Dated conversion tracker.** The README shows the libobs Rust percentage,
  source date and refresh workflow status beside the conversion graph, making
  a stalled tracker visible. *All*, 2026-11-08.
  Issue [#4086](https://github.com/obs-rust/obs-studio/issues/4086).

- **Cargo application command.** `uv run --script ci/native_build.py` builds and
  stages a Linux hybrid OBS development application with selectable profiles and
  plugin features, including default NVENC support and its capability helper.
  The `./native-build` shell shim was removed (GEN-005, #962); the module is the
  entry point.
  *Linux*, 2026-10-22. Issue [#1332](https://github.com/obs-rust/obs-studio/issues/1332),
  PRs [#1725](https://github.com/obs-rust/obs-studio/pull/1725),
  [#1772](https://github.com/obs-rust/obs-studio/pull/1772).
- **Explicit Qt SDKs for Cargo builds.** `OBS_QT_TARGET_PREFIX` and
  `OBS_QT_HOST_PREFIX` select the target Qt SDK and its host tools. Cargo resolves
  Qt Core, Gui and Widgets from the SDK's exported targets, validates the
  architecture, Qt version and CRT, and cross builds no longer fall back to
  host pkg-config. *Linux; Windows and macOS SDK resolution*, 2026-10-22.
  Issue [#1869](https://github.com/obs-rust/obs-studio/issues/1869).
- When the desktop's shortcut for an OBS hotkey uses a different key, the
  "other key" marker in Settings > Hotkeys is a link that puts the desktop's
  key in that row. It is offered only when the desktop's key reads exactly,
  so localized modifier names never produce a wrong key. *Linux (KDE, GNOME
  portal)*, 2026-10-25. Issue
  [#401](https://github.com/obs-rust/obs-studio/issues/401).
- On Windows, the service list and game capture list update from
  obsproject.com again, and YouTube API calls work. OBS's HTTP calls now ask
  only for compressions the bundled libcurl can decode (Windows' has no
  zlib), and still never brotli. *Windows; all platforms use the same rule*,
  2026-10-26. Issue [#2453](https://github.com/obs-rust/obs-studio/issues/2453).
- Downloads and remote text requests ask servers for Brotli again, so update
  checks, the service list and the API answers OBS fetches transfer
  compressed: the packaged Brotli is past CVE-2026-111497 (the AppImage
  bundles 1.2.1 and the Windows package links none). macOS keeps asking for
  gzip and deflate only, because it uses the system libcurl whose Brotli
  version this project does not pin. *AppImage, Windows; macOS keeps the
  stop-gap*, 2026-10-29. Issue
  [#2211](https://github.com/obs-rust/obs-studio/issues/2211), PR
  [#2906](https://github.com/obs-rust/obs-studio/pull/2906).
- Groundwork for an MCP server inside OBS that calls libobs directly, with no
  obs-websocket in between: the new `obs-mcp` crate answers the MCP handshake
  (`initialize`, `ping`, an empty `tools/list`) over newline-delimited
  JSON-RPC. It is not wired into the app yet, so nothing changes for users.
  *All platforms*, 2026-10-31. Issue
  [#3284](https://github.com/obs-rust/obs-studio/issues/3284), epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).
- Scene tools for the in-process MCP server: `scenes_list`, `scene_get_current`,
  `scene_set_current`, `scene_create` and `scene_remove`, each with a JSON
  Schema, behind a `SceneBackend` trait. The libobs binding is not wired yet,
  so nothing changes for users. *All platforms*, 2026-10-31. Issue
  [#3285](https://github.com/obs-rust/obs-studio/issues/3285), epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).
- Source tools for the in-process MCP server: `sources_list`, `source_create`,
  `source_set_settings`, `scene_item_set_visible` and `scene_item_set_transform`
  (position, scale, rotation), each with a JSON Schema, behind a
  `SourceBackend` trait. The libobs binding is not wired yet, so nothing
  changes for users. *All platforms*, 2026-10-31. Issue
  [#3286](https://github.com/obs-rust/obs-studio/issues/3286), epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).
- Output tools for the in-process MCP server: `record_start`, `record_stop`,
  `record_status`, `stream_start`, `stream_stop` and `stream_status` (status
  reports `active`, plus `duration_ms` and `bytes` where known), each with a
  JSON Schema, behind an `OutputBackend` trait. The libobs binding is not wired
  yet, so nothing changes for users. *All platforms*, 2026-10-31. Issue
  [#3287](https://github.com/obs-rust/obs-studio/issues/3287), epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).
- Screenshot tool and resources for the in-process MCP server: `screenshot`
  returns a PNG of a named source or the program output (optional width and
  height) as MCP image content, and `resources/list` / `resources/read` serve
  `obs://stats` (fps, CPU, dropped frames) and `obs://scenes` (the scene graph),
  behind `CaptureBackend` and `StatsBackend` traits. The libobs binding is not
  wired yet, so nothing changes for users. *All platforms*, 2026-10-31. Issue
  [#3288](https://github.com/obs-rust/obs-studio/issues/3288), epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).
- The in-process MCP server can now drive libobs: `ObsBackend` implements the
  scene, source, output, screenshot and statistics backends by calling libobs
  directly (program scene on output channel 0, scene items, `obs_output_*`,
  texrender screenshots, `obs_get_active_fps`). It sits behind the `libobs`
  feature and is not wired into the app yet, so nothing changes for users.
  *All platforms*, 2026-10-31. Issues
  [#3301](https://github.com/obs-rust/obs-studio/issues/3301),
  [#3304](https://github.com/obs-rust/obs-studio/issues/3304),
  [#3306](https://github.com/obs-rust/obs-studio/issues/3306),
  [#3308](https://github.com/obs-rust/obs-studio/issues/3308), epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).
- `obs-studio-rust --mcp` starts libobs in the process and serves the MCP
  tools and resources over stdin/stdout (logs on stderr, clean exit when stdin
  closes), and the repo's `.mcp.json` registers it as the `obs` server for
  Claude Code and clud. Build with `--features bundled-native`; see
  `docs/rust-port/mcp.md`. *All platforms*, 2026-10-31. Issue
  [#3289](https://github.com/obs-rust/obs-studio/issues/3289), epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).
- `obs-studio-rust --mcp` now starts libobs like the application: it resets
  video (graphics module `libobs-opengl`, or `OBS_MCP_GRAPHICS_MODULE`) and
  audio, loads the plugin modules (`OBS_MCP_MODULE_BIN`, `OBS_MCP_MODULE_DATA`,
  `OBS_MCP_DATA_PATH`, or an install next to the binary) and creates the
  `simple_file_output` and `simple_stream` outputs, so `screenshot`,
  `record_start` and `record_stop` work; `--record-dir <DIR>` picks where
  recordings go. A step that fails (no display, no plugin) becomes a clear MCP
  error instead of a crash. *All platforms*, 2026-10-31. Issues
  [#3317](https://github.com/obs-rust/obs-studio/issues/3317),
  [#3312](https://github.com/obs-rust/obs-studio/issues/3312), epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).
- The MCP server can put sources on screen: `scene_item_add`,
  `scene_items_list` (item id, source, visibility, transform) and an optional
  `scene`/`position` on `source_create`; `scene_item_set_visible` and
  `scene_item_set_transform` take the listed `item` id. The first scene made
  while no program scene is set becomes the program scene, and `screenshot`
  adds a `{width, height, source}` text item and documents its alpha channel.
  *All platforms*, 2026-10-31. Issues
  [#3338](https://github.com/obs-rust/obs-studio/issues/3338),
  [#3339](https://github.com/obs-rust/obs-studio/issues/3339), epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).
- `obs-studio-rust --mcp` logs a missing audio subsystem to the OBS log as a
  warning (`obs-mcp: cannot start audio ...; continuing without audio`)
  instead of printing it to stderr, and keeps running with video. Other
  startup failures still go to stderr. *All platforms*, 2026-11-02. Epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).
- `obs-studio-rust --mcp` still records when libobs cannot open its audio
  mixer: the AAC encoder reads a silent audio output at 48 kHz stereo instead,
  so `record_start` writes a file with video and a silent track rather than
  failing. The `ffmpeg_muxer` output now takes its channel count from its audio
  encoder instead of the global mixer, which it dereferenced while null.
  *All platforms*, 2026-11-02. Follows
  [#3491](https://github.com/obs-rust/obs-studio/pull/3491), epic
  [#3283](https://github.com/obs-rust/obs-studio/issues/3283).

- **Silent volume meters look right.** A meter whose source has not made a sound shows its colored bars and one dB scale that follows the size of the mixer. It used to stay black, with old scales piled up after a resize. Tested on Linux; the report was from Windows and is not confirmed there yet. *All platforms*, 2026-12-24. Issue [#7593](https://github.com/obs-rust/obs-studio/issues/7593).

- **Control socket** (#4456): private Unix MCP endpoint, `--mcp-attach` stdio proxy,
  and an in-app frontend module that controls the existing OBS instance.

- **Lighter GPU flame graph.** The live GPU flame graph no longer makes the whole GPU window lay itself out again 10 times per second while its height stays the same, and it does no work while collapsed. Issue [#7456](https://github.com/obs-rust/obs-studio/issues/7456).

- **GPU window keeps your choice and selection.** The GPU status window refreshes once per second. A refresh no longer resets the split-GPU dropdowns while one is open, which could save a different GPU than the one you highlighted, and it no longer clears the text you selected in the log excerpt. *All platforms*, 2026-12-23. Issue [#7456](https://github.com/obs-rust/obs-studio/issues/7456).

- **Lighter GPU window.** The GPU status window no longer builds the rows of its four cards again once per second. It keeps them and sets only the new values. *All platforms*, 2026-12-24. Issue [#7456](https://github.com/obs-rust/obs-studio/issues/7456).

- **Faster project saves.** Saving a scene collection holds up the window for less time: the JSON text of 200 sources takes about a quarter of the time it took. The file is the same, byte for byte. *All platforms*, 2026-12-24. Issue [#7457](https://github.com/obs-rust/obs-studio/issues/7457).

- **Typed control client and probe** (#4457): fluent Rust socket client and
  `ci/vcam_av_sync.py --transport mcp` with automatic fallback when the websocket
  service is absent, bounded capture shutdown, typed waits and probe cleanup.

- **Windows control pipe** (#4455): MCP attachment on Windows reaches the server
  over a named pipe (`\\.\pipe\obs-rust-control` by default) with the same
  newline JSON-RPC as Unix sockets; attachment works instead of returning an
  unsupported error, and stdio stays supported.

- MCP: `./mcp` builds and launches an isolated libobs-enabled control server, automatically provisioning the native SDK on NixOS (#4507).

- MCP: `./mcp` builds and locates EGL graphics, Virtual Camera/virtual mic, FFmpeg media/AAC and x264 runtime modules automatically (#4521).

- **Bounded automatic conflict retries.** AI rebases wait six hours before retrying an unchanged PR, preserve capacity recovery, and limit attempts to three per sweep and six per hour. Issue [#5497](https://github.com/obs-rust/obs-studio/issues/5497).

- **A reconnect waits for the last stream to finish stopping.** With Automatically Reconnect on, an SRT or RIST stream whose encoders took longer to stop than the Retry Delay (for example while encoding lags) never reconnected and stayed "Reconnecting" until stopped by hand; the reconnect now waits for the stop to finish and then starts the stream again (upstream obsproject/obs-studio#14326). *All*, pending merge. Issue [#6685](https://github.com/obs-rust/obs-studio/issues/6685).

- **Less CPU for outputs of the same size.** When several software encoders or raw video outputs ask for the same size and pixel format, OBS scales each frame once for all of them instead of once each. Issue [#6563](https://github.com/obs-rust/obs-studio/issues/6563).

- **Delay preserve keeps every packet through a reconnect.** With "Preserve cutoff point when reconnecting", a delayed packet that came due just as a reconnect began was dropped; the output is now marked reconnecting before its capture ends (an intentional difference from upstream OBS). Issue [#5722](https://github.com/obs-rust/obs-studio/issues/5722).

- **Lower camera and live-stream decode latency.** Windows video capture, Linux V4L2 cameras and unbuffered network Media Sources decode with slice threads and low delay instead of frame threads, which held back one frame per thread (66-266 ms at 60 fps). With buffering off, Linux V4L2 cameras skip queued raw and MJPEG frames to show the newest picture. H.264 keeps its decode order. Issue [#6564](https://github.com/obs-rust/obs-studio/issues/6564), PR [#6753](https://github.com/obs-rust/obs-studio/pull/6753).
- **Media Source stop and seek act at once.** Stopping or seeking a playing Media Source (and stinger transitions) no longer waits up to 200 ms for the playback thread to finish its sleep before the next frame; a seek shows its frame right away instead of at the old next frame. Issue [#6564](https://github.com/obs-rust/obs-studio/issues/6564).

- **Text (FreeType 2) font setup overlaps startup on Linux.** fontconfig's config load and font-cache scan now start on a background thread when the plugin loads, instead of blocking the first text source while the scene collection loads. Issue [#6577](https://github.com/obs-rust/obs-studio/issues/6577).

- **Unfinished Hybrid MP4/MOV recordings keep their frame times.** When OBS or the computer stops before a recording is finalized and the encoder had skipped a frame, the frames after it in that fragment had a wrong time, or all the same one. Issue [#7473](https://github.com/obs-rust/obs-studio/issues/7473).

- **High-refresh Wayland screen capture shows the newest frame.** On a 120-240 Hz display captured into a 60 fps canvas, PipeWire screen capture drew a frame one or two compositor frames old on every tick (+8 to +33 ms); once the source is sustained faster than the output, each tick now draws the newest frame. *Linux*. Issue [#6567](https://github.com/obs-rust/obs-studio/issues/6567).
- **A slow desktop portal no longer removes screen captures.** When the desktop portal did not answer while OBS started, OBS showed no window for 25 seconds. It then loaded the scenes without their PipeWire screen captures, and said that a plugin was missing. It now waits at most one second, keeps the captures, and starts them with their saved screen when the portal answers. *Linux*, pending merge. Issues [#7792](https://github.com/obs-rust/obs-studio/issues/7792), [#7791](https://github.com/obs-rust/obs-studio/issues/7791).
- **10-bit Wayland screen capture works without DMA-BUF.** When the compositor sent 10-bit frames in shared memory, OBS dropped every one of them and the source stayed empty. The log had the warning "a buffer does not hold a … XBGR2101010 frame". *Linux*, pending merge. Issue [#7811](https://github.com/obs-rust/obs-studio/issues/7811).
- **A slow desktop portal delays the first window and the Appearance settings less.** OBS asks the portal whether the desktop uses high contrast when it applies a theme, and when the Appearance page of Settings opens. A portal that did not answer blocked OBS for 25 seconds or more each time. Each check now waits at most half a second, and the page asks once instead of once for each base theme. *Linux and FreeBSD*, pending merge. Issue [#7791](https://github.com/obs-rust/obs-studio/issues/7791).

- **Lower NVENC latency without lookahead.** NVENC now waits for one mini-GOP (B-frames + 3 frames) before reading output instead of the whole surface ring, cutting 50-100 ms of encoder delay at the default 2 B-frames and more on UHQ; lookahead keeps the full ring. Issue [#6572](https://github.com/obs-rust/obs-studio/issues/6572).

- **The Portrait / Landscape Canvas dock can be made low.** Its settings scroll, so the dock no longer squeezes the main preview, and choosing Independent Vertical Scenes no longer makes the window higher than the screen. On Wayland its preview also stays in the dock when OBS starts with the dock open and when you move the edge of the dock; it used to cover the Scenes list. *All platforms*. Issue [#7665](https://github.com/obs-rust/obs-studio/issues/7665).

- **The portrait preview no longer covers other docks on Wayland.** With the Portrait / Landscape Canvas dock in a tab next to another dock, its preview stayed on top when you clicked the other tab and hid what was there, for example the Controls buttons. *Linux (Wayland)*. Issue [#7665](https://github.com/obs-rust/obs-studio/issues/7665).

- **Browser source in the AppImage.** The Linux x86_64 AppImage ships the browser source (Chromium 156, like the .deb and the Flatpak), so overlays and alert boxes work without another package. The download grows from about 113 MB to 270 MB. *Linux (AppImage)*, pending merge. Issue [#1865](https://github.com/obs-rust/obs-studio/issues/1865).

- **Hybrid MP4/MOV recordings finish with less work.** At stop and at a file split, the muxer reserves its final index once and writes it in blocks, and each fragment's header is built once in a buffer that is kept, instead of twice in a new one. The files are the same byte for byte. Issue [#7454](https://github.com/obs-rust/obs-studio/issues/7454).
- **Hybrid MP4/MOV recordings leave nothing behind.** Each recording left a callback that ran for every packet of all later recordings until OBS was closed or the recording output was created again. *All platforms*, pending merge. Issue [#8199](https://github.com/obs-rust/obs-studio/issues/8199).
- **Animated GIFs decode once and mask-filter uploads only on frame change.** Animated GIFs are decoded once into the frame cache instead of being decoded a second time on the first playback loop; the decoder and compressed file stay alive until free() so the allocation count matches the C. The mask filter uploads the texture only when a frame actually changes, not 60 times a second. Issue [#7452](https://github.com/obs-rust/obs-studio/issues/7452).


- **The PipeWire audio input no longer crashes with large packets.** With PipeWire 1.6, OBS crashed when an audio input used the native PipeWire capture and the server handed over more than 128 frames at once, for example with `clock.force-quantum` set. The AppImage, which ships an older PipeWire, did not crash. *Linux*. Issue [#7669](https://github.com/obs-rust/obs-studio/issues/7669).

- **Audio monitoring no longer stays on the wrong device after a badly timed unplug.** When the chosen monitoring device was removed just as a source's monitoring started, the sound could play on the default device without a warning, and stay there after the chosen device was back. OBS now notices, says so in the log, and returns to the chosen device. *Linux, FreeBSD*, pending merge. Issue [#7931](https://github.com/obs-rust/obs-studio/issues/7931).

- **Audio monitoring recovers when the sound server ends its stream.** On Linux and FreeBSD, when PulseAudio or PipeWire ended only the monitoring stream (for example the fallback stream opened after the chosen device was unplugged), monitoring stayed silent until the device came back or was selected again. OBS now opens the stream again with the next audio, at most once per second. *Linux, FreeBSD*, pending merge. Issue [#4753](https://github.com/obs-rust/obs-studio/issues/4753).

- **Volume meters are right again with Noise Suppression.** Since the betas of 2026-12-13, the meter of a source with a Noise Suppression filter could jump to 0 dB and show clipping on every channel but the first, for example with some USB microphones. The sound itself was not affected. Issue [#7663](https://github.com/obs-rust/obs-studio/issues/7663).

- **No leftover monitoring streams on the sound server.** On Linux and FreeBSD, when OBS replaced its audio monitoring stream before PulseAudio or PipeWire had finished creating it (for example when a dock added several outputs at once), the old stream stayed in the sound mixer, paused, until monitoring stopped. It now ends as soon as the server has created it. *Linux, FreeBSD*, pending merge. Issue [#7639](https://github.com/obs-rust/obs-studio/issues/7639).

- **Changing the video settings no longer loses work meant for the graphics thread.** When OBS restarted its video (new resolution, frame rate or profile) while a plugin had just handed a task to the graphics thread, that task was thrown away: a plugin waiting for it hung for good, and a window capture, monitor capture or NVIDIA filter removed at that moment was never cleaned up. The tasks now wait for the new graphics thread and run once, in order; tasks still left when OBS closes run before the plugins are unloaded (#7953).
- **A plugin can no longer hang OBS at the very end of closing.** When a source was still alive after the video had shut down, and its plugin waited for a graphics task while the source was removed, OBS never finished closing. Such a task is refused now, with a warning in the log. None of the plugins that come with OBS do this. *All platforms*, pending merge. Issue [#7995](https://github.com/obs-rust/obs-studio/issues/7995).
- **The log says why a plugin waits for the graphics thread.** When a plugin waited for a graphics task before the video had started, or after starting it had failed, OBS could hang without a word. The wait is the same as before, but the log now has a warning. *All platforms*, pending merge. Issue [#7995](https://github.com/obs-rust/obs-studio/issues/7995).

- **The monitoring device list in Settings is filled again.** Since 1.1.1 betas of 2026-12-15, Settings > Audio showed an empty Monitoring Device list unless the Advanced page had been opened first. On Windows, "Disable Windows audio ducking" showed as off there and its change was not saved. The Network options on the Advanced page are locked again during a stream or recording, also when the Output page was not opened. Issue [#7661](https://github.com/obs-rust/obs-studio/issues/7661).

- **Showing, hiding or duplicating a scene item no longer races a transition change.** When a script, a hotkey or an obs-websocket client showed or hid a scene item, or duplicated its scene, while another thread replaced or removed that item's show or hide transition, OBS could free the transition while it was still starting or being copied, and crash. The transition is now held for as long as it is used. (#7783)

- **Removing a scene while something else uses it no longer crashes.** When a scene of an extra canvas was removed or destroyed on one thread while another renamed it, asked for its size or closed the canvas, OBS could crash or keep a removed scene in the canvas's list. Upstream OBS has the same problem. *All platforms*, pending merge. Issues [#7742](https://github.com/obs-rust/obs-studio/issues/7742), [#7743](https://github.com/obs-rust/obs-studio/issues/7743), [#7744](https://github.com/obs-rust/obs-studio/issues/7744).

- **Closing an extra canvas while one of its scenes is drawn or edited no longer freezes OBS.** A scene asks its canvas for its size, and that question could be the last thing keeping the canvas alive. OBS then destroyed the canvas in the middle of drawing or grouping, and froze or crashed. It also froze when a source gave up the last reference to a canvas while it was drawn. Upstream OBS has the same problem. *All platforms*, pending merge. Issue [#7763](https://github.com/obs-rust/obs-studio/issues/7763).

- **Removing a group can no longer freeze OBS against another change in the same canvas.** When a group was removed or moved to another canvas, OBS locked the canvas's list first and then each scene in it. A plugin or script that worked inside a scene and asked for a source took the same two locks the other way round, and both could wait forever. We know of no report of such a freeze. Upstream OBS has the same problem. *All platforms*, pending merge. Issue [#7980](https://github.com/obs-rust/obs-studio/issues/7980).

- **Changing the video settings also resets private canvases.** A canvas that a plugin created with `obs_canvas_create_private()` kept its old, freed video after a change of resolution or frame rate, and OBS could crash when the plugin used it. Upstream OBS has the same problem. *All platforms*, pending merge. Issue [#7847](https://github.com/obs-rust/obs-studio/issues/7847).

- **A silent desktop portal no longer delays the start by 25 s for the sleep inhibitor.** When the xdg-desktop-portal owned its name but did not answer (for example on a heavily loaded host), OBS waited 25 s before the main window appeared, just to find the portal's sleep inhibitor. It now waits at most 0.5 s, uses the session inhibitors instead, and logs which call got no answer. *Linux, FreeBSD*, pending merge. Issue [#7791](https://github.com/obs-rust/obs-studio/issues/7791).
- **A silent desktop portal no longer delays the start by 25 s for the sleep inhibitor.** When the xdg-desktop-portal owned its name but did not answer (for example on a heavily loaded host), OBS waited 25 s before the main window appeared, just to find the portal's sleep inhibitor. It now waits at most 0.5 s and logs which call got no answer. Outside a Flatpak it then uses the session inhibitors; in a Flatpak, where only the portal may inhibit, it keeps the portal, so one that starts late still prevents sleep. *Linux, FreeBSD*, pending merge. Issue [#7791](https://github.com/obs-rust/obs-studio/issues/7791).
- **Audio monitoring no longer falls silent for good after another source stopped being monitored.** When the only monitored source was removed at the moment another one started monitoring, OBS could lose the part that opens a broken monitoring stream again, so the new source stayed silent after the sound server ended its stream or its sound device was unplugged. *Linux, FreeBSD*, pending merge. Issue [#7905](https://github.com/obs-rust/obs-studio/issues/7905).

- **No monitoring stream comes back while monitoring stops.** When a sound device was plugged in or removed at the moment a source's audio monitoring stopped, OBS could open a new stream for the monitor it was already removing, which could crash it. *Linux, FreeBSD*, pending merge. Issue [#7866](https://github.com/obs-rust/obs-studio/issues/7866).
- **Turning audio monitoring off always turns it off.** When a source's monitoring was switched off while it was still starting (for example in the mixer and by an obs-websocket client at the same time), the source could stay audible, and OBS could later crash when a sound device changed. The last setting wins now, also when monitoring is switched on while it stops. *All platforms*, pending merge. Issue [#7982](https://github.com/obs-rust/obs-studio/issues/7982).
- **Saving a scene collection while a source is being destroyed no longer crashes.** When a script or plugin released the last reference to a source while OBS saved the scene collection, or did it in the save's own callback, OBS could save the source from memory that was already freed. The save now keeps every source it saves alive, and leaves out one that is already being destroyed. Listing the sources from a script or plugin that destroys them meanwhile is safe too. Looking a source up stays fast with many sources. *All platforms*, pending merge. Issue [#7702](https://github.com/obs-rust/obs-studio/issues/7702).
- **Saving a scene while items are added to it no longer crashes.** When a script or plugin saved a scene (`obs_save_source`) while another thread added items to it, the save could free the scene's saved hotkey bindings while the new item was still reading them, and OBS could crash. The save now swaps the bindings under the hotkey lock, and adding an item keeps its own reference while it reads them. Upstream OBS has the same problem. *All platforms*, pending merge. Issue [#8421](https://github.com/obs-rust/obs-studio/issues/8421).
- **Removing a source's last filter no longer blanks it for a frame.** When the last filter of a source was removed while the source was being drawn, that frame could show nothing where the source should be, and a script or plugin counting the filters at that moment got the old count. The draw and the count now wait for the change to finish. *All platforms*, pending merge. Issue [#7746](https://github.com/obs-rust/obs-studio/issues/7746).
- **A manual event releases every thread waiting on it.** When two or more threads waited on the same manual `os_event_t` (`OS_EVENT_TYPE_MANUAL`), one `os_event_signal()` woke only one of them, and the others slept on although the event stayed signalled. Now all of them return, as on Windows. Automatic events still release one waiter per signal. *Linux, macOS, FreeBSD*, pending merge. Issue [#7860](https://github.com/obs-rust/obs-studio/issues/7860).
- **The replay buffer no longer hangs on a packet past its limit on its own.** A keyframe or frame larger than the replay buffer's maximum size, or one more than its maximum time after the newest buffered keyframe, made OBS drop packets forever: the replay buffer stopped, a recording or stream on the same encoder got no more packets, stopping waited forever and one CPU core stayed busy. The buffer now keeps the group of frames such a packet belongs to, so a saved replay still starts at a keyframe, and a keyframe past the limit starts a fresh buffer. Upstream OBS has the same problem. *All platforms*, pending merge. Issue [#8028](https://github.com/obs-rust/obs-studio/issues/8028).
- **OBS closes while it offers or downloads an update.** When Windows shut down or signed out while the "New update available" dialog was open, OBS hung and Windows ended it. The next start showed "Crash Detected", offered the update again, and so on at every start. Closing OBS during an update download also froze it until the download was done. OBS now closes at once, installs nothing, and offers the update again at the next start. Upstream OBS has the same problem with the dialog. *All platforms, mostly Windows*, pending merge. Issue [#8381](https://github.com/obs-rust/obs-studio/issues/8381).
- **The taskbar overlay no longer crashes OBS when Windows cannot create its COM object or convert its icon.** OBS keeps running and leaves the overlay unchanged, and releases the taskbar object exactly once on every return path. *Windows*, pending merge. Issue [#7872](https://github.com/obs-rust/obs-studio/issues/7872).
- **Stopping an HLS stream sends the end of it.** When the upload was behind, OBS threw away what was still queued at the stop and reported success. It now goes on writing for up to 5 seconds, and reports an error if the end was lost. A recording that shares the encoder no longer waits for the stream to stop. *All platforms*, pending merge. Issue [#8440](https://github.com/obs-rust/obs-studio/issues/8440).
- **Two audio resets at the same time no longer hang or crash OBS.** When two threads, for example of plugins, called `obs_reset_audio2()` together, both freed and opened the core's audio. The second call now waits for the first, as it does for video. *All platforms*, pending merge. Issue [#7715](https://github.com/obs-rust/obs-studio/issues/7715).
- **Changing the video settings no longer races an output start or reconnect.** A video reset could pass its checks while an output was between idle and starting, or while a delayed or reconnect start was preparing to use the current video, and free the video that output was about to use. The reset now checks for active video again after checking outputs. Output starts take the reset lock only for admission (revalidating the gates and publishing `starting` before plugin work) and publication (taking the frame baseline or clearing `starting`), not through stopping waits, end-thread joins, encoder initialization, plugin starts or graphics acquisition, so a reset sees `starting` and is refused without serializing unrelated outputs or reopening the start/reconnect race; a delayed start from the public start runs its prior join outside the lock and revalidates the output under it before initializing encoders. Upstream OBS has the same problem. *All platforms*, pending merge. Issue [#8049](https://github.com/obs-rust/obs-studio/issues/8049), PR [#8092](https://github.com/obs-rust/obs-studio/pull/8092).

- **Long MP4/MOV recordings keep their full track duration.** In a recording whose track lasts more than 2^32 timescale units (about 20 hours of 59.94 fps video or 24.9 hours of 48 kHz audio), the `mdhd` track header held only the low 32 bits of the duration. Players that read it could show the wrong length or seek to the wrong place. The full duration is written now. *All platforms*, pending merge. Issue [#7875](https://github.com/obs-rust/obs-studio/issues/7875).
- **Audio stays in sync after an encoder stall.** When an audio encoder took longer than about 1.4 seconds for one call, OBS lost audio without a message, and all later audio of the stream or recording was too early by that much. The lost part is now silent, the audio after it is at its right place, and the log has a warning. *All platforms*, pending merge. Issue [#8173](https://github.com/obs-rust/obs-studio/issues/8173).
- **The fixed preview zoom says which pixels it counts.** At a fixed zoom the preview scaling box showed an unqualified size such as "Scaled (960x540)", while the preview is drawn in the screen's device pixels, so on a monitor with display scaling it looked smaller than the size suggested. The box now reads "Scaled (960x540 device pixels)", and the box and the zoom percentage explain in a tooltip that 100% puts one canvas pixel on one device pixel. The preview itself and the saved zoom are unchanged. *All platforms*, pending merge. Issue [#7801](https://github.com/obs-rust/obs-studio/issues/7801).
- **Closed previews and projectors no longer use graphics memory on X11.** Every closed preview, projector or Studio Mode program view kept its window buffers until OBS exited. *Linux with X11*, pending merge. Issue [#8041](https://github.com/obs-rust/obs-studio/issues/8041).
- **Settings opens faster.** The widgets of the Stream, Output, Audio and Advanced pages are built when a page is first used instead of every time Settings opens. The first visit of these pages takes longer instead. *All platforms*, pending merge. Issue [#7797](https://github.com/obs-rust/obs-studio/issues/7797).
- **The "Automatically remux to mp4" setting says when it records as mkv.** In the Simple output mode with the MP4 or MOV format, "(record as mkv)" was missing after the Output page of Settings had been opened. *All platforms*, pending merge. Issue [#8182](https://github.com/obs-rust/obs-studio/issues/8182).
