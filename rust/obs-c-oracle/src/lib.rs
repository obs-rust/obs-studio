//! Test-only: the original libobs C sources compiled with `oracle_`-prefixed
//! symbols, used as the reference in Tier 2 layout tests and Tier 3
//! differential tests (`docs/rust-port/testing-policy.md`). Delete each
//! oracle together with the C source it wraps.
//!
//! Exempt from the port crates' `deny(unsafe_code)` and from the platform
//! boundary Dylint (#297, #323): every item here is a raw `extern "C"`
//! binding to the original C, so `unsafe` and per-OS `cfg` are the crate's
//! purpose. It is a dev-dependency only and never links into libobs.
//!
//! Also compiles the original libobs sources itself: `oracle/platform.c` and
//! `oracle/platform_nix_posix.c` include `util/platform-conversions.c.h` and
//! `util/platform-nix.c.h` unmodified with their exports renamed, so the platform
//! functions the oracle needs come from libobs rather than from hand copies
//! (they used to live in `oracle/test_stubs.c`, `oracle/platform_conv_host.c`,
//! `oracle/config_file_host.c`, `oracle/file_serializer_host.c` and
//! `oracle/obs_data_host.c`).
//! `oracle/platform_host.c` holds the few that cannot be compiled here: the
//! breakpoint pair, which aborts loudly instead of raising the platform trap,
//! and a weak zero-clock fallback. `oracle/platform.c` itself ends with the
//! `obs_get_video_info` and clock fixtures of `platform-filename.c`.

// Fingerprint of the native inputs build.rs feeds to `cc` (oracle/*.c, *.h,
// the libobs/deps sources it compiles, the flag list). Reading it with
// `env!` records a rustc `env-dep`, which the compilation cache folds into
// this crate's artifact key — without it a native-only change can be served
// a stale cached rlib whose bundled objects predate the change.
const _: &str = env!("OBS_ORACLE_INPUT_HASH");

