# GPU acceleration status light

OBS-Studio-Rust shows a light in the status bar that says whether video is
rendered on a hardware GPU (obs-rust/obs-studio#846). Clicking it opens a
dialog that explains the state and lists likely causes. The same state is
logged at startup and returned by obs-websocket as `GetStats.gpuAcceleration`.

| Light | Meaning |
|---|---|
| Green | OBS renders on a hardware GPU (any vendor: the driver is bound and the active adapter confirms it). |
| Yellow | No GPU was found and OBS renders in software (llvmpipe, softpipe, Microsoft Basic Render Driver, SwiftShader). Expected on a VM or headless machine. |
| Red | A GPU (NVIDIA, AMD or Intel) is present but OBS renders in software, graphics initialization failed, or frames are over budget. |

**Frame budget.** Once a second the frontend samples libobs' one-second
average frame time (`obs_get_average_frame_time_ns`). The light compares
the **median** of the last 15 samples with the frame interval and ignores
frame timings until it has at least 5 samples, so one slow second (for
example right after launch) does not turn it red (#929). Frames over budget are red.

**Crash notice (#8331).** On Mesa's llvmpipe the dialog and the startup log also say
that it can crash OBS in rare cases. That is a bug in Mesa (#8306), which OBS cannot
see coming, so the notice follows the renderer. `GetStats.gpuAcceleration` has it as
`notice` (`text`, `key`, `args`, or `null`). No Mesa version has the fix yet; once one
has, `Report::notice()` should leave it out from that version on.

![The GPU dialog on llvmpipe with the crash notice](images/gpu-status-llvmpipe-notice.png)

**Adapter.** The adapter is the renderer OBS actually uses: `GL_VENDOR` and
`GL_RENDERER` on OpenGL, and the active DXGI adapter on Direct3D 11. It is
not `gs_get_device_name()`, which only names the API (`OpenGL`).

**Label (#1025, #6895, #6901).** The light has a text next to its dot, and the dot keeps
the color above. On multi-GPU systems the prefix adapts automatically from runtime
`GpuCapabilities` (`iGPU:` / `dGPU:` on hybrid systems, or `GPU0:` / `GPU1:` when two
discrete GPUs are present):

| Label | When |
|---|---|
| `GPU: 37%` / `dGPU: 37%` / `iGPU: 37%` | OBS renders on a hardware GPU and a source reads it. The percent is the whole adapter, as Task Manager or nvtop show it. |
| `GPU: n/a` | No source reads the render GPU (the tooltip says so), or graphics initialization failed. |
| `CPU rendering` | OBS renders in software. A GPU that OBS does not use can show 0 %, so the label shows no percent. |

Hovering the status bar button displays a capability-driven 1 Hz rich tooltip (active GPU
name, OBS vs. other share where available, active engines, VRAM usage and budget warning,
multi-GPU summary, and idle-dGPU advisory when OBS runs on an iGPU while a dGPU is idle).

On an RTX 3060 (NVML), and on the same machine forced onto llvmpipe
(red, because a GPU is present):

![Status bar label GPU: 21% with a green dot](images/gpu-usage-label-hw.png)

![Status bar label CPU rendering with a red dot](images/gpu-usage-label-sw.png)

On an M1 Max (IOKit) under a Metal compute load:

![Status bar label GPU: 99% with a green dot on macOS](images/gpu-usage-label-macos.png)

The sources, in order: NVML for NVIDIA (#1021), then amdgpu's
`gpu_busy_percent` on Linux (#1024), on macOS IOKit's
`Device Utilization %` of the render GPU's `IOAccelerator` (#1026; the
key is not documented, and an M1 Max has it), and on Windows the PDH
`GPU Engine` counters of the render GPU's DXGI LUID (#1022), as Task
Manager reads them, for every vendor. NVML cannot find the GPU on Windows
yet (it needs the LUID as a PCI address), so PDH reads NVIDIA there too.
The thread `obs-gpu-usage`
reads the source once a second, so the UI thread never waits for one.
`GetStats.gpuAcceleration` has the same reading as `usage` (`percent`,
`source`, or `null`) and the label as `readout`.

**Slow sources (#1022).** After a slow sample the thread pauses 9 times
as long as the sample took (at least 1 s, at most 30 s), so sampling takes
at most about a tenth of its time; the next fast sample gives 1 s again. A
reading older than 3 pauses is not shown: the label is `GPU: n/a` and the
tooltip says the reading is late. A source that takes more than 2 s three
times in a row is not asked again in that session, and the OBS log says so
once with its times; the next source answers instead.

**No share of OBS.** #1004 put OBS's own share in the tooltip. NVML's
per-process samples do not give one: on the RTX 3060 above, an OBS that
rendered 4K at 25 fps the whole time had no sample in 4 of 7 two-second
windows, and 45 % in one while the device average was 20 %
(`nvidia-smi pmon` reads the same values). The label shows the whole GPU
only until a source gives a share that adds up.

An earlier mockup of the dialog for a machine with no GPU (the styling is approximate). Since #1005 that case is yellow, not red; a GPU OBS can't use is red:

![Status bar light, dialog and startup log in the red state](images/gpu-status-red.png)

## Multi-GPU Inspector & Live GPU Flame Graph (#6893, #6878)

Clicking the status bar button opens a single-instance, non-modal **Multi-GPU Inspector**
(`OBSGpuStatusDialog`) that refreshes at 1 Hz only while shown (`showEvent`/`hideEvent`,
zero background work when closed). Every card, engine bar, scope note, and role badge is
driven strictly from runtime `GpuCapabilities` with zero OS `#ifdef`s in the frontend or
core business logic.

On Linux with an NVIDIA GeForce RTX 2080 Ti (OpenGL 3.30, NVML 595.99.02), showing live
system GPU utilization, VRAM attribution (`OBS: 137 MB`), active engines, top GPU
consumers, and the default-collapsed Live GPU Flame Graph:

![Multi-GPU Inspector dialog on an RTX 2080 Ti with live NVML telemetry and collapsed Live GPU Flame Graph](images/gpu-inspector-dialog.png)

Expanding **Live GPU Flame Graph** activates a ref-counted live GPU pass consumer in
`SourceProfiler` (#6900, #6902) and compacts the upper GPU summary. The custom-`QPainter`
icicle graph renders real non-blocking per-pass GPU timings (`Canvas Composite`,
transitions, `Scene`, sources, nested filters, `Display Render`, parallel `Hardware Encode`
lane, and conditional #6894 `Cross-Adapter Transfer` lane) with `Pause`, `60f Avg` EMA
smoothing, click-to-zoom subtree inspection, and per-bar VRAM attribution:

![Live GPU Flame Graph expanded inside the Multi-GPU Inspector showing real OpenGL per-pass GPU timings on an RTX 2080 Ti](images/gpu-flame-graph.png)

Collapsing the accordion, hiding, or closing the dialog immediately releases the live GPU
profiler consumer (`consumers: 0, active: false`), restoring **0% GPU pass timer overhead**
(never persisted across restarts per #5956).

### Platform backends & non-blocking GPU timers

All OS, driver, and vendor APIs live behind `GpuTelemetryBackend`
(`rust/obs-gpu-status/src/platform/{windows,linux,macos}.rs`) and the graphics backends:

| Platform | Telemetry backend (non-admin) | Non-blocking GPU pass timers |
|---|---|---|
| **Windows (#6896)** | Multi-LUID PDH `\GPU Engine(*)` per-engine & self/top-N PIDs, DXGI `QueryVideoMemoryInfo` budget, `D3DKMTQueryStatistics` fallback | `libobs-d3d11` `D3D11_ASYNC_GETDATA_DONOTFLUSH` (4-frame ring, zero GPU stalls) |
| **Linux (#6897)** | Deterministic DRM card sorting + GLX `GL_RENDERER` matching, `fdinfo`, `amdgpu` `gpu_metrics` gated on `power/runtime_status != "suspended"` (D3cold safe), NVML `dlopen` (PID-namespace gated), Intel PMU/fdinfo fallback | `libobs-opengl` `GL_QUERY_RESULT_AVAILABLE` non-blocking 64-bit timestamp queries |
| **macOS (#6899)** | `IOAccelerator` multi-GPU/Renderer/Tiler (`ExcludesMediaEngine`), `IOUserClient` `AppUsage` per-PID deltas, `MTLDevice` memory/budget | `libobs-metal` `MTLCounterSampleBuffer` (`atStageBoundary`) with command-buffer completion fallback |

### Measured overhead & architecture audit (#6903)

Measured on Linux (`NVIDIA GeForce RTX 2080 Ti`, OpenGL 3.30, NVML 595.99.02, 4 multi-filter
GPU sources, 12 active shader filters):

| Mode | Measured cost | Notes |
|---|---|---|
| Background 1 Hz telemetry (`get_gpu_status`, 20 calls) | **97.4 µs** median (94.3–231.4 µs) | < 0.01% CPU at 1 Hz; paused when status bar is hidden |
| Inspector open, flame graph collapsed | **0% GPU timer overhead** | Verified `source_profiler_live_gpu_tree` reports `active: false, consumers: 0` |
| Inspector open, flame graph expanded | **0 skipped frames** (73+ frames profiled) | Non-blocking 4-frame ring; immediate release (`consumers: 0`) on collapse/close |

Codebase audit confirms **zero OS `#[cfg]` / `#ifdef` branches** in `rust/obs-gpu-status`
outside `src/platform/`, in `rust/obs-core/src/source_profiler_live.rs`, or in the Qt
frontend (`GpuStatusViewModel.hpp`, `GpuFlameGraphLayout.hpp`, `OBSGpuStatusDialog`,
`GpuFlameGraphWidget`). The data model is wired directly to live #6894 cross-adapter
offload telemetry ([gpu-offload.md](gpu-offload.md)): when GPU-split offload is active,
`obs-gpu-status` automatically overlays live `GpuPipelineRoles { capture, composite, encode }`
badges and `CrossAdapterTransfer` latency/throughput/drop metrics driven automatically by
the ref-counted encoder offload sessions across `obs-nvenc`, `obs-qsv11`, `texture-amf`,
and `obs-ffmpeg-vaapi` (and fires `offloadSaturationAdvisory` when the primary GPU exceeds
95% while a secondary GPU sits idle), while staying a **5.25 ns** atomic fast path (0%
overhead) in single-GPU mode.

## Where it lives

- Core telemetry contract, classifier, multi-GPU adaptive readout, idle-dGPU detection,
  and additive JSON: `rust/obs-gpu-status/src/{backend,lib,usage,linux_model,pdh,dxgi,iokit,nvml,fdinfo}.rs`.
- Platform telemetry backends (sole OS boundary):
  `rust/obs-gpu-status/src/platform/{mod,windows,linux,macos}.rs`, with background
  `TelemetryRunner` in `rust/obs-gpu-status/src/ffi/mod.rs`.
- Live hierarchical GPU pass tree & 4-frame pooled timer ring:
  `rust/obs-core/src/source_profiler_live.rs`, `libobs/obs-video.c.h`,
  `libobs/util/source-profiler.c.h`, `libobs/obs-source-profiler-procs.c.h`.
- Reading the adapter: `ActiveAdapterName()` in
  `frontend/utility/GpuStatus.cpp.hpp`, with `GetGlGetStringProc()` in
  `frontend/utility/platform-x11.cpp`, `platform-windows.cpp` and
  `platform-osx.mm`.
- Capability-driven UI & flame graph (zero OS `#ifdef`s):
  `frontend/utility/{GpuStatusViewModel,GpuStatusTimerPolicy,GpuFlameGraphLayout}.hpp`,
  `frontend/dialogs/OBSGpuStatusDialog.{hpp,cpp.hpp}`,
  `frontend/components/GpuFlameGraphWidget.{hpp,cpp.hpp}`, and
  `frontend/widgets/OBSBasicStatusBar.cpp.hpp`. Built whenever cargo is available
  (`frontend/cmake/feature-gpu-status.cmake`, option `ENABLE_GPU_STATUS`).
  A build without cargo, such as the Flatpak sandbox today, configures
  without the light and prints a warning (#946).
- `GetStats.gpuAcceleration`: obs-websocket reads it from the frontend's
  `get_gpu_status` proc, and it is `null` when nothing provides it.
- Tier 4 check (OpenGL forced onto llvmpipe → not green):
  `test/websocket-tier4/run_tier4.py`.
