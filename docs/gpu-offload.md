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

## Live Integration with Multi-GPU Inspector & Flame Graph (#6981)

Live offload telemetry from `obs-gpu-offload` flows automatically into `#6893`'s UI
surfaces when active (and remains `null` with 0% overhead in single-GPU mode):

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

## Measured Overhead & Zero-Leakage Audit (#6982)

Measured in release mode (`rustc --edition 2024 -O`) on Linux (`NVIDIA GeForce RTX 2080 Ti`,
driver `595.99.02`, PCIe Gen 3 x16):

| Benchmark | Measured result | Frame-budget impact (60 fps) |
|---|---|---|
| Single-GPU idle check (`is_offload_active()`, 50M calls) | **1.74 ns/call** (87.12 ms total) | **~0.00001%** (effectively 0%) |
| `OffloadRing` full round-trip (acquire/commit/read/release, 10M frames) | **47.74 ns/frame** (20.9M frames/s) | **< 0.0003%** |
| `OffloadRing` drop-oldest stress (consumer 100% paused, 10M submits) | **11.38 ns/frame** (87.8M submits/s, 9,999,997 drops, 0 stalls) | **< 0.00007%** |

Codebase audit confirms **zero OS `#[cfg]` / `#ifdef` branches** in:
- `rust/obs-gpu-offload/src/{lib,format,ring,telemetry}.rs` and `src/ffi/mod.rs`
- `rust/obs-gpu-status/src/{lib,backend,report,usage}.rs`
- `rust/obs-core/src/source_profiler_live.rs`
- `frontend/utility/{GpuStatusViewModel,GpuStatus,GpuFlameGraphLayout}.*`,
  `frontend/dialogs/OBSGpuStatusDialog.*`, and `frontend/components/GpuFlameGraphWidget.*`

## Where It Lives

- Core Rust crate & C FFI: `rust/obs-gpu-offload/src/{lib,format,ring,telemetry,ffi/mod,platform/mod}.rs`,
  `libobs/obs-gpu-offload.h`, `libobs/cmake/rust-hidden.d/obs-gpu-offload-mod.txt` (#6977).
- Windows backend & explicit LUID encoder binding: `libobs-d3d11/d3d11-cross-adapter.hpp`,
  `libobs-d3d11/d3d11-subsystem.{hpp,cpp.hpp}`, `libobs/obs-gpu-offload-routing.h`,
  `plugins/obs-nvenc/{nvenc,nvenc-d3d11}.c.h`, `plugins/obs-qsv11/{common_utils.h,common_utils_windows.cpp.hpp,obs-qsv11.c.h}`,
  `plugins/obs-ffmpeg/texture-amf.cpp.hpp` (#6978).
- Linux backend & secondary render-node binding: `libobs-opengl/gl-cross-adapter.h`,
  `libobs-opengl/gl-stagesurf.c.h`, `plugins/obs-ffmpeg/{vaapi-device-select.h,vaapi-device-select.c.h,obs-ffmpeg-vaapi.c.h}`,
  `plugins/obs-nvenc/nvenc-cuda.c.h` (#6979).
- Co-located GPU A capture helpers & GPU B compositing: `libobs-d3d11/{d3d11-duplicator-offload.hpp,d3d11-duplicator.cpp.hpp}`,
  `plugins/win-capture/{game-capture-offload.h,game-capture.c.h}`,
  `plugins/linux-pipewire/{pipewire-offload.h,pipewire.c.h}` (#6980).
- Live telemetry & UI wiring: `rust/obs-gpu-status/src/{backend,report}.rs`,
  `rust/obs-core/src/source_profiler_live.rs`,
  `frontend/utility/{GpuStatusViewModel.hpp,GpuStatus.cpp.hpp}` (#6981).