pub mod add_ready_encoder_group;
pub mod array_serializer;
pub mod audio_callback;
pub mod audio_controls;
pub mod audio_discard;
#[cfg(any(unix, windows))]
pub mod audio_io;
pub mod audio_io_inlines;
pub mod audio_math;
pub mod audio_min_ts;
pub mod audio_mix;
pub mod audio_render;
pub mod audio_resampler_drift;
pub mod audio_resampler_plan;
pub mod av1;
pub mod avc;
pub mod base;
pub mod bitstream;
pub mod bmem;
pub mod buffered_file_serializer;
pub mod calldata;
pub mod canvas_draw;
pub mod canvas_rules;
pub mod cf_preprocessor;
pub mod cf_tokenizer;
pub mod cocoa_keys;
pub mod config_file;
pub mod context_names;
pub mod context_runtime;
#[cfg(windows)]
pub mod core_module_loader_win;
pub mod core_setup_rules;
pub mod coreaudio_device_rules;
pub mod coreaudio_enum_devices;
pub mod coreaudio_output;
pub mod coreaudio_pacing;
pub mod crc32;
pub mod darray;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod dbus_inhibit;
pub mod decl;
pub mod deque;
#[cfg(windows)]
pub mod device_enum;
pub mod display;
pub mod dstr;
pub mod dstr_libc;
pub mod effect_destroy;
pub mod effect_lookups;
pub mod effect_param_types;
pub mod effect_params;
pub mod effect_parser_blocks;
pub mod effect_parser_compile;
pub mod effect_parser_entry;
pub mod effect_parser_funcs;
pub mod effect_parser_lifecycle;
pub mod effect_parser_params;
pub mod effect_parser_passes;
pub mod effect_parser_writer;
pub mod effect_passes;
pub mod encoder_audio_start;
pub mod encoder_audio_start_frames;
pub mod encoder_bind;
pub mod encoder_gpu_gates;
pub mod encoder_gpu_rescale;
pub mod encoder_group_reconfig;
pub mod encoder_interleave_info;
pub mod encoder_lifecycle;
pub mod encoder_packet;
pub mod encoder_packet_ts;
pub mod encoder_pause;
pub mod encoder_roi;
pub mod encoder_size;
pub mod file_serializer;
pub mod format_conversion;
pub mod frame_rate;
pub mod gif;
pub mod gif_blocks;
pub mod gif_frame;
pub mod gl_buffers;
pub mod gl_shaderparser;
pub mod gl_textures;
pub mod graphics_immediate;
pub mod graphics_math;
pub mod graphics_sprite;
pub mod graphics_state_stacks;
pub mod happy_eyeballs;
pub mod hevc;
pub mod hotkey_binding_press;
pub mod hotkey_bindings;
pub mod hotkey_name_map;
pub mod hotkey_pair;
pub mod hotkey_pair_call;
pub mod hotkey_press;
pub mod hotkey_save_load;
pub mod hotkey_translations;
pub mod image_file;
pub mod image_orient;
pub mod image_pq_scrgb;
pub mod image_rgba64;
pub mod image_route;
pub mod image_wic_checks;
#[cfg(windows)]
pub mod inject_helper_start;
#[cfg(windows)]
pub mod ipc_pipe_server;
pub mod key_combination_host_posix;
pub mod lexer;
pub mod lzw;
pub mod media_cache_life;
pub mod media_cache_thread;
pub mod media_clock;
pub mod media_control;
pub mod media_cursor;
pub mod media_decode;
pub mod media_frame_build;
pub mod media_frame_format;
pub mod media_frame_pump;
pub mod media_media_glue;
pub mod media_media_life;
pub mod media_media_thread;
pub mod media_open_options;
pub mod media_open_seek;
pub mod media_remux;
pub mod missing_files;
pub mod module_lists;
pub mod module_load_rules;
pub mod module_load_rules_skip;
pub mod module_locale;
pub mod module_names;
pub mod module_paths;
pub mod module_register_copy;
pub mod module_source_rules;
pub mod module_type_rules;
pub mod monitor_delay;
pub mod monitoring_mix_outputs;
pub mod monitoring_mix_period;
pub mod nal;
pub mod nix_hotkey_state;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod nix_inhibit;
pub mod nix_log_rules;
pub mod nix_system_info;
#[cfg(target_os = "linux")]
pub mod nix_system_log;
pub mod nix_wayland_key_names;
pub mod nix_wayland_keys;
pub mod nix_wayland_seats;
pub mod nix_x11_hotkeys;
pub mod nix_x11_input;
pub mod nix_x11_keys;
pub mod null_monitoring;
pub mod obs_nvenc;
pub mod obs_properties;
pub mod output_begin;
pub mod output_caption;
pub mod output_caption_text;
pub mod output_delay;
pub mod output_enum_types_with_protocol;
pub mod output_interleave;
pub mod output_pause;
pub mod output_protocols;
pub mod output_raw_audio;
pub mod output_raw_audio_trim;
pub mod output_reconnect;
pub mod output_slots;
pub mod output_start;
pub mod output_stop;
pub mod output_stop_stats;
pub mod output_video_checks;
pub mod parity;
pub mod path_extension;
pub mod pipe;
#[cfg(target_os = "macos")]
pub mod platform_cocoa;
pub mod platform_conversions;
pub mod platform_file;
pub mod platform_filename;
pub mod platform_mkdirs;
#[cfg(unix)]
pub mod platform_nix;
pub mod platform_number;
pub mod platform_time;
#[cfg(all(windows, target_env = "msvc"))]
pub mod platform_windows;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod portal_inhibit;
pub mod portal_shortcut_ids;
pub mod portal_shortcut_sets;
pub mod portal_shortcut_status;
pub mod proc;
pub mod profiler;
pub mod profiler_io;
pub mod profiler_snapshot;
pub mod pulse_enum_devices;
pub mod pulse_format;
pub mod pulse_monitor_steps;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod pulse_output;
pub mod pulse_stream_flags;
pub mod pulse_wrapper;
pub mod scene_audio_actions;
pub mod scene_audio_mix;
pub mod scene_audio_window;
pub mod scene_blend;
pub mod scene_bounds;
pub mod scene_bounds_place;
pub mod scene_coords;
pub mod scene_crop;
pub mod scene_extent;
pub mod scene_group_transform;
pub mod scene_item_names;
pub mod scene_item_order;
pub mod scene_item_transform;
pub mod scene_render_plan;
pub mod scene_transform_update;
pub mod service_getters;
pub mod shader_param_names;
pub mod shader_param_values;
pub mod shader_parse;
pub mod shader_parser_blocks;
pub mod shader_sampler_convert;
pub mod shutdown_detach;
pub mod signal;
pub mod source_async_pacing;
pub mod source_async_upload;
pub mod source_audio_input;
pub mod source_audio_input_path;
pub mod source_audio_output;
pub mod source_audio_place;
pub mod source_audio_render;
pub mod source_audio_settings;
pub mod source_audio_timing;
pub mod source_audio_volume_apply;
pub mod source_color_space;
pub mod source_conversion_plan;
pub mod source_deinterlace;
pub mod source_deinterlace_draw;
pub mod source_deinterlace_pacing;
pub mod source_deinterlace_select;
pub mod source_draw_plan;
pub mod source_duplicate;
pub mod source_filter_chain;
pub mod source_frame_copy;
pub mod source_load;
pub mod source_media_admission;
pub mod source_monitoring;
pub mod source_profiler;
pub mod source_ptm_gate;
pub mod source_render_route;
pub mod source_size;
pub mod source_transition;
pub mod source_transition_access;
pub mod source_transition_clock;
pub mod source_transition_load;
pub mod source_transition_render;
pub mod source_transition_restore;
pub mod source_transition_sample_time;
pub mod source_transition_settings;
pub mod source_transition_size;
pub mod source_transition_slots;
pub mod source_transition_start;
pub mod source_transition_stop;
pub mod source_transition_switch;
pub mod source_transition_video;
pub mod source_video_tick;
pub mod source_volume;
pub mod source_volume_mul;
pub mod speaker_layout;
pub mod task;
pub mod text_lookup;
pub mod texture_planar_creators;
pub mod texture_render;
pub mod threading;
pub mod utf8;
pub mod util_uint64;
pub mod vec2;
pub mod video_active_states;
pub mod video_copy_plan;
pub mod video_fourcc;
pub mod video_frame;
pub mod video_frame_copy;
pub mod video_frame_timing;
pub mod video_graphics_tasks;
pub mod video_idle_skip;
pub mod video_init_graphics;
pub mod video_io;
pub mod video_io_inlines;
pub mod video_matrices;
pub mod video_mix_init;
pub mod video_mix_reuse;
pub mod video_output_step;
pub mod video_pacing;
pub mod video_plan;
pub mod video_query_idle_frame_state;
pub mod video_render_passes;
pub mod video_render_size;
pub mod video_scaler_plan;
pub mod video_start_ready_encoder_groups;
pub mod video_stop_requested;
pub mod video_unmap_last_surface;
pub mod view;
pub mod view_detach_outputs;
#[cfg(windows)]
pub mod wasapi_enum_devices;
#[cfg(windows)]
pub mod wasapi_output;
pub mod win_crash_handler;
#[cfg(windows)]
pub mod win_crash_handler_body;
pub mod win_crash_handler_rules;
pub mod win_crash_report;
pub mod win_symbol_paths;
pub mod win_system_info;
#[cfg(windows)]
pub mod win_system_log;
pub mod window_helpers_list;
pub mod window_helpers_metadata;
pub mod window_match;
#[cfg(windows)]
pub mod windows_hotkeys;
pub mod windows_keys;

/// Build directory of the original C archive, for symbol-isolation checks.
pub const ORACLE_ARCHIVE_DIR: &str = env!("OUT_DIR");
