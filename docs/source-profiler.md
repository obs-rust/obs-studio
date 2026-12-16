# Source profiler

The source profiler measures how long each source takes to tick and to render, on the CPU and, when GPU timing is on, on the GPU. It is off by default. This page is the contract for the code that controls it and reads its data.

## Turning it on

The app turns it on only with a **run** (below): Plugin Manager → Performance, obs-websocket or obs-mcp starts and stops a period of profiling. A run with no duration measures until it is stopped. Each run says whether it measures GPU time; the app saves no profiler setting (#5956).

- **Plugin Manager → Performance:** starts and stops a run, and shows its results by plugin with the sources under each one (#5952). It shows a run that a client started too. **Also measure GPU time** starts the run with GPU timing; the **Avg GPU** column shows when the results have GPU time (#5957). The **Max queued** and **Dropped** columns show when a source has a frame queue, and a source row's tooltip has its frame rates (#5992). The **Max audio** and **Audio issues** columns show when a source has audio (#5996). The **Audio filter** column shows when an audio filter was profiled, and its tooltip has the slowest call and the calls (#6015). The **Encode** column shows when an encoder had calls: a plugin's encoders are rows under it, named "(video encoder)" or "(audio encoder)", with the encode time only, and the tooltip has the slowest call and the calls (#6046). The **Output** column shows when an output had data calls: a plugin's outputs are rows under it, named "(raw output)" or "(encoded output)", with the output time only (#6057). The **Settings** column shows when a source, encoder or output had an `update` or `get_properties` call: its slowest call of the two, with both callbacks' slowest call and calls in the tooltip. The objects are rows under their plugin, named "(source settings)", "(encoder settings)" or "(output settings)", with the settings time only (#6085). The **GPU memory (MB)** column shows when a source had GPU resources in the run: the peak during the run, with the live value, the resources and the creates and destroys in the tooltip. A source with GPU memory and no other values gets a row with the GPU memory only (#6087).

libobs also keeps `source_profiler_enable()` and `source_profiler_gpu_enable()` (the upstream API) for code that turns the profiler on for the whole session. The profiler is on while that setting or an active run asks for it, and GPU timing likewise. A run does not change the setting. When a run ends, the profiler goes back to what the setting asks for. A change applies at the next frame.

## Cost

Plugin Manager → Performance says: "Measuring adds about 2% CPU time, about 5% with GPU time" (#6089). The numbers come from one measurement on Linux (OpenGL, NVIDIA RTX 3060, master e95279b9cf): one OBS start, 5 minutes per window, profiler off, CPU run, CPU and GPU run, profiler off again. The scene had 26 sources (media, image, text, color, NDI) with 76 video and audio filters, an NVENC recording, a 4K canvas and 1080p25 output.

| Window | Added CPU (of OBS's total) | Where |
|---|---|---|
| CPU run | +1.5 % | the graphics thread: 0.7 ms per frame for 104 profiled sources and filters |
| CPU and GPU run | +4.7 % | the same, plus the GPU encode thread |

No window had late frames. The cost grows with the number of sources and filters: on a scene with 10 sources and no filters, it was below what 5-minute windows can show. On macOS (OpenGL on Apple silicon), GPU timing makes the measured CPU render times about three times those of a CPU run.

## What it writes to the log

- One line when a run starts and one when it ends (#5956): `Source profiler run: started (300 s, CPU)` (or `until stopped`, `CPU and GPU`), then `… stopped after N profiled frames`, `… finished after N profiled frames` or `… stopped at shutdown after N profiled frames`. A start that fails, or a stop without an active run, writes nothing.
- A warning when a source takes longer than one frame in its tick or its own render, at most once a minute for each source and phase (#5903).
- At `obs_shutdown()`, one block with each plugin's totals over the profiled frames of the session (#5936). A plugin with GPU frames also gets `gpu render X ms per frame (max Y ms) over N frames`, and the header says `GPU time where measured` (#5957). A plugin whose async sources dropped or refused frames gets `N dropped and M refused frames` (#5992). A plugin whose sources needed audio buffering, dropped audio or restarted gets `audio: X ms buffering added, Y ms dropped, N restarts` (#5996). A plugin whose audio filters had calls gets `audio filters: X ms per frame (max Y ms)` (#6015). A plugin whose encoders had calls gets `encoders: X ms per frame (max Y ms)`; a plugin with encoders and no sources gets a line too (#6046). A plugin whose outputs had data calls gets `outputs: X ms per frame (max Y ms)`, also without sources (#6057). A plugin whose sources, encoders or outputs had `update` or `get_properties` calls gets `settings: update N calls, max X ms; properties N calls, max Y ms` (only the callbacks with calls), also without sources; these are totals of the session, not per frame (#6085). A plugin whose sources had GPU resources gets `gpu memory: peak X MB` (the highest live value of the session), and `N resource(s) (Y MB) not freed` when resources of its sources are still alive after they were destroyed: a leak. MB is 1,000,000 bytes, rounded down to 2 decimals. `core` never gets the not-freed part: libobs frees its own resources later in shutdown (#6087).

## Runs

libobs registers these procs on the global proc handler (`obs_get_proc_handler()`) (#5939):

| Proc | Does |
|---|---|
| `void source_profiler_run_start(in bool gpu, in int seconds, out bool started)` | Starts a run, or restarts the active one and drops its results. `seconds` 0 runs until `source_profiler_run_stop`. A duration needs a frame rate (a video reset); without one, nothing starts and `started` is false. |
| `void source_profiler_run_stop()` | Ends the active run at once. Its results stay until the next start. |
| `void source_profiler_run_status(out string json)` | The status of the active or the last run. |
| `void source_profiler_run_results(out string json)` | The results of the active or the last run. |

A timed run ends after `seconds` × the frame rate at its start of profiled frames. A frame is profiled when the profiler collects a sample in it. At the end, libobs emits the global signal `void source_profiler_run_finished()` on the graphics thread.

A run has its own totals. It does not change the session totals of the shutdown block. `obs_shutdown()` ends a run and frees its results.

obs-mcp calls these procs through the tools `profiler_start`, `profiler_stop`, `profiler_status` and `profiler_results`, and `wait_for` has the condition `profiler_run_ended` (#5944, `docs/rust-port/control-api.md`).

### obs-websocket

The frontend registers the obs-websocket vendor `obs-studio-rust` when it has finished loading, so a client calls the runs with `CallVendorRequest` (#5947):

| `requestType` | `requestData` | `responseData` |
|---|---|---|
| `StartSourceProfilerRun` | `{"gpu": false, "seconds": 0}` (both optional) | `{"started": true, "status": {...}}`, with `"error"` when it did not start |
| `StopSourceProfilerRun` | `{}` | `{"status": {...}}` |
| `GetSourceProfilerRunStatus` | `{}` | the status below |
| `GetSourceProfilerRunResults` | `{}` | the results below |

At the end of a timed run the vendor emits the vendor event `SourceProfilerRunFinished` with the status (subscribe to `Vendors` events). `seconds` must be an integer from 0 to 4294967295 and `gpu` a boolean; other data gives `"started": false` and an `"error"`.

### Status

```json
{"active":true,"gpu":false,"frames":120,"seconds_left":6}
```

`seconds_left` is the whole seconds left, rounded up, and `null` without a duration or when no run is active.

### Results

```json
{"active":false,"frames":18000,
 "plugins":[{"plugin":"distroav","render_avg_ns":1240000,"render_max_ns":41200000,"gpu_render_avg_ns":830000,"gpu_render_max_ns":2100000,"tick_avg_ns":20000,"late_frames":3}],
 "sources":[{"name":"Camera 2","plugin":"distroav","render_avg_ns":1180000,"render_max_ns":41200000,"gpu_render_avg_ns":800000,"gpu_render_max_ns":2100000,"tick_avg_ns":20000,"late_frames":3,"removed":false}]}
```

- Times are integer nanoseconds. The CPU averages are over the run's profiled frames.
- `render` is the self time of the source's render passes in a frame: its time without the sources drawn inside it (#5890). For a plugin, it is the sum over its sources in a frame. `render_max_ns` is the highest such value of one frame.
- `late_frames` counts the frames in which the source, or one of the plugin's sources, was over one frame interval in its tick or render.
- `plugin` is the `mod_name` of the module that registered the source's type, or `core` for a type that libobs registers. Script sources show as `frontend-tools` (#5906).
- `name` is the name the source had at its first profiled tick. A source removed during the run keeps its line with `"removed":true`.
- Plugins and sources come highest render time first, then by name.
- `gpu_render_avg_ns` and `gpu_render_max_ns` are the GPU self time (#5957), on a row with GPU frames only: a run with GPU timing on a renderer with GPU timers (OpenGL, D3D11, and Metal via `MTLCounterSampleBuffer` `atStageBoundary` / command-buffer completion fallback per #6899). A GPU timer covers everything drawn inside its pass, so the self time of a pass is its timer minus the timers of the passes drawn directly inside it, at least 0. For a source it is the sum over its passes in a frame, and for a plugin the sum over its sources.
- The GPU average is over the frames with a GPU value, which are fewer than the profiled frames: GPU timing starts one frame late, and a frame has no value when a timer has no data, the GPU timers were disjoint, or a pass drawn inside has no value. A plugin frame has a value only when each of its sources has one.
- `source_profiler_fill_result()` (the upstream API) keeps the inclusive GPU time of a source.
- **Frame queue (#5992)**, on the rows of async video sources only (NDI, media, capture cards: sources that send their own frames):
  - `queue_avg_milli`: frames waiting to be drawn per frame, in thousandths; `queue_max`: the most in one frame. The queue is read after each tick's pacing.
  - `dropped_frames`: frames pacing skipped because they came too late or in a burst. `refused_frames`: frames the source sent while 30 were already waiting, so libobs turned them away.
  - `input_fps_milli` and `rendered_fps_milli`: frames the source sent, and frames drawn (a new frame on screen), per second in thousandths, over the source's profiled frames at the run's frame rate.
  - A plugin row has `queue_max`, `dropped_frames` and `refused_frames` of its async sources: the highest queue, and the sums.
  - The averages and rates are integer thousandths, so every value in the JSON is an integer.
- **Audio queue (#5996)**, on the rows of input sources with their own audio only (not scenes, transitions or filters), and only with an audio output:
  - `audio_queued_avg_ns` (source rows) and `audio_queued_max_ns`: the audio that waited in the source's input buffer after each mix, read after each tick.
  - `audio_buffering_added_ns`: the audio buffering libobs added because this source's audio came late (the source the log line "adding N milliseconds of audio buffering" names). Buffering delays all audio.
  - `audio_dropped_ns`: audio libobs dropped because the source lagged beyond the buffering. `audio_restarts`: the times libobs restarted the source's audio ("audio is lagging … Restarting source audio").
  - A plugin row has the highest buffered audio of its sources and the sums of the rest.
- **Audio filter time (#6015)**, on the rows of filters with `filter_audio` only:
  - `audio_filter_ns`: the time the filter's `filter_audio` calls took per profiled frame, with the clock of the render time (`os_gettime_ns()`). The calls run on the thread that outputs the source's audio, not on the video thread.
  - `audio_filter_max_ns`: the slowest call. `audio_filter_calls`: the calls.
  - The calls are timed only while the profiler is on (a run, or the setting); otherwise a call costs one atomic load more.
  - A plugin row has the sums of its filters and the slowest call.
- **Encoder time (#6046)**, in an `encoders` list after `sources`, only when an encoder had encode calls in the run:
  - Each row: `name`, `plugin` (the `mod_name` of the module that registered the encoder's type), `type` (`video` or `audio`), `encode_ns` (the time of its `encode`, `encode_texture` and `encode_texture2` calls per profiled frame, with the clock of the render time; a hardware encoder's wait for the GPU or its session counts), `encode_max_ns` (the slowest call), `encode_calls`, and `removed` (destroyed during the run).
  - The calls run on the encoder threads. They are timed only while the profiler is on; otherwise a call costs one atomic load more.
  - At each collection the profiler reads the encoder list, before it takes a lock or enters the graphics context. It knows an encoder by a serial number libobs gives it at create, so an encoder created at a destroyed one's address is a new row. The calls between an encoder's last collection and its destruction are not counted.
  - A plugin row gets `encode_ns`, `encode_max_ns` and `encode_calls`: the sums of its encoders and the slowest call. A plugin with encoders and no sources gets a row with render and tick time 0.
  - An encoder used by two outputs (recording and streaming) is one row.
- **Output time (#6057)**, in an `outputs` list after `encoders`, only when an output had data calls in the run:
  - Each row: `name`, `plugin`, `type` (`raw`: an output that takes raw video and audio, such as NDI or the virtual camera; `encoded`: an output that takes encoded packets, such as a recording or a stream), `output_ns` (the time of its `raw_video`, `raw_audio`, `raw_audio2` and `encoded_packet` calls per profiled frame, with the clock of the render time; a send that blocks counts), `output_max_ns`, `output_calls`, and `removed`.
  - The calls run on the threads that hand the output its data: the video output thread, the audio output thread, the encoder threads. A slow call delays the other outputs on the same thread. They are timed only while the profiler is on; otherwise a call costs one atomic load more. `start`, `stop`, `update` and the NULL packet that ends a recording are not output time.
  - Every place that makes these calls is timed, in the hybrid `libobs` and the C reference: the raw video and raw audio callbacks, the encoded callback without interleaving, and the interleaver (C in the reference, Rust in the hybrid library, both through `obs_output_interleave_encoded_packet()`); a delayed output reaches one of the encoded callbacks.
  - The output list is read like the encoder list, and an output is known by its serial number. An output leaves the list before its plugin's `destroy`: the calls of its last frame are not counted.
  - A plugin row gets `output_ns`, `output_max_ns` and `output_calls`, and a plugin with outputs and no sources gets a row.
- **Settings time (#6085)**, in a `settings` list after `outputs`, only when a source, encoder or output had an `update` or `get_properties` call in the run:
  - Each row: `name`, `plugin`, `type` (`source`, `encoder` or `output`), `update_ns` (the sum of its `update` calls over the run, not per frame), `update_max_ns`, `update_calls`, and `properties_ns`, `properties_max_ns`, `properties_calls` for `get_properties`. A row has all six fields; a callback without calls has 0. Rows are sorted by `update_ns + properties_ns`, slowest first.
  - The calls run on the thread that asks for them: the user interface when the user changes a setting or opens Properties, obs-websocket, or the video thread for a deferred source update. A slow call stops that thread. A deferred update (`OBS_SOURCE_VIDEO` sources apply settings in their next tick) also counts in the source's tick time.
  - Every place that calls `update` or `get_properties` for an object is timed, in the hybrid `libobs` and the C reference: `obs_source_update()` and the deferred update in the video tick, `obs_encoder_update()` and the reconfigure of a running encoder, the GPU encoder's update, `obs_output_update()`, and `obs_source_properties()`, `obs_encoder_properties()` and `obs_output_properties()`. The `obs_get_*_properties()` calls by type id have no object and are not timed. Calls are timed only while the profiler is on; otherwise a call costs one atomic load more.
  - A plugin row gets `update_ns`, `update_max_ns`, `update_calls` and `properties_ns`, `properties_max_ns`, `properties_calls`, each group only when that callback had calls, and a plugin with settings calls and no sources gets a row.
- **GPU memory (#6087)**, in a `gpu_memory` list after `settings`, only when a source had GPU resources in the run:
  - Each row: `name`, `plugin`, `bytes` and `resources` (live at the end of the run, or now in an active run), `peak_bytes` (the highest live value during the run, from the value at its start), `creates` and `destroys` (in the run), and `removed` (the source was destroyed; what is live was never freed). Rows are sorted by `peak_bytes`, highest first. `core` is libobs itself: canvases, mixes, outputs, encoders and the frontend.
  - What counts: every texture (2D, cube, volume, NV12/P010 pairs, `gs_texrender` targets), depth/stencil buffer, stage surface, and vertex and index buffer that libobs makes through its `gs_*` functions, in the hybrid `libobs` and the C reference, with no change in the graphics backends. A resource belongs to the source whose `create`, `destroy`, `update`, `video_tick` or `video_render` callback (filters included) made it, on any thread; one made outside a source callback is `core`. A destroy is credited to the owner at create, whatever thread destroys it. libobs' own per-source textures made outside these callbacks (async frame upload, deinterlacing, color conversion) are `core`.
  - The size is the logical size from the create arguments: width × height × bits per pixel of the format, summed over the mip levels, × 6 for a cube and × depth for a volume; vertex buffers 16 bytes per vector, 4 per color and 4 per texture coordinate float, per vertex; index buffers 2 or 4 bytes per index. It is not what the driver allocates (alignment, compression, the backend's own copies). Imported textures (shared handles, IOSurface, DMA-BUF, pixmaps, wrapped objects) count as resources of 0 bytes: their memory belongs to another process or API.
  - Not counted: memory that a plugin allocates through the graphics API directly (CUDA, NVENC surfaces, its own D3D11, Metal or OpenGL objects), and the few buffers `gs_create()` makes before the table starts.
  - The table is on from startup, also outside a run: a run needs the resources that exist when it starts and the destroys of resources made before it. Each create and destroy costs one map insert or remove under a lock; a thread-local write before and after each source callback sets the owner. Nothing costs per frame unless a source makes resources per frame.
  - A plugin row gets `gpu_mem_bytes`, `gpu_mem_peak_bytes`, `gpu_mem_resources`, `gpu_mem_creates` and `gpu_mem_destroys`, the sums of its sources, only when one had resources; a plugin with GPU memory and no other values gets a row.

## Live GPU pass tree & flame graph (#6900, #6902)

For interactive GPU bottleneck inspection inside the Multi-GPU Inspector dialog
([gpu-status.md](gpu-status.md)), libobs exposes a ref-counted live GPU pass tree
snapshot without disturbing legacy batch runs or C-oracle parity:

| Proc | Does |
|---|---|
| `void source_profiler_live_gpu_acquire(out int consumers)` | Increments the live GPU consumer reference count and enables non-blocking GPU pass timers on the next frame. |
| `void source_profiler_live_gpu_release(out int consumers)` | Decrements the reference count; when it reaches `0` (and no batch run or upstream setting asks for GPU timing), GPU pass timers stop immediately with 0% idle overhead. |
| `void source_profiler_live_gpu_tree(out string json)` | Returns the latest published hierarchical GPU pass tree JSON snapshot (`active`, `consumers`, `frame_index`, `skipped_frames`, `frame_budget_ns`, `total_gpu_ns`, `ema_total_gpu_ns`, `adapter_id`, `passes`, `encode_lane`, `cross_adapter_transfer`). |

- **4-frame pooled timer ring & non-blocking readback:** `rust/obs-core/src/source_profiler_live.rs` pools `gs_timer_t` / `gs_timer_range_t` slots across 4 frames in flight so `gs_timer_get_data()` reads completed frames without stalling the graphics thread (`D3D11_ASYNC_GETDATA_DONOTFLUSH` on D3D11, `GL_QUERY_RESULT_AVAILABLE` on OpenGL, `MTLCounterSampleBuffer` `atStageBoundary` on Metal).
- **Normalized hierarchy & synthetic stages:** `libobs/obs-video.c.h` brackets synthetic top-level pipeline stages (`Canvas Composite`, `Display Render`), and `source_profiler_live.rs` normalizes inverted filter-chain recursion into `Source -> Filter` nesting while attaching live per-source GPU memory (`gpu_memory_bytes`, `gpu_resources`) and 60-frame EMA smoothing (`ema_total_ns`, `ema_self_ns`).
- **Parallel lanes & live #6894 cross-GPU offload ([gpu-offload.md](gpu-offload.md)):** Active video encoders populate the parallel `encode_lane` (reusing #6046 encoder timings); every span carries an optional `adapter_id`, and when `obs-gpu-offload` is active (`is_offload_active()`), `source_profiler_live.rs` automatically populates `cross_adapter_transfer` and tags `encode_lane[i].adapter_id` with the secondary encoder adapter ID for `GpuFlameGraphWidget`'s conditional `Cross-Adapter Transfer` lane.
- **Zero idle overhead:** The `GpuFlameGraphWidget` inside `OBSGpuStatusDialog` starts strictly collapsed (`setExpanded(false)`, never persisted across restarts per #5956) and gates acquisition solely on `(expanded && shown && !paused && gpuPassTimers)`. Closing, hiding, pausing, or collapsing releases the consumer immediately.

![Live GPU Flame Graph standalone closeup on an RTX 2080 Ti showing nested source and filter GPU pass bars and hover readout](images/gpu-flame-graph-widget.png)
