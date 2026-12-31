# Rust ports of OBS Studio internals

OBS keeps its public API (libobs C API/ABI, obs-websocket v5, frontend and
scripting APIs) while its internals are rewritten in Rust. Every port follows
[docs/rust-port/testing-policy.md](../docs/rust-port/testing-policy.md).

## Layout

Which crate a C component's port goes in, and the repository layout policy,
are in [docs/rust-port/naming.md](../docs/rust-port/naming.md#repository-layout-1051).

| Path | What |
|---|---|
| `obs-util/` | Ports of `libobs/util/*`: safe cores at the crate root, C ABI shims in `src/ffi/` |
| `obs-graphics/` | Ports of `libobs/graphics/*`, and of the units extracted from `libobs/graphics/graphics.c.h`: so far `libobs/graphics/graphics-sprite.c.h` (the sprite and texture upload geometry) and `libobs/graphics/graphics-immediate.c.h` (the immediate-mode vertex counts and texture units); of the units extracted from `libobs/graphics/effect-parser.c.h`, `libobs/graphics/effect-param-types.c.h` (the effect parameter types and default-value shapes) and `libobs/graphics/effect-param-numbers.c.h` (the int values and array counts), `libobs/graphics/effect-parser-blocks.c.h` (the struct and sampler-state blocks), `libobs/graphics/effect-parser-params.c.h` (the parameter declarations, annotations and value assignments), `libobs/graphics/effect-parser-passes.c.h` (the passes and techniques), `libobs/graphics/effect-parser-writer.c.h` (the shader writer), `libobs/graphics/effect-parser-compile.c.h` (the compile step), `libobs/graphics/effect-parser-entry.c.h` (the entry point) and `libobs/graphics/effect-parser-funcs.c.h` (the function parser and its lookups); of the units extracted from `libobs/graphics/shader-parser.c.h`, `libobs/graphics/shader-param-values.c.h` (the array counts and int and float default values) and `libobs/graphics/shader-parser-blocks.c.h` (the sampler-state and struct blocks); of the units extracted from `libobs/graphics/graphics-ffmpeg.c.h`, `libobs/graphics/graphics-ffmpeg-orient.c.h` (the image orientation and size check) and `libobs/graphics/graphics-ffmpeg-rgba64.c.h` (the 16-bit RGBA rows); and of the unit extracted from `libobs/graphics/graphics-ffmpeg-host-windows.c.h`, `libobs/graphics/graphics-ffmpeg-host-pq.c.h` (the JPEG XR PQ-to-scRGB conversion) and `libobs/graphics/graphics-ffmpeg-host-wic-checks.c.h` (the file-name check and the pixel-format pick) |
| `obs-graphics-d3d11/` | Port of the `libobs-d3d11` D3D11 graphics host backend (#6531): the complete `gs_exports` C ABI surface — device identity and lifecycle, the `gs_create` boot-path exports (vertex buffers, blend state), the swap-chain, render-target and frame-lifecycle exports, the 2D/cube/volume-texture, cube render-target, sampler-state, stage-surface, copy/stage, render-state and projection exports, the HLSL vertex/pixel-shader, shader-parameter, index-buffer and `device_draw` exports, GPU timers, debug markers, device-loss rebuild and the optional desktop-duplicator, NV12/P010 two-plane texture, GDI, shared/NT-shared texture, keyed-mutex sync, loss-callback and adapter fast-clear exports (#7437); no `todo!()` remaining |
| `obs-graphics-opengl/` | Port of the `libobs-opengl` OpenGL graphics host backend (#7648), started: every export of the C module on Linux, macOS and Windows, device identity, the choice between X11 and Wayland (#7697), the translation of shaders to GLSL (`shader_parser`, #7710), vertex buffers, index buffers and GPU timers (`ffi::buffers`, `ffi::timers`, #7710), and textures, texture copies, staging surfaces and sampler states (`ffi::textures`, `ffi::stagesurf`, `ffi::samplers`, #7710), which nothing can call without a device. The other exports report failure, `device_create` with `GS_ERROR_NOT_SUPPORTED`. Built and tested, not shipped: the C module is the one OBS loads. Differences from the C until later slices: no device can be created, and `device_nv12_available` and `device_p010_available` return `false` on Linux and macOS, where the C returns `true`. Lasting differences: a platform type without a window system layer gives `None`, where the C asserts. A shader input or output without a semantic, and a struct that contains itself, are errors, and a `main` without parameters is translated; the C crashes on all three. Shaders over the limits on nesting (256), inputs and outputs (1024) and GLSL size (4 MiB) are errors; the C has no limits. Valid shaders that the C translates wrongly are translated correctly (#7835): an attribute is renamed only as a whole name, so `uv2` after `uv` keeps its own name; an array parameter keeps its count; and every parameter of `main` has its GLSL type and is filled from its input, where the C fills only the first. The GLSL is fuzzed against the C by `rust/obs-codec/fuzz` target `gl_shader_diff` |
| `obs-codec/` | Ports of the libobs codec bitstream helpers (`obs-nal.c`, `obs-avc.c`, `obs-hevc.c`, `obs-av1.c`) |
| `obs-media-io/` | Ports of `libobs/media-io/*` |
| `obs-encoder/` | Encoder error ownership and borrowed media getters, with tests in the core category binary |
| `obs-data/` | Port of `libobs/obs-data.c` |
| `obs-properties/` | Port of `libobs/obs-properties.c` |
| `obs-hotkey/` | Ports of `libobs/obs-hotkey-name-map.c`, `libobs/obs-hotkey-bindings.c.h` (the hotkey binding codec), `libobs/obs-hotkey-translations.c.h` (the hotkey key-name translations), `libobs/obs-hotkey-owned-translations.c.h` (the owned audio and scene item hotkey descriptions), `libobs/obs-hotkey-press.c.h` (the hotkey press state machine), `libobs/obs-hotkey-pair.c.h` (the hotkey pair press latch), `libobs/obs-hotkey-save-load.c.h` (the hotkey save and load functions), `libobs/obs-hotkey-binding-press.c.h` (the hotkey binding press count), `libobs/obs-nix-hotkey-state.c.h`, `libobs/obs-nix-portal-shortcut-ids.c.h`, `libobs/obs-nix-portal-shortcut-sets.c.h` (the portal shortcut combination sets), `libobs/obs-nix-portal-shortcut-status.c.h` (the portal shortcut status rules), `libobs/obs-nix-wayland-key-names.c.h` (the Wayland key names), `libobs/obs-nix-wayland-keys.c.h` (the Wayland keysym tables and keymap rules), `libobs/obs-nix-wayland-seats.c.h` (the Wayland seat decisions), `libobs/obs-nix-x11-hotkeys.c.h` (the X11 key names and raw button decode), `libobs/obs-nix-x11-input.c.h` (the X11 keysym table and mouse button answers), `libobs/obs-nix-x11-keys.c.h` (the X11 key map lookups), `libobs/obs-cocoa-keys.c.h` (the macOS key map and pressed check) , `libobs/obs-windows-keys.c.h` (the Windows key map and key name route) and `libobs/obs-key-combination-host-posix.c.h` (the Linux key combination text) |
| `obs-callback/` | Port of `libobs/callback/calldata.c.h`, `callback/decl.c.h`, `callback/proc.c.h` and `callback/signal.c.h` |
| `obs-missing-files/` | Port of `libobs/obs-missing-files.c.h` |
| `obs-output/` | Ports of `libobs/obs-output-delay.c.h` (the stream delay), `libobs/obs-output-interleave.c.h` (the encoded packet interleaver), `libobs/obs-output-caption-text.c.h` (the caption text wrap) , `libobs/obs-output-protocols.c.h` (the output protocol-list match), `libobs/obs-encoder-roi.c.h` (the encoder region of interest checks and scaling), `libobs/obs-output-video-checks.c.h` (the output video size, conversion and capture checks), `libobs/obs-encoder-size.c.h` (the encoder size and info choices), `libobs/obs-encoder-audio-start.c.h` (the encoder audio start alignment and setter gates), `libobs/obs-output-stop-stats.c.h` (the output stop statistics), `libobs/obs-output-raw-audio.c.h` (the raw output audio admission and capture hookup), `libobs/obs-output-slots.c.h` (the output encoder slot rules and setter gates), `libobs/obs-encoder-gpu-gates.c.h` (the GPU encode thread gates), `libobs/obs-encoder-bind.c.h` (the encoder media binding and shutdown checks), `libobs/obs-encoder-lifecycle.c.h` (the encoder callback and connection lifecycle decisions), `libobs/obs-encoder-packet-ts.c.h` (the encoder packet timestamps), `libobs/obs-encoder-group-reconfig.c.h` (the encoder group reconfigure rules), `libobs/obs-encoder-gpu-rescale.c.h` (the encoder GPU rescale mix decisions), `libobs/obs-output-start.c.h` (the output start and begin-capture decisions), `libobs/obs-output-begin.c.h` (the output begin-capture plan: packet intervals, interleaver batch size, encoder pairing gates), `libobs/obs-output-stop.c.h` (the output stop and end-capture decisions), `libobs/obs-output-reconnect.c.h` (the output reconnect policy: each attempt's wait, the give-up, whether reconnecting is on and whether a stop reconnects), `libobs/obs-output-pause.c.h` (the output pause plan: the gates, the encoders a pause locks and updates, the pause time on the video frame grid, and each record's start, end and offset), `libobs/obs-encoder-pause.c.h` (the encoder pause checks: which video frames and audio a paused encoder drops, and where its pause ends), `libobs/obs-output-caption.c.h` (the caption plan: the carrier for the codec, the priority gate, the HEVC suffix SEI header and the CEA-608 pair filter), `libobs/obs-encoder-audio-start-frames.c.h` (the encoder audio start's two sample-rate conversions) and `libobs/obs-service-getters.c.h` (the service capability, connect-info, settings, properties and identity functions, and its lifecycle, references and activation) |
| `obs-scene/` | Ports of the units extracted from `libobs/obs-scene.c`: `libobs/obs-scene-bounds.c.h`, `libobs/obs-scene-blend.c.h`, `libobs/obs-scene-coords.c.h`, `libobs/obs-scene-group-transform.c.h`, `libobs/obs-scene-audio-actions.c.h` (the core of the scene item visibility audio ramp) and `libobs/obs-scene-item-audio-actions.c.h` (its item side), `libobs/obs-scene-extent.c.h` (the content extent of a scene or group), `libobs/obs-scene-crop.c.h` (the scene item crop arithmetic), `libobs/obs-scene-render-plan.c.h` (the per-item render decisions of `render_item` and `render_item_texture`), and `libobs/obs-scene-item-names.c.h` (the scene item save/load names and coordinate keys), `libobs/obs-scene-audio-window.c.h` (the audio window decisions of `scene_audio_render`), `libobs/obs-scene-audio-mix.c.h` (the two mix kernels of `scene_audio_render`), `libobs/obs-scene-item-transform.c.h` (the scene item transform steps of `compute_item_transform`), `libobs/obs-scene-item-order.c.h` (the scene item order, reorder and group membership decisions), and `libobs/obs-scene-transform-update.c.h` (the transform update decisions of `scene_video_render` and `update_transforms_and_prune_sources`) |
| `obs-source/` | Ports of the units extracted from `libobs/obs-source.c`, `libobs/obs-source-deinterlace.c` and `libobs/obs-source-transition.c`: so far `libobs/obs-source-async-pacing.c.h` (the async video frame pacing of `get_closest_frame()`), `libobs/obs-source-async-upload.c.h` (the async video upload decisions of `set_async_texture_size()`, `update_async_texrender()`, `update_async_textures()`, `check_to_swap_bgrx_bgra()` and `obs_source_update_async_video()`), `libobs/obs-source-audio-input.c.h` (the audio input steps of `process_audio()` and `reset_resampler()`), `libobs/obs-source-audio-place.c.h` (the audio placement and action timeline of `source_output_audio_place()`, `source_output_audio_push_back()`, `source_output_audio_data()` and `apply_audio_actions()`), `libobs/obs-source-audio-render.c.h` (the audio render mix plan of `obs_source_audio_render()`, `custom_audio_render()` and `process_audio_source_tick()`), `libobs/obs-source-audio-timing.c.h` (the audio timestamp placement of `source_output_audio_data()`), `libobs/obs-source-color-space.c.h` (the colour space query routing of `obs_source_get_color_space()`), `libobs/obs-source-conversion-plan.c.h` (the async video GPU conversion plan), `libobs/obs-source-deinterlace-draw.c.h` (the deinterlace draw decisions), `libobs/obs-source-deinterlace-pacing.c.h` (the 2x deinterlace frame pacing), `libobs/obs-source-deinterlace-select.c.h` (the deinterlace frame selection of `first_frame()`, `ready_deinterlace_frames()`, `deinterlace_get_closest_frames()` and `deinterlace_update_async_video()`), `libobs/obs-source-draw-plan.c.h` (the source draw decisions of `rotate_async_video()`, `obs_source_render_async_video()` and `source_render()`), `libobs/obs-source-duplicate.c.h` (the duplicate decisions of `obs_source_duplicate()` and `get_new_filter_name()`, and the scene duplicate decisions of `obs_scene_duplicate()`, `dup_child()` and `dup_group()` in `libobs/obs-scene.c`), `libobs/obs-source-filter-chain.c.h` (the filter chain rules of `filter_compatible()`, `obs_source_filter_add()`, `obs_source_filter_remove_refless()`, `move_filter_dir()` and `obs_source_restore_filters()`), `libobs/obs-source-frame-copy.c.h` (the async frame copy plan and cache decisions), `libobs/obs-source-media-admission.c.h` (the media action admission decisions of the `obs_source_media_*()` functions and `process_media_actions()`), `libobs/obs-source-monitoring.c.h` (the monitoring, monitor-only mute, balance, mixer, flag, push-to and audio active rules), `libobs/obs-source-ptm-gate.c.h` (the push-to-mute and push-to-talk gate of `source_muted()`), `libobs/obs-source-render-route.c.h` (the source and filter render routing), `libobs/obs-source-size.c.h` (the size query routing of `obs_source_get_width()` and `obs_source_get_height()`), `libobs/obs-source-transition-access.c.h` (the transition getters and manual controls; C shims in `obs-source-seam`), `libobs/obs-source-transition-clock.c.h` (the transition clock and fit of `libobs/obs-source-transition.c.h`), `libobs/obs-source-transition-load.c.h` (the transition load, scale type and swap checks of `libobs/obs-source-transition.c.h`), `libobs/obs-source-transition-render.c.h` (the transition render and audio steps of `libobs/obs-source-transition.c.h`), `libobs/obs-source-transition-restore.c.h` (the load of a saved transition, `obs_transition_load()`), `libobs/obs-source-transition-sample-time.c.h` (the time of each audio sample a transition mixes, `get_sample_time()` of `libobs/obs-source-transition.c.h`), `libobs/obs-source-transition-settings.c.h` (the transition settings: `obs_transition_is_active()`, the scale type, alignment and size setters and getters, `obs_transition_save()` and the fixed duration switch), `libobs/obs-source-transition-size.c.h` (the size, child matrices and tick of a transition: `transition_get_cx()`, `transition_get_cy()`, `transition_recalculate_matrices()`, `transition_recalculate_size()` and `obs_transition_tick()`), `libobs/obs-source-transition-slots.c.h` (the child slots of a transition: `obs_transition_clear()`, `obs_transition_enum_sources()` and the swap), `libobs/obs-source-transition-start.c.h` (the transition start checks and child handover of `libobs/obs-source-transition.c.h`), `libobs/obs-source-transition-switch.c.h` (the start and set of a transition, `obs_transition_start()` and `obs_transition_set()`; C shims in `obs-source-seam`), `libobs/obs-source-transition-video.c.h` (the video render of a transition, `obs_transition_video_render()`, `obs_transition_video_render2()`, `obs_transition_video_get_color_space()` and `obs_transition_video_render_direct()`; C shims in `obs-source-seam`), the rest of `libobs/obs-source-transition.c.h` (the audio render, init and free of a transition, `obs_transition_audio_render()`, `obs_transition_init()` and `obs_transition_free()`; C shims in `obs-source-seam`), `libobs/obs-source-video-tick.c.h` (the per-frame decisions of `obs_source_video_tick()` and `async_tick()`) and `libobs/obs-source-volume.c.h` (the volume snap of `get_source_volume()` and the apply decisions of `apply_audio_volume()`) and `libobs/obs-source-volume-mul.c.h` (the volume multiply kernels of `multiply_output_audio()` and `multiply_vol_data()`), and `libobs/obs-source-weak-predicates.c.h` (`obs_weak_source_expired()` and `obs_weak_source_references_source()`, with true-on-NULL expiry and identity preserved after expiry), and `libobs/obs-source-default-flags.c.h` (`obs_source_set_default_flags()`, exact uint32 replacement and NULL diagnostics) |
| `obs-source-seam/` | The C shims of the `obs-source` ports that call back into libobs through a seam: so far `libobs/obs-source-transition-access.c.h` (`ffi::source_transition_access`, over `libobs/obs-source-transition-seam.h`, `obs_source_get_ref()` and `obs_transition_set()`), `libobs/obs-source-transition-restore.c.h` (`ffi::source_transition_restore`, over `libobs/obs-source-transition-seam.h`, `obs_data_get_*()` and the libobs source calls), `libobs/obs-source-transition-settings.c.h` (`ffi::source_transition_settings`, over the same seam and `obs_data_set_*()`), `libobs/obs-source-transition-size.c.h` (`ffi::source_transition_size`, over the same seam and the libobs source, render target and math calls), `libobs/obs-source-transition-slots.c.h` (`ffi::source_transition_slots`, over the same seam and the libobs source calls), `libobs/obs-source-transition-stop.c.h` (`ffi::source_transition_stop`, over the same seam and the libobs source calls), `libobs/obs-source-transition-switch.c.h` (`ffi::source_transition_switch`, over the same seam, the libobs source calls and the size port), `libobs/obs-source-transition-video.c.h` (`ffi::source_transition_video`, over the same seam, the stop and size ports, the libobs source calls and the graphics calls) and the rest of `libobs/obs-source-transition.c.h`, the audio render, init and free (`ffi::source_transition`, over the same seam, the libobs source, audio and graphics calls and the stop shims). They implement the `obs-source` core's traits and live apart from it because they reference symbols only libobs has: the `*_steps_rust` C tests link the staticlib on its own, and a shim sharing an `obs-source` object with the code they test would pull in the hidden seam and most of the staticlib. Only `libobs-rust` links it (see its README). |
| `obs-audio-monitoring/` | Ports of `libobs/audio-monitoring/*` (so far `pulse/pulseaudio-stream-flags.c.h`, `pulse/pulseaudio-monitor-format.c.h`, `pulse/pulseaudio-monitor-steps.c.h`, `pulse/pulseaudio-wrapper.c.h`, `pulse/pulseaudio-output.c.h`, `monitor-delay.c.h`, `monitor-speaker-layout.c.h`, `monitor-video-sync.c.h`, `osx/coreaudio-pacing.c.h` and `osx/coreaudio-device-rules.c.h`) |
| `obs-audio-controls/` | Port of `libobs/obs-audio-controls.c.h` |
| `obs-core/` | Ports of the units extracted from `libobs/obs.c.h`, `libobs/obs-module.c.h` and `libobs/obs-audio.c.h`, and `libobs/obs-audio.c.h` itself (the audio tick, `audio_callback()`): so far `libobs/obs-video-plan.c.h` (the video output plan), `libobs/obs-context-names.c.h` (the context names), `libobs/obs-source-load.c.h` (the source load migration and value rules), `libobs/obs-core-setup-rules.c.h`, `libobs/obs-core-setup-rules-ms.c.h` and `libobs/obs-core-setup-rules-task.c.h` (the reset gates, audio buffering ticks and milliseconds, command line copy, data file search, data path, latest input type, monitoring device, frame-count, task queue route and video level rules), `libobs/obs-module-paths.c.h` (the module search paths), `libobs/obs-module-load-rules.c.h` and `libobs/obs-module-load-rules-skip.c.h` (the module load rules and the skip ladder), `libobs/obs-module-register-copy.c.h` (the registration size rules), `libobs/obs-module-names.c.h` (module names and files), `libobs/obs-module-lists.c.h` (the module list calls, over `libobs/obs-module-lists-seam.h`), `libobs/obs-module-locale.c.h` (the module locale files), `libobs/obs-module-source-rules.c.h` (the source registration rules), `libobs/obs-module-type-rules.c.h` (the output, encoder and service registration rules), `libobs/obs-audio-mix.c.h` (the audio tick arithmetic), `libobs/obs-audio-discard.c.h` (the steps that drop audio from a source's input), `libobs/obs-audio-min-ts.c.h` (the per-source decisions of the minimum audio timestamp step); of `libobs/util/source-profiler.c.h` (per-source tick and render timing), which reads core state; of `libobs/obs-view-api.c.h` (views); and of `libobs/obs-video-copy-plan.c.h` (the output frame copy plan and scale effect choice, from `libobs/obs-video.c.h`); and of `libobs/obs-video-frame-copy.c.h` (the output frame copy that runs that plan, from `libobs/obs-video.c.h`); and of `libobs/obs-video-output-step.c.h` (the per-frame video output step decisions, from `libobs/obs-video.c.h`), `libobs/obs-video-pacing.c.h` (the frame pacing decisions of `video_sleep()`, from `libobs/obs-video.c.h`), `libobs/obs-video-frame-timing.c.h` (the tick time and frame statistics of the graphics thread loop, from `libobs/obs-video.c.h`); and of `libobs/obs-canvas-draw.c.h` (the canvas texture draw and display clear decisions, from `libobs/obs.c.h` and `libobs/obs-display.c.h`); and `libobs/obs-display.c.h` itself (the display, over the display seam); and of `libobs/obs-canvas-rules.c.h` (the canvas flag rules and setter checks, from `libobs/obs-canvas.c.h`); and of `libobs/obs-canvas-lifecycle.c.h` with `libobs/obs-canvas-public-constructors.c.h` and `libobs/obs-canvas-save-load.c.h` (the canvas construction, destruction, video reset and saved form, from `libobs/obs-canvas.c.h`); and of `libobs/obs-nix-system-info.c.h` (the Linux and BSD system info parsing of the startup log, from `libobs/obs-nix.c.h`); and of `libobs/obs-nix-log-rules.c.h` (the startup log's distribution, Flatpak and desktop rules, from `libobs/obs-nix.c.h` and `libobs/obs-nix-os-release.h`); and of `libobs/obs-win-crash-report.c.h` (the Windows crash report rules, from `libobs/obs-win-crash-handler.c.h`); and of `libobs/obs-win-crash-handler-text.c.h` (the Windows crash report's text, from `libobs/obs-win-crash-handler.c.h`); and of `libobs/obs-win-crash-handler-rules.c.h` (the Windows crash handler's decisions, from `libobs/obs-win-crash-handler.c.h`); and of `libobs/obs-windows-symbol-paths.c.h` (the Windows debug symbol search path rules, from `libobs/obs-windows.c.h`); and of `libobs/obs-windows-system-info.c.h` (the Windows system info log rules, from `libobs/obs-windows.c.h`) |
| `obs-nvenc/`, `obs-nvenc-plugin/` | Port of the `plugins/obs-nvenc` CUDA/NVENC loader, and the staticlib that plugin links |
| `obs-filters/`, `obs-filters-plugin/` | Port of the device-independent DSP in `plugins/obs-filters` (Phase 7: the gain, invert polarity, noise gate, expander, upward compressor and noise suppression sample loops, and the envelope and gain steps of the limiter and the compressor), and the staticlib that plugin links. One intentional difference: the expander's gain is never above 0 dB; the C skips that limit in one path, for a state the filter does not reach |
| `obs-outputs/`, `obs-outputs-plugin/` | Port of the packet writers in `plugins/obs-outputs` (so far the FLV tags and AMF metadata of `flv-mux.c.h`, the HEVC decoder configuration record of `rtmp-hevc.c.h`, the AV1 record and packets of `rtmp-av1.c.h`, and the boxes, packet queues and sample tables of `mp4-mux.c.h`; intentional differences: a cut HEVC parameter set that the C reads past, and an AV1 sequence header that the C never returns from, give no header, and empty HEVC data, which stops the C, gives an empty one; Opus data too short for its channel mapping, which the C reads past, gives no `dOps` box), and the staticlib that plugin links, which also holds happy-eyeballs |
| `obs-mux-protocol/` | Port of the pipe protocol between `plugins/obs-ffmpeg` and its `obs-ffmpeg-mux` helper (#7693). Damaged messages the C accepted are errors: a header cut off part way, an unknown type, a track or codec header outside the recording's tracks, a file name above 128 KiB and a codec header above `INT_MAX - 64` bytes |
| `obs-mux-helper/`, `obs-mux-helper-plugin/` | Port of the core of the `obs-ffmpeg-mux` helper process (`plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.c.h`, #7693): the options, the writer thread, file splits and the packet loop. The FFmpeg calls are in `mux-ffmpeg.c.h`. The staticlib builds with the `release-unwind` profile, so that a panic still completes the recording. Intentional differences: a frame rate of 0 is an error, not a division by zero; one write above the 256 MiB queue limit does not hang; a failed writer releases a waiting FFmpeg; a muxer that reads the file back (`movflags=faststart`, `cues_to_front`, `add_keyframe_index`) first waits until all of it is written (#7970); an error in the trailer, the last write or the close of a file is an error at exit, and a split goes on with the next file (#7971) |
| `obs-linux-pipewire/`, `obs-linux-pipewire-plugin/` | Port of the pure parts of `plugins/linux-pipewire` (so far the frame layout, the frame pacer and the reconnect policy), and the staticlib that plugin links. One intentional difference: each value of a chunk is read once, because the server can change it at any time, and a refused buffer leaves the frame untouched |
| `obs-happy-eyeballs/`, `obs-happy-eyeballs-plugin/` | Port of `shared/happy-eyeballs` (RFC 6555 IPv6-first TCP fast fallback), and its staticlib for targets that link no other Rust; `plugins/obs-outputs` takes it from `obs-outputs-plugin` |
| `obs-ipc-util/`, `obs-ipc-util-plugin/` | Port of game capture's helpers (#7695, Windows): the named-pipe server of `shared/ipc-util` (game capture listens on it for the graphics hook's log) and the start of the inject helper process (`plugins/win-capture/inject-helper-start.h`), and the staticlib the hybrid `OBS::ipc-util` links; the pipe client stays C because the hook runs inside games |
| `obs-media-playback/`, `obs-media-playback-plugin/` | Port of `shared/media-playback` (#7691), complete: the C left is the FFmpeg calls (FFmpeg stays) and the host tables the Rust calls through. Ported: the decoder and its packet queue, `media-playback/decode.c.h`, the playback clock, `clock.c.h`, the frame description, `frame-format.c.h`, the requests to the media and preload cache threads, `control.c.h`, what the media thread asks of FFmpeg when it opens and seeks, `open-options.c.h`, the preload cache's playback cursor, `cursor.c.h`, its thread's loop, `cache-thread.c.h`, the media thread's loop, `media-thread.c.h`, the frame pump, `frame-pump.c.h`, the frame build, `frame-build.c.h`, the open and the seek, `open-seek.c.h`, the FFmpeg glue's order, `media-glue.c.h`, the public lifecycle, `media-life.c.h`, and the preload cache's public lifecycle and send glue, `cache-life.c.h`, and the staticlib `plugins/obs-ffmpeg` links. The `rust/obs-media-playback/fuzz` target `media_open` opens damaged files through the hybrid C, the Rust and the host's FFmpeg |
| `obs-gpu-status/`, `obs-frontend/` | GPU acceleration status (#846), and the staticlib the frontend links |
| `obs-fallback-warning/` | The shared warning for fallbacks that lower security (#2218): when a dialog shows, how it ends, the countdown and the log line |
| `obs-dock-layout/` | The dock layout model of the main window (#5230): the dock sizes the user wants, kept apart from window changes, and the resizes that put them back |
| `obs-output-filename/`, `obs-output-filename-ffi/` | The recording, replay buffer, screenshot and stream-dump file names (#6114): format expansion with Windows-reserved character folding, and the exclusive `O_EXCL` name reservation and stream-dump owner. The `-ffi` crate compiles the C ABI apart from the safe core, so the frontend's Rust test binary does not resolve the C allocators the shims return |
| `obs-c-oracle/` | Test-only: original C sources compiled with `oracle_` symbols for layout and differential tests |
| `libobs-rust/` | The single staticlib linked into production hybrid `libobs` |
| `obs-studio-rust/` | Standalone CLI that starts, stops and inspects OBS streaming over obs-websocket v5. Named after the product, with no release tags of its own (`docs/rust-port/naming.md`) |
| `tools/linux-validate/` | Docker harness that builds libobs with the Rust ports OFF and ON |
| `tools/tier2-validate/` | macOS/Windows Tier 2 (C tests plus exported symbols, OFF vs ON), used by CI |

## Running the tests

PR CI is the merge gate, so opening a PR is enough.
Core merge-queue batches also run Windows and macOS Rust tests and Tier 2
before merging. `CI Gate ✅` requires both native Tier 2 jobs to succeed;
a skipped native lane cannot validate a Rust/libobs batch. PR path selection
stays unchanged, and the queue shares native validation across up to five PRs.

For faster feedback, the optional local gate runs the same checks as CI's Linux jobs:

```sh
./lint          # clang-format, gersemi, rustfmt, clippy (~8 s)
./unittest      # Rust Tiers 1-3, then Tier 2 in Docker (~40 s warm)
uvx --from git+https://github.com/zackees/ci.yml@a1917ce76598904ce515cd7eec83450c317ea6f2 ci-lint local-gate run
```

The last command stamps the commit, so CI skips the Linux Rust test and Tier 2 jobs for that PR.
The individual commands are:

```sh
soldr cargo test --workspace                               # Tiers 1-3
soldr cargo clippy --workspace --all-targets -- -D warnings
soldr cargo fmt --all --check
rust/tools/linux-validate/run.sh                           # Tier 2: C tests + ABI, OFF vs ON
rust/tools/linux-validate/run.sh --repeat 100 --tests 'test_threading|test_task'  # + flake check
```

CI runs these in `.github/workflows/build-project.yaml` (jobs `rust-tests`,
`rust-linux-tier2`, `rust-tier2`).

The normal application links, installs and packages hybrid `libobs`: completed
Rust ports plus unported C/C++. Rust is required. Compatibility tests explicitly
request `OBS_BUILD_C_REFERENCE=ON` and build `libobs-c-reference`, excluded from
normal builds and installation. Tier 2 runs the unchanged tests against both
and compares their exported symbols. `OBS_LIBOBS_BACKEND=C` is temporary rollback;
`OBS_BRAND_RUST` controls product identity independently. See
[hybrid-build.md](../docs/rust-port/hybrid-build.md) and the unchanged release gates.

## Ported so far

The private output starting/encoder-demand queries use lazy safe Rust decisions with C-owned atomic loads (`obs-output::output_starting_queries`); the original C unit remains the reference and differential oracle.

Each port has its own record in [`rust/README.d/`](README.d/): one small
Markdown file per port, holding that port's row of the port table. A port
adds one new file instead of a row in a shared table, so two ports that each
add a record merge without a conflict.

To add a port, create `rust/README.d/<crate>-<unit>.md`, named after the
Rust cell of its row (`obs-core::enum_modules` →
`rust/README.d/obs-core-enum_modules.md`), with the row in it:

```markdown
# `obs-core::enum_modules`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-enum-modules.c.h` | `obs-core::enum_modules` | What moved, and how it was verified. |
```

When two ports share one Rust unit (`obs-core::view`,
`obs-graphics::effect_parser`, ...), both file names also carry the C source
stem (`obs-core-view--obs-view-api.md`). `uv run python
ci/rust_readme_ports.py --check` reports the exact name a record needs.

To read every port at once, build the full table without committing it:

```sh
uv run python ci/rust_readme_ports.py --table
```

It prints the rows sorted by C source. `rust/README.md` holds no port rows:
`uv run python -m unittest ci/test_rust_readme.py` fails if one is added
here.

## obs-studio-rust

`obs-studio-rust` is a small client for a running OBS (Tools → WebSocket
Server Settings must be enabled):

```sh
obs-studio-rust status                           # stream: live 00:01:02.345, ...
obs-studio-rust --password secret start          # or OBS_WEBSOCKET_PASSWORD=secret
obs-studio-rust --host 192.168.1.5 --port 4455 stop
obs-studio-rust --host ::1 status
obs-studio-rust --host '[::1]' status             # IPv6 brackets are optional
obs-studio-rust toggle
obs-studio-rust version
```

For scripts and agents, add `--json` before or after the command:

```sh
obs-studio-rust --json status
obs-studio-rust version --json
```

This prints one compact JSON value containing the server's full `responseData`,
including fields omitted from the default text output. A response without data
prints `null`; an empty object remains `{}`. Errors still go to stderr with a
nonzero exit status, so scripts should check the exit status as well as parse
stdout. Local `--help` and `--version` keep their text output.

Binaries are cross-compiled from Linux with
[cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild):

```sh
for t in x86_64-unknown-linux-musl x86_64-pc-windows-gnu x86_64-apple-darwin aarch64-apple-darwin; do
  cargo-zigbuild build --release --locked -p obs-studio-rust --target "$t"
done
```

Published binaries go on the app's `obs-studio-rust-v*` releases; the
`obs-stream-rust-v0.1.0` tag is retired.
