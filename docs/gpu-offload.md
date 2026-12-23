# GPU-Split Video Capture & Async PCIe Offload

OBS-Studio-Rust supports splitting capture, compositing, and hardware video encoding across
two GPUs on **Windows** and **Linux** without stalling `obs_graphics_thread` or silently
degrading to blocking CPU readback (`*_soft` / `*_fallback` / `vaapi_encode_copy`)
(obs-rust/obs-studio#6894).

> **Platform scope:** Windows and Linux only. Apple Silicon macOS uses Unified Memory
> Architecture (UMA) with dedicated `AppleAVE` media engines and has no PCIe split to
> offload; `obs-gpu-offload` returns an empty transport list and stays a zero-overhead
> pass-through on macOS.

## Architecture Overview

```
GPU A (Primary Render / Capture)            GPU B (Secondary Encode / Composite)
┌────────────────────────────────┐          ┌──────────────────────────────────┐
│ Capture / Composite / Filters  │          │ NVENC / QSV / AMF / VAAPI        │
│ (Zero 3D/CUDA stalls on GPU B) │          │ (Bound by explicit LUID / node)  │
└───────────────┬────────────────┘          └────────────────▲─────────────────┘
                │ Non-blocking DMA                           │ Fence-retired read
                ▼                                            │
       ┌─────────────────────────────────────────────────────┴────┐
       │   obs-gpu-offload::OffloadRing (3-slot, drop-oldest)     │
       │   • D3D12 COPY queue / D3D11 DO_NOT_WAIT staging (Win)   │
       │   • DMA-BUF PRIME DRM_FORMAT_MOD_LINEAR / PBO (Linux)    │
       │   • Live CrossAdapterTransfer telemetry -> #6893 UI      │
       └──────────────────────────────────────────────────────────┘
```

### Core Guardrails

1. **Zero platform code in business logic or UI:** All OS selection inside
   `rust/obs-gpu-offload` lives strictly in `rust/obs-gpu-offload/src/platform/mod.rs`.
   The drop-oldest ring state machine (`ring.rs`), adaptive format/bandwidth policy
   (`format.rs`), telemetry registry (`telemetry.rs`), `rust/obs-gpu-status`,
   `rust/obs-core/src/source_profiler_live.rs`, and the Qt frontend (`GpuStatusViewModel`,
   `OBSGpuStatusDialog`, `GpuFlameGraphWidget`) contain zero OS `#[cfg]` or `#ifdef`
   branches.
2. **Stall-free, drop-oldest backpressure:** The producer (`obs_graphics_thread` / GPU A)
   never waits on GPU B encoder backpressure. When the 3-slot ring is full,
   `OffloadRing::acquire_write_slot()` deterministically evicts the oldest unconsumed
   `Ready` slot and increments `dropped_offloads`, while consumer reads are gated by
   non-blocking fence checks (`D3D11_MAP_FLAG_DO_NOT_WAIT` / D3D12 shared fences /
   `glClientWaitSync(..., 0, 0)` / `dma_fence`).
3. **Zero idle overhead in single-GPU mode:** All offload rings, copy queues, and
   cross-adapter telemetry hooks stay inactive behind a single `AtomicBool` fast path
   (`obs_gpu_offload::is_offload_active()`) when no cross-adapter offload is configured.

## Platform Transports & Encoder Binding

On Windows, `obs-nvenc` uses the D3D11 staging ring: three textures on the render
GPU, each uploaded to the encoding GPU on a later frame, once its copy has finished.
The encode thread never waits for the render GPU; if all three copies are still
running, the new frame is dropped and counted. Video reaches the encoder one to three
frames later, with its original timestamp, and the frames still in the ring when the
encoder stops are not encoded. NVENC has no D3D12 copy path yet.

| Platform | Transport hierarchy (automatic fallback) | Explicit secondary-GPU binding | Co-located GPU A capture (#6980) |
|---|---|---|---|
| **Windows (#6978)** | 1. D3D12 `COPY` queue shared cross-adapter row-major planar (`NV12`/`P010`)<br>2. D3D12 `COPY` queue R8/R16 byte-buffer planes<br>3. Triple-buffered non-blocking D3D11 staging ring (`D3D11_MAP_FLAG_DO_NOT_WAIT`) | Explicit `gpu_offload_luid` binding across `obs-nvenc` (fixing hardcoded `EnumAdapters(0)`), `obs-qsv11`, and `texture-amf` without silent `*_soft` / `*_fallback` rerouting | `d3d11-duplicator` spins up a co-located capture helper on the monitor's owning GPU A when monitor LUID != OBS LUID; `win-capture` routes cross-adapter game capture via D3D12 Copy-Queue ring instead of blocking `force_shmem` |
| **Linux (#6979)** | 1. Cross-node `dma-buf` PRIME P2P (`DRM_FORMAT_MOD_LINEAR`)<br>2. Cross-node `dma-buf` PRIME host-coherent linear (`DMABUF-PRIME-Sysmem`)<br>3. Non-blocking PBO/host staging ring (`glClientWaitSync(..., 0, 0)`) | Explicit `gpu_offload_device` (`/dev/dri/renderD*`) binding via `vaapi_select_offload_device()` in `obs-ffmpeg-vaapi` and `gpu_offload_cuda_device` in Linux `obs-nvenc` without silent `vaapi_encode_copy()` fallback | `linux-pipewire` promotes `DRM_FORMAT_MOD_LINEAR` to the preferred choice-pod head when `OBS_GPU_OFFLOAD_COMPOSITE=1` is active, avoiding redundant tiled-to-linear intermediate copies |
| **macOS** | Out of scope (UMA + `AppleAVE`); zero-overhead pass-through | Native single-UMA VideoToolbox / Metal | Native ScreenCaptureKit / Metal |

## Adaptive SM-vs-PCIe Format Policy

`obs_gpu_offload::select_transfer_format()` balances GPU A shader/SM contention against
PCIe link utilization (with explicit `ForceCopyEngineRaw` and `ForcePreConvertYuv`
overrides):

- When GPU A is heavily loaded (SM/3D >= 85%) and raw transfer fits within link headroom,
  OBS keeps raw `RGBA8`/`RGBA16F` on the dedicated Copy Engine (zero SM shader contention).
- When raw bandwidth exceeds the PCIe link budget (e.g., 4K60 HDR over PCIe 3.0 x4 chipset
  or 4K120 over PCIe 4.0 x4), OBS pre-converts to `NV12` (SDR) or `P010` (HDR) to stay
  well within link capacity while preserving Rec. 709 / Rec. 2020 PQ/HLG + MaxCLL/MaxFALL
  metadata.

| Workload & link | Selected format | Pre-convert on GPU A | Estimated bandwidth | Link utilization |
|---|---|---|---|---|
| 1080p60 SDR (GPU A 98%, PCIe 4.0 x16) | `RGBA8` | No (Copy Engine) | 497.7 MB/s | 1.9% |
| 1440p60 SDR (GPU A 95%, PCIe 4.0 x16) | `RGBA8` | No (Copy Engine) | 884.7 MB/s | 3.3% |
| 4K60 SDR (GPU A 60%, PCIe 4.0 x4 chipset) | `RGBA8` | No (Copy Engine) | 1990.7 MB/s | 30.0% |
| 4K60 HDR (GPU A 60%, PCIe 3.0 x4 chipset) | `P010` | Yes | 1493.0 MB/s | 45.2% |
| 4K120 SDR (GPU A 50%, PCIe 4.0 x4 chipset) | `NV12` | Yes | 1493.0 MB/s | 22.5% |
| 4K120 HDR (GPU A 50%, PCIe 4.0 x8) | `P010` | Yes | 2986.0 MB/s | 22.5% |

## Live Integration with Multi-GPU Inspector & Flame Graph (#6981, #7024)

Enabling **Offload hardware encoding to secondary GPU** in `OBSGpuStatusDialog` persists
`[Video] GpuOffloadEnabled / GpuOffloadTargetAdapter / GpuOffloadPolicy`, injects the
target secondary adapter (`gpu_offload_luid` on Windows, `gpu_offload_device` on Linux)
and policy into hardware encoders via `GpuStatus::ApplyOffloadEncoderSettings()`, and
automatically drives the encoder's ref-counted offload session (`obs_gpu_offload_session_t`)
through `libobs`'s `gpu_offload_get_api` vtable across `obs-nvenc`, `obs-qsv11`,
`texture-amf`, and `obs-ffmpeg-vaapi`:

- **Ref-counted multi-encoder sessions (`rust/obs-gpu-offload/src/session.rs`):**
  - Concurrent offload encoders (e.g. simultaneous streaming + recording) aggregate total
    throughput, queue depth, ring capacity, drops, conservative max copy latency, and the
    union of adapter pipeline roles (`Capture`, `Composite`, `Encode`).
  - Stopping one encoder republishes the remaining active session(s) instead of clearing
    live telemetry; stopping the final session clears the snapshot back to the 0% idle
    `AtomicBool` fast path and logs a one-line session summary (`frames`, `dropped`,
    `ema/p50/p95` latency, mean throughput).
- **Rate-limited vs. live-profiler-gated telemetry:**
  - While the live GPU flame graph is collapsed/hidden, encoder hot paths rate-limit
    snapshot updates to `<= 4 Hz` (250 ms) with immediate updates only on drop-count changes.
  - Opening the Live GPU Flame Graph (`source_profiler_live_gpu_acquire`) activates
    per-frame `CrossAdapterTransfer` timing updates (`is_live_profiler_active() == true`),
    dropping straight back to 4 Hz on collapse/hide/close.
- **Multi-GPU Inspector & Hover Tooltip ([gpu-status.md](gpu-status.md)):**
  - Displays live split pipeline role badges (`[Capture]`, `[Composite]`, `[Encode]`) per
    adapter.
  - Displays active PCIe offload transport, EMA copy latency (ms), throughput (MB/s), and
    `dropped_offloads` count.
  - Fires a non-intrusive `offloadSaturationAdvisory` when the primary GPU exceeds 95%
    3D/Compute load while a secondary GPU sits idle (<= 25%) and offload is inactive.
- **Live GPU Flame Graph ([source-profiler.md](source-profiler.md)):**
  - `rust/obs-core/src/source_profiler_live.rs` populates `cross_adapter_transfer` and tags
    `encode_lane[i].adapter_id` with the secondary encoder GPU's adapter ID so
    `GpuFlameGraphWidget` renders the conditional **Cross-Adapter Transfer** lane alongside
    the parallel **Hardware Encode** lane.

### GPU Status Pane (`OBSGpuStatusDialog`) Captures

Clicking the status-bar **GPU** button opens `OBSGpuStatusDialog`, which shows live split
pipeline badges (`Capture`, `Composite`, `Encode`), the **Split-GPU / PCIe Offload** card
(live transport, route, copy latency, PCIe throughput, dropped offloads, and persisted
secondary-GPU encode controls), and the expanded **Live GPU Flame Graph** with the
parallel **Hardware Encode** and **Cross-GPU Transfer (PCIe Offload)** lanes (rendered
directly from the Qt6 `OBSGpuStatusDialog` + `GpuFlameGraphWidget` widgets in OBS's Yami
dark theme):

![OBS Studio Rust GPU Inspector dialog showing Split-GPU / PCIe Offload active across RTX 2080 Ti (Capture, Composite) and Intel Arc A380 (Encode) with live latency, throughput, drops, and interactive controls](images/gpu-inspector-split-gpu.png)

![OBS Studio Rust GPU Inspector dialog with Live GPU Flame Graph expanded showing compact Split-GPU offload route, Canvas Composite passes on GPU A, Hardware Encode lane on GPU B, and Cross-GPU Transfer (PCIe Offload) lane](images/gpu-flame-graph-split-gpu.png)

## Measured Overhead, Benchmarks & Zero-Leakage Audit (#6982)

Measured in release mode (`uv run --script tools/verify-gpu-offload.py`, `rustc --edition=2024 -O`)
on Linux (`NVIDIA GeForce RTX 2080 Ti`, single physical GPU host; physical dual-GPU PCIe
hardware runs can be verified with the same script on >= 2-GPU Windows/Linux machines):

| Benchmark | Measured result | Frame-budget impact (60 fps) |
|---|---|---|
| Single-GPU idle check (`is_offload_active` + session/profiler atomics, 50M calls) | **5.25 ns/call** | **~0.00003%** (effectively 0%) |
| `OffloadRing` full round-trip (acquire/commit/read/release, 10M frames) | **47.74 ns/frame** (20.9M frames/s) | **< 0.0003%** |
| Single-encoder `OffloadSession` (4 Hz rate-limited, live profiler OFF, 1M frames) | **70.92 ns/frame** | **< 0.00043%** |
| Single-encoder `OffloadSession` (live profiler ON, per-frame publish, 100k frames) | **307.20 ns/frame** | **< 0.0019%** |
| Multi-encoder 2x concurrent (stream + record, 4 Hz, 400k frames) | **72.40 ns/frame** | **< 0.00044%** |
| `OffloadRing` drop-oldest stress (consumer 100% paused, 5M submits) | **10.34 ns/frame** (4,999,997 drops, 0 stalls) | **< 0.00007%** |

Codebase audit confirms **zero OS `#[cfg]` / `#ifdef` branches** in:
- `rust/obs-gpu-offload/src/{lib,format,ring,session,telemetry}.rs` and `src/ffi/mod.rs`
- `libobs/{obs-gpu-offload,obs-gpu-offload-routing,obs-gpu-offload-session,obs-gpu-offload-encoder}.h`
- `rust/obs-gpu-status/src/{lib,backend,report,usage}.rs`
- `rust/obs-core/src/source_profiler_live.rs`
- `frontend/utility/{GpuStatusViewModel,GpuStatus,GpuFlameGraphLayout}.*`,
  `frontend/dialogs/OBSGpuStatusDialog.*`, and `frontend/components/GpuFlameGraphWidget.*`

## Where It Lives

- Core Rust crate, ref-counted session bridge & vtable:
  `rust/obs-gpu-offload/src/{lib,format,ring,session,telemetry,ffi/mod,platform/mod}.rs`,
  `libobs/{obs-gpu-offload,obs-gpu-offload-session,obs-gpu-offload-encoder}.h`,
  `libobs/cmake/rust-hidden.d/obs-gpu-offload-mod.txt`,
  `rust/obs-core/src/ffi/source_profiler_procs.rs` (`gpu_offload_get_api`).
- Windows backend, explicit LUID binding & per-encoder offload loops:
  `libobs-d3d11/d3d11-cross-adapter.hpp`, `libobs-d3d11/d3d11-subsystem.{hpp,cpp.hpp}`,
  `libobs/obs-gpu-offload-routing.h`, `plugins/obs-nvenc/{nvenc,nvenc-d3d11,nvenc-internal}.*`,
  `plugins/obs-qsv11/{common_utils.h,common_utils_windows.cpp.hpp,obs-qsv11.c.h}`,
  `plugins/obs-ffmpeg/texture-amf.cpp.hpp`.
- Linux backend, secondary render-node binding & per-encoder offload loops:
  `libobs-opengl/gl-cross-adapter.h`, `libobs-opengl/gl-stagesurf.c.h`,
  `plugins/obs-ffmpeg/{vaapi-device-select.h,vaapi-device-select.c.h,obs-ffmpeg-vaapi.c.h}`,
  `plugins/obs-nvenc/{nvenc-cuda,nvenc-opengl}.c.h`.
- Co-located GPU A capture helpers & GPU B compositing:
  `libobs-d3d11/{d3d11-duplicator-offload.hpp,d3d11-duplicator.cpp.hpp}`,
  `plugins/win-capture/{game-capture-offload.h,game-capture.c.h}`,
  `plugins/linux-pipewire/{pipewire-offload.h,pipewire.c.h}` (#6980).
- Live telemetry, Inspector UI, E2E tests & benchmark tool:
  `rust/obs-gpu-status/src/{backend,report}.rs`,
  `rust/obs-core/src/source_profiler_live.rs`,
  `frontend/utility/{GpuStatusViewModel.hpp,GpuStatus.cpp.hpp}`,
  `frontend/dialogs/OBSGpuStatusDialog.cpp.hpp`,
  `test/cmocka/test_{gpu_offload_session,windows_encoder_offload,linux_encoder_offload,gpu_offload_e2e}.*`,
  `tools/verify-gpu-offload.py`.
