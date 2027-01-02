# Ownership field classes per struct

Read this page before an ownership port, when classifying a struct's fields.
The ownership rules and procedures are in the
[testing policy](testing-policy.md#ownership-ports).

### Field classes per struct

Measured on master `f0b6fc55c` with a libclang pass over the live unity groups
and the C tests. It counts a write through a pointer to an object that libobs
may have created as a write on a live object. Before you port a group, search
`test/cmocka` for its fields again, because tests are added every day. The tests
named are examples, without their `test_` prefix; "by hand" means that the
test writes the list only on an object it built. "Live C" lists files, apart
from accessors, that use an R field and must be ported or changed first.

The hotkey, module, service and display tables below (#7784) were measured on
master `f99fe5e83b` by inspecting the headers, the live C and the C tests; they
are not a libclang pass. `uv run ci/live_c_ratchet.py --report` at that commit
reports 590 live files and 37,133 lines (core: 520 files / 27,168 lines),
including 512 accessor files / 25,009 lines, plus 1,038 ported reference files
/ 65,436 lines. No port is done here; these tables inform Phase 13 (#7682) and
#7701.

#### `obs_context_data`, `obs_weak_ref` (#7689, #7702)

`obs_context_data` has no state slot, so there is no place for an M or R value.
Until a unit gives the values another home (a slot, or for the links a registry,
#7702), every field of this struct is C-stored, with one owner. M and R below say
what the C tests allow after that.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Reference counts | `refs`, `weak_refs` | C | `encoder_destroy`, `enum_sources`, `source_video_render` |
| Control block pointer | `control` | C (#7689) | `canvas_channel_getter`, `output_strong_ref` |
| Name and plugin data | `name`, `data` | C | `output_get_name`, `output_start` |
| Identity | `uuid`, `type`, `private`, `destroy`, `owner` | M | `object_ref`, `canvas_readonly_getters` |
| Settings and handlers | `settings`, `signals`, `procs` | M | `encoder_defaults_dispatch`, `output_handler_getters` |
| List links | `next`, `prev_next` | M | `encoder_destroy`, `output_destroy` |
| Hash links | `hh`, `hh_uuid` | R | none. Live C: `obs.c.h`, `obs-canvas.c.h`, `obs-shutdown-detach.c.h` |
| Hotkeys | `hotkeys`, `hotkey_pairs` | R | none. Live C: `obs-hotkey.c.h` |
| Hotkey data | `hotkey_data` | M | `encoder_create` |
| Rename cache | `rename_cache` | R | none |
| Locks | `mutex`, `rename_cache_mutex` | C | `output_create`, `pthread_init_failures` |

So Rust allocates and frees the control block (#7689), but its counts stay at
the offsets of `struct obs_weak_ref`, as atomics in place.

The registries of #7702 write `next` and `prev_next` under the type's mutex. A
remove reads `prev_next` before it takes that mutex, as an atomic, because C
tests pin that an unlisted context takes no lock.
`ci/test_context_registry_access.py` refuses other uses in live C.

#### `obs_source` (#7690, #7703, #7708)

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Embedded structs | `context` (above), `info` | C, not moved | `canvas_render`, `audio_seam` |
| Flags at creation | `default_flags`, `last_obs_ver`, `owns_info_id` | M | `source_default_flags` |
| User flags | `flags` | C | `source_duplicate` |
| Activation, destruction | `show_refs`, `activate_refs`, `destroying`, `defer_update_count` | C | `source_activate`, `source_audio_input` |
| Visible state | `removed`, `temp_removed`, `active`, `showing`, `enabled`, `texcoords_centered` | M | `source_removed`, `source_video_tick_entry` |
| Audio timing | `timing_set`, `timing_adjust`, `last_frame_ts`, `last_output_frame_ts`, `last_sys_timestamp`, `audio_ts` | C | `source_async_update_video`, `audio_clock_drift` |
| Audio timing, next packet | `resample_offset`, `next_resample_in_ts`, `next_audio_ts_min`, `next_audio_sys_ts_min` | M | `source_audio_input`, `source_show_preloaded_video` |
| Own audio clock | `own_clock_timing_adjust`, `own_clock_timing_set`, `own_clock_drift` | R | none |
| Audio input buffers | `audio_input_buf`, `last_audio_input_buf_size` | C | `source_audio_output`, `audio_clock_drift` |
| Audio output buffers | `audio_output_buf`, `audio_mix_buf`, `audio_pending`, `audio_is_duplicated` | C | `source_audio_render_entry`, `scene_audio_render` |
| Known-zero output | `audio_output_zero_channels` | C, with `audio_output_buf` | none |
| Audio state | `audio_failed`, `audio_active`, `pending_stop`, `sample_info`, `resampler`, `audio_data`, `audio_storage_size`, `last_sync_offset` | M | `source_audio_input`, `source_audio_active` |
| Audio tick list | `next_audio_source`, `prev_next_audio_source` | M | `audio_seam`, `source_init_finalize_state` |
| Volume and mixers | `volume`, `user_volume`, `muted`, `user_muted`, `sync_offset`, `audio_mixers` | C | `source_duplicate`, `source_audio_volume_apply` |
| Balance | `balance` | R | none |
| Audio actions | `audio_actions` | C | `source_audio_volume_apply` |
| Callback lists | `audio_cb_list`, `caption_cb_list` | C | `source_audio_capture_callbacks`, `source_caption_callbacks` |
| Audio profiler counters | `audio_queue_frames`, `audio_buffering_added_ms`, `audio_frames_dropped`, `audio_restarts`, `audio_filter_ns`, `audio_filter_calls`, `audio_filter_max_ns` | R | none |
| Async frames | `async_frames`, `async_cache`, `cur_async_frame`, `prev_async_frame` | C | `source_async_cache`, `source_output_video_internal` |
| Async preload frame | `async_preload_frame` | M | `source_preload_video_internal` |
| Async playback | `async_active`, `async_rendered`, `async_textures_stale`, `async_update_texture`, `async_unbuffered`, `async_decoupled`, `async_last_rendered_ts` | C | `source_async_update_video`, `source_async_tick_entry` |
| Async format and size | `async_format`, `async_width`, `async_height`, `async_full_range`, `async_trc`, `async_gpu_conversion`, `async_channel_count`, `async_texture_formats`, `async_convert_width`, `async_convert_height`, `async_rotation`, `async_flip`, `async_linear_alpha` | M | `source_async_texture_size`, `source_frame_wrappers` |
| Async cache format | `async_cache_format`, `async_cache_width`, `async_cache_height`, `async_cache_full_range`, `async_cache_trc` | C, with `async_cache` (#7690) | `source_async_cache` |
| Clock compensation | `async_compensation`, `own_clock_compensation`, `last_async_compensation` | M | `source_async_flag_pair` |
| Async textures | `async_textures`, `async_prev_textures` | C | `source_async_texture_size` |
| Render targets | `async_texrender`, `async_prev_texrender`, `color_space_texrender` | M | `source_async_textures`, `source_convert_render` |
| Async profiler counters | `async_queue_seen`, `async_frames_received`, `async_frames_dropped`, `async_frames_refused` | R | none |
| Deinterlacing | `deinterlace_mode`, `deinterlace_top_first`, `deinterlace_offset`, `deinterlace_frame_ts`, `deinterlace_effect`, `deinterlace_half_duration` | M | `source_deinterlace_seam` |
| Deinterlacing, per tick | `deinterlace_rendered` | C | `source_video_tick_entry` |
| Filter list | `filters` | C | `source_enum_filters`, `source_filter_index` (both by hand) |
| Filter links | `filter_parent`, `filter_target`, `rendering_filter` | M | `source_filter_relationship_getters` |
| Filter walks | `filter_walk_state`, owned by Rust (#7703) | R | none |
| Filter rendering | `filter_texrender` | C | `source_video_tick_entry` |
| Filter rendering, private | `allow_direct`, `filter_bypass_active` | R | none |
| Backdrop | `backdrop_enabled` | R | none. Live C: `obs.c.h` |
| Hotkey ids | `mute_unmute_key`, `push_to_mute_key`, `push_to_talk_key`, `monitor_on_off_key` | M | `source_audio_hotkeys` |
| Push to mute or talk | `push_to_mute_enabled`, `push_to_mute_pressed`, `user_push_to_mute_pressed`, `push_to_mute_delay`, `push_to_mute_stop_time`, `push_to_talk_enabled`, `push_to_talk_pressed`, `user_push_to_talk_pressed`, `push_to_talk_delay`, `push_to_talk_stop_time` | C | `source_muted_volume` |
| Transition progress | `transition_start_time`, `transition_duration`, `transition_mode`, `transition_manual_val`, `transition_manual_target`, `transition_manual_torque`, `transitioning_video`, `transitioning_audio` | C | `source_transition_audio` |
| Transition state | `transition_source_active`, `transition_texrender`, `transition_actual_cx`, `transition_actual_cy` | M | `source_transition_audio`, `source_base_size` |
| Transition setup | `transition_sources`, `transition_manual_clamp`, `transition_alignment`, `transition_cx`, `transition_cy`, `transition_fixed_duration`, `transition_use_fixed_duration`, `transition_scale_type`, `transition_matrices` | R | none |
| Monitoring | `monitoring_type` | C | `source_audio_output` |
| Monitoring switch | `monitoring_enabled` | M | `audio_seam` |
| Monitor | `monitor`, `monitor_only_muted`, `monitoring_mix_source` | R | none. Live C: `monitoring-mix.c.h` |
| Media actions | `media_actions` | C | `source_media_actions` |
| Canvas | `canvas` | C | `scene_size`, `scene_dimensions` |
| Other | `private_settings` | M | `source_private_settings` |
| Locks | `filter_mutex`, `async_mutex`, `audio_buf_mutex`, `audio_actions_mutex`, `audio_mutex`, `audio_cb_mutex`, `caption_cb_mutex`, `media_actions_mutex`, `transition_mutex`, `transition_tex_mutex` | C | `source_init_state`, `source_filter_backup` |

#### `obs_scene`, `obs_scene_item` (#7704)

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Scene | `source`, `is_group` | M | `scene_group_queries`, `scene_source_getters` |
| Scene size | `custom_size`, `cx`, `cy`, `absolute_coordinates`, `last_width`, `last_height` | C | `scene_duplicate` |
| Scene, private | `id_counter`, `list_generation` | R | none |
| Item list | `first_item`, `prev`, `next` | M | `scene_group_enum_items`, `sceneitem_order_position` |
| Item count | `ref` | C | `sceneitem_release` |
| Item state | `removed`, `active_refs`, `user_visible` | M (done, #7704) | `sceneitem_addref`, `scene_item_state_getters`, `sceneitem_remove` |
| Item selection | `selected`, `locked` | M | `scene_item_state_getters` |
| Item visibility | `visible` | C | `scene_audio_render` |
| Item identity | `id`, `is_group`, `is_scene`, `source` | M | `scene_group_queries`, `scene_item_id` |
| Item parent | `parent` | C | `sceneitem_force_update_transform` |
| Item transform input | `pos`, `scale`, `rot`, `align`, `bounds_type`, `absolute_coordinates`, `last_width`, `last_height`, `scale_ref`, `bounds` | C | `sceneitem_force_update_transform`, `scene_item_coords` |
| Item bounds and crop | `bounds_align`, `crop_to_bounds`, `bounds_crop`, `crop` | M | `scene_item_bounds_setters`, `scene_item_crop_setter` |
| Item transform output | `output_scale`, `draw_transform`, `box_transform`, `box_scale` | M | `sceneitem_matrix_getters` |
| Item deferral | `update_transform`, `defer_update` | C | `sceneitem_force_update_transform` |
| Item group resize | `defer_group_resize` | M | `sceneitem_addref` |
| Item group resize, private | `update_group_resize` | R | none |
| Item hotkeys | `toggle_visibility` | M | `scene_add_internal` |
| Item blending | `scale_filter`, `blend_method`, `blend_type` | M | `scene_item_blending_method` |
| Item texture, audio actions | `item_render`, `audio_actions` | C | `scene_video_tick`, `scene_audio_render` |
| Item transitions | `show_transition`, `hide_transition`, `show_transition_duration`, `hide_transition_duration`, `private_settings` | M | `scene_item_transition_getters` |
| Locks | `video_mutex`, `audio_mutex`, `actions_mutex` | C | `scene_item_bounds_getters`, `scene_audio_actions` |

#### `obs_canvas`, `obs_view` (#7713)

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Canvas flags | `flags` | M | `canvas_flags_getter`, `canvas_render` |
| Canvas video info | `ovi` | C | `scene_canvas_size`, `scene_dimensions` |
| Canvas sources | `sources` | C | `canvas_clear_mix` (by hand) |
| Canvas sources lock | `sources_mutex` | R | none |
| Canvas mix | `mix` | C | `core_texture_activity`, `get_video` |
| Embedded structs | `context`, `view` | C, not moved | `canvas_render` |
| View | `channels`, `type` | M (done, #6149) | `canvas_render`, `canvas_channel_getter` |
| View lock | `channels_mutex` | C | `canvas_channel_getter` |

#### `obs_output` (#7705, #7714)

`obs-output.c.h` is live C that still writes many of these fields.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Embedded structs | `context` (above), `info` | C, not moved | `output_can_begin_data_capture` |
| Activity | `active`, `starting`, `data_active`, `valid`, `stop_code`, `paused`, `pause` | C | `output_actual_start`, `output_signal_stop` |
| Stop flags | `stop_state` | R (done, #7705) | none |
| End-capture thread | `end_data_capture_thread` | R (done, #7705) | none |
| End-capture flags | `end_data_capture_thread_active`, `end_data_capture_thread_joinable` | M (done, #7705) | `encoder_shutdown_unstarted`, `output_destroy`, `output_end_data_capture` |
| Reconnect threads | `reconnect_thread`, `reconnect_thread_active`, `reconnect_threads_running` | M (done, #7705) | `output_reconnect_thread_end`, `output_reconnect_route`, `output_signal_stop` |
| Reconnecting | `reconnecting` | C | `output_reconnect_thread_end` |
| Events | `stopping_event`, `reconnect_stop_event` | C | `output_actual_stop` |
| Reconnect timing | `reconnect_retries`, `reconnect_retry_cur_msec`, `reconnect_retry_exp` | C | `output_signal_stop` |
| Reconnect settings | `reconnect_retry_sec`, `reconnect_retry_max`, `reconnect_callback` | M | `output_create`, `output_reconnect_callback` |
| Packet queue | `interleaved_packets`, `queue_order` | C | `output_interleave` (by hand) |
| Queue batch, keyframe groups | `interleaver_max_batch_size`, `keyframe_group_tracking` | C | `output_begin_data_capture`, `output_actual_stop` |
| Interleave timing | `received_video`, `received_audio`, `video_offsets`, `audio_offsets`, `highest_video_ts`, `highest_audio_ts` | M | `output_interleave` |
| Packet lists | `pkt_callbacks`, `encoder_packet_times` | C | `output_interleave` (by hand) |
| Delay | `delay_data`, `delay_sec`, `active_delay_ns`, `delay_active`, `delay_capturing`, `delay_restart_refs` | C | `output_start`, `output_stop` |
| Delay settings | `delay_flags`, `delay_cur_flags`, `delay_callback` | M | `output_delay` |
| Captions | `caption_tracks` | C | `output_actual_start` |
| Counters at start | `starting_drawn_count`, `starting_lagged_count`, `total_frames`, `delivered_packet` | C | `output_actual_start`, `output_begin_data_capture` |
| Raw audio and video | `video`, `audio`, `audio_start_ts`, `video_start_ts`, `audio_size`, `planes`, `sample_rate` | C | `output_begin_data_capture` |
| Raw audio buffers | `audio_buffer`, `total_audio_frames`, `audio_data` | R | none. Live C: `obs-output.c.h` |
| Encoders and service | `video_encoders`, `audio_encoders`, `service` | C | `output_can_begin_data_capture` |
| Size | `scaled_width`, `scaled_height` | C | `output_video_encoder_setters` |
| Conversion, mixers | `video_conversion`, `video_conversion_set`, `audio_conversion`, `audio_conversion_set`, `mixer_mask` | M | `output_conversion_callbacks`, `output_mixer_setters` |
| Other | `owns_info_id`, `last_error_message`, `profiler_serial` | M | `output_create`, `output_get_last_error` |
| Profiler | `profiler` | R | none. Live C: `obs-output.c.h` |
| Locks | `interleaved_mutex`, `delay_mutex`, `pkt_callbacks_mutex` | C | `output_delay`, `output_interleave` |

#### `obs_encoder`, `obs_encoder_group` (#7706)

`obs-video-gpu-encode.c.h` is live C that still writes some of these fields.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Embedded structs | `context` (above), `info`, `orig_info` | C, not moved | `encoder_create` |
| Started state | `active`, `paused`, `pause`, `initialized`, `gpu_encode_failed` | C | `encoder_initialize`, `encoder_start` |
| Connections | `callbacks`, `outputs` | C | `encoder_start`, `encoder_outputs` |
| Pairing | `paired_encoders`, `first_received` | C | `encoder_shutdown` |
| Group membership | `encoder_group` | M | `encoder_group_lifecycle` |
| Timing | `start_ts`, `start_ts_set`, `offset_usec`, `cur_pts`, `timebase_num`, `timebase_den`, `frame_rate_divisor_counter`, `encoder_packet_times` | C | `encoder_shutdown`, `encoder_unbind_video` |
| Timing, read only | `first_raw_ts`, `frame_rate_divisor`, `fps_override`, `encoded_frames` | M | `encoder_media_getters`, `encoder_counter_getters` |
| Video size | `scaled_width`, `scaled_height`, `original_video` | C | `output_video_encoder_setters`, `encoder_unbind_video` |
| Video settings | `gpu_scale_type`, `preferred_format`, `preferred_space`, `preferred_range`, `media` | M | `encoder_preferred_color_setters` |
| Audio format | `samplerate`, `planes`, `blocksize`, `framesize`, `framesize_bytes`, `mixer_idx`, `audio_output_buffer` | M | `encoder_audio_buffers` |
| Audio input | `audio_input_buffer` | C | `encoder_audio_buffers` (by hand) |
| Regions of interest | `roi`, `roi_increment` | C | `encoder_roi_state_getters` (by hand) |
| Reconfigure | `reconfigure_requested`, `last_handled_reconfigure_request` | M | `encoder_update` |
| Reconfigure, private | `last_reconfigure_request` | R | none |
| Other | `owns_info_id`, `last_error_message` | M | `encoder_error_ownership` |
| Profiler | `profile_encoder_encode_name`, `profiler_serial`, `profiler_ns`, `profiler_calls`, `profiler_max_ns` | R | none |
| Locks | `init_mutex`, `callbacks_mutex`, `outputs_mutex`, `roi_mutex`, `last_error_mutex` | C | `encoder_init` |
| Group members | `encoders` | C | `encoder_group_lifecycle` |
| Group state | `num_encoders_started`, `start_timestamp`, `reconfigure_request`, `next_pts`, `encoders_updated_next_pts`, `encoders_reconfigured`, `reconfigure_again` | C | `encoder_group_move`, `encoder_remove_connection` |
| Group settings | `destroy_on_stop`, `frame_rate_divisors_lcm` | M | `encoder_group_lifecycle` |
| Group lock | `mutex` of the group | C | `encoder_group_lifecycle` |

#### `obs_core_video_mix` (#7707)

Most of this struct is private already. Its live C users are `obs-video.c.h`,
`obs-video-gpu-encode.c.h`, `obs.c.h` and `obs-windows.c.h`, which #7707 ports.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Identity | `view`, `video`, `ovi`, `mix_audio` | M | `audio_seam`, `canvas_video_getter` |
| Raw activity | `raw_active` | C | `video_active` |
| Activity | `gpu_encoder_active`, `using_nv12_tex`, `using_p010_tex` | M | `video_active`, `core_texture_activity` |
| Main texture | `render_texture`, `texture_rendered` | M | `get_main_texture` |
| Mapped surfaces | `mapped_surfaces` | M | `video_unmap_last_surface` |
| GPU encoders | `gpu_encoders`, `gpu_encoder_mutex` | C | `encoder_error_stop` |
| Textures and surfaces | `active_copy_surfaces`, `copy_surfaces`, `convert_textures`, `convert_textures_encode`, `copy_surfaces_encode`, `backdrop_texture`, `output_texture`, `lanczos_temp_texture`, `render_space`, `texture_requested`, `textures_copied`, `texture_converted`, `cur_texture` | R | none |
| Frame info queues | `vframe_info_buffer`, `vframe_info_buffer_gpu` | R | none |
| Previous activity | `gpu_was_active`, `raw_was_active`, `was_active` | R | none |
| GPU encode thread | `gpu_encode_thread_handle` (Rust, #7707), `gpu_encode_signal` (Rust, #7707), `gpu_encode_pending_posts`, `gpu_encode_frames` (Rust, #7707) | R | none |
| GPU encode teardown | `gpu_encode_gate` (Rust, #7707: the lifecycle mutex, teardown condition, tearing-down flag and stop-waiter count) | R | none |
| Conversion | `gpu_conversion`, `conversion_techs`, `conversion_needed`, `conversion_width_i`, `conversion_height_i`, `color_matrix` | R | none |
| Encoder-only mix | `encoder_only_mix`, `encoder_refs` | R | none |

#### Core state (#7702, #7707, #7708, #7715, #7716)

Fields of `obs_core_video`, `obs_core_audio` and `obs_core_data`. `obs.c.h` is
the main live C user.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Video thread | `video_thread`, `thread_initialized` | R | none |
| Video reset lock | `reset_mutex` | C until `obs.c.h` is ported, then R | none |
| Video timing | `video_frame_interval_ns`, `stats`, `sdr_white_level`, `hdr_nominal_peak_level`, `graphics` | M | `video_level_queries`, `video_info_query` |
| Video timing, private | `video_half_frame_interval_ns` | R | none |
| Mix and group lists | `mixes`, `ready_encoder_groups` | C | `canvas_clear_mix`, `video_start_ready_encoder_groups` |
| Video tasks | `tasks` of `obs_core_video` | R | none |
| Effects that tests set | `default_effect`, `solid_effect`, `bicubic_effect`, `lanczos_effect`, `area_effect`, `bilinear_lowres_effect`, `transparent_texture` and the eight `deinterlace_*_effect` fields | M | `video_scale_effect_pointers`, `source_deinterlace_seam` |
| Other effects | `default_rect_effect`, `opaque_effect`, `repeat_effect`, `conversion_effect`, `premultiplied_alpha_effect`, `point_sampler`, `backdrop_pass` | R | none |
| Audio tick lists | `render_order`, `root_nodes`, `buffered_timestamps`, `tasks` of `obs_core_audio` | C | `audio_seam` |
| Audio buffering | `audio`, `buffered_ts`, `buffering_wait_ticks`, `total_buffering_ticks`, `max_buffering_ticks`, `fixed_buffer`, `monitoring_duplicating_source` | M | `audio_info_queries`, `audio_seam` |
| Audio monitoring | `monitors`, `monitoring_device_name`, `monitoring_device_id`, `monitoring_mix`, `mutexes_initialised` | R | none. Live C: `audio-monitoring/` |
| Registries of outputs, encoders, services | `first_output`, `first_encoder`, `first_service` | R, done (#7702): NULL in the hybrid | none |
| Registries of sources, canvases | `sources`, `public_sources`, `canvases`, `named_canvases` | R, done (#7702): NULL in the hybrid | none |
| Unnamed objects | `unnamed_index` | R | none |
| Audio source and display lists | `first_audio_source`, `first_display`, `main_canvas`, `valid` | M | `audio_seam`, `display_seam` |
| Render callbacks | `draw_callbacks`, `rendered_callbacks` | C | `main_render_callbacks_api` |
| Other lists | `tick_callbacks`, `sources_to_tick`, `protocols`, `private_data` | R | none |
| Locks that tests name | `task_mutex` (video and audio), `encoder_group_mutex`, `mixes_mutex`, `audio_sources_mutex`, `displays_mutex`, `draw_callbacks_mutex`, `canvases_mutex` | C | `audio_seam`, `main_render_callbacks_api` |
| Locks that only live C names | `sources_mutex`, `outputs_mutex`, `encoders_mutex`, `services_mutex`, `monitoring_mutex` | C until that C is ported, then R | none |

#### `obs_hotkey`, `obs_hotkey_pair`, `obs_hotkey_binding` (#7784)

`obs_hotkey` and `obs_hotkey_pair` share crash class #7741 (fixed in
`30959ea7e8`): releasing a scene item unregistered its visibility hotkey pair
before disconnecting the source's "rename" handler, so a rename on another
thread could still set the pair descriptions and write freed hotkeys (a
heap-use-after-free, and a double free on hybrid). No known crash class for
`obs_hotkey_binding`.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| `obs_hotkey` callback state | `pressed` | C | `hotkey_binding_press_steps`, `hotkey_press_steps` |
| `obs_hotkey` identity and callbacks | `id`, `name`, `description`, `func`, `data`, `registerer_type`, `registerer`, `pair_partner_id` | M | `hotkey_identity_getters`, `hotkey_object_getters`, `hotkey_binding_getters`, `hotkey_dispatch`, `hotkey_pair_steps` |
| `obs_hotkey` hash link | `hh` | R | none. Live C: `obs-hotkey.c.h` |
| `obs_hotkey_pair` latches | `pressed0`, `pressed1` | C | `hotkey_pair_steps` |
| `obs_hotkey_pair` identity and callbacks | `pair_id`, `id`, `func`, `data` | M | `hotkey_pair_steps`, `source_audio_hotkeys`, `source_mute_monitor_hotkeys`, `hotkey_unregister_entry` |
| `obs_hotkey_pair` hash link | `hh` | M | `hotkey_unregister_entry` |
| `obs_hotkey_binding` identity | `key`, `hotkey_id`, `hotkey` | M | `hotkey_binding_getters`, `hotkey_dispatch`, `hotkey_press_steps` |
| `obs_hotkey_binding` press state | `pressed` | C | `hotkey_binding_press_steps` |
| `obs_hotkey_binding` modifier latch | `modifiers_match` | C | `hotkey_press_steps` |

#### `obs_hotkeys_background`

`obs-nix-portal-shortcuts.c.h` is live C that writes most of these fields. No
known crash class.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| State and identity | `state`, `flags`, `error`, `app_id` | C | `hotkey_background_clear_shortcuts`, `hotkey_background_state`, `portal_shortcuts` |
| Portal callbacks | `shortcut_id`, `shortcut_trigger`, `wake`, `wake_data` | C | `hotkey_combination_background_id`, `hotkey_background_trigger`, `hotkey_background_control` |
| Pending work | `retry`, `configure` | C | `hotkey_background_control` |
| Shortcut list | `shortcuts` | C | `hotkey_background_clear_shortcuts`, `hotkey_background_enum`, `portal_shortcuts` |
| Shortcut entries | `combo`, `trigger`, `bound` (each `shortcuts` element) | C | `hotkey_background_clear_shortcuts`, `hotkey_background_enum` |
| Probe flag | `probe` | M | `hotkey_background_control` |

#### `obs_core_hotkeys`

No known crash class. `obs-hotkey.c.h` is the live owner;
`obs-nix-portal-shortcuts.c.h` and the platform files below write fields from
outside it.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Lock | `mutex` | C | `portal_shortcuts`, `wayland_hotkeys`, `hotkey_binding_press_steps` |
| Hash tables | `hotkeys`, `hotkey_pairs` | C | `hotkey_dispatch`, `hotkey_unregister_entry` |
| Binding list | `bindings` | C | `hotkey_dispatch`, `hotkey_binding_press_steps`, `hotkey_press_steps` |
| Thread handle and events | `hotkey_thread`, `hotkey_thread_initialized`, `ready_event` | R | none |
| Stop event | `stop_event` | C | `portal_shortcuts`, `wayland_hotkeys` |
| Next ID | `next_id` | R | none. Live C: `obs-hotkey.c.h` |
| Next pair ID | `next_pair_id` | M | `hotkey_unregister_entry` |
| Name map | `name_map_init_token`, `name_map` | R | none |
| Host key order and poll hooks | `saved_volume_keys_swapped`, `poll_begin`, `poll_end` | C until `obs-nix.c.h` and `obs-nix-x11.c.h` are ported, then R | none |
| Platform context | `platform_context` | C until `obs-cocoa.m.h`, `obs-nix-x11.c.h`, `obs-nix-wayland.c.h`, `obs-windows-hotkeys-adapter.c.h` and `obs-windows-hotkeys.c.h` are ported, then R | none |
| Press controls | `thread_disable_press`, `strict_modifiers` | M | `hotkey_background_press`, `hotkey_binding_press_steps`, `hotkey_getters_characterization`, `hotkey_inject_entry`, `hotkey_pair_steps`, `hotkey_press_steps`, `portal_shortcuts`, `wayland_hotkeys` |
| Callback routing | `reroute_hotkeys`, `router_func`, `router_func_data` | M | `hotkey_dispatch`, `hotkey_binding_press_steps`, `hotkey_press_steps` |
| Signals | `signals` | M | `hotkey_background_press`, `hotkey_binding_press_steps`, `hotkey_getters_characterization`, `hotkey_load`, `hotkeys_background_status_changed`, `hotkey_pair_steps`, `hotkey_press_steps`, `portal_shortcuts`, `wayland_hotkeys` |
| Embedded background | `background` | C, not moved | `hotkey_background_clear_shortcuts`, `hotkey_background_control`, `portal_shortcuts` |
| Key translations | `translations` | M | `hotkey_key_translation` |
| Default descriptions | `mute`, `unmute`, `push_to_mute`, `push_to_talk`, `sceneitem_show`, `sceneitem_hide`, `monitor_on`, `monitor_off` | R | none |

#### `obs_module`, `obs_disabled_module`, `obs_module_path`

No known crash class. `obs-module-metadata-adapter.c.h` (live) reads the module
paths, library, metadata and callback fields. `obs_disabled_module` is named by
neither live C nor a C test, so all its fields, including its lists, are R.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| `obs_module` identity and state | `mod_name`, `loaded`, `module_type`, `next` | M | `create_disabled_module`, `module_post_load`, `module_lists_seam` |
| `obs_module` paths and metadata | `file`, `bin_path`, `data_path`, `module`, `metadata` | M | `create_disabled_module`, `module_metadata`, `module_load_metadata` |
| `obs_module` callbacks | `load`, `unload`, `post_load`, `set_locale`, `get_string`, `free_locale`, `ver`, `set_pointer`, `name`, `description`, `author` | M | `create_disabled_module`, `module_post_load`, `set_locale`, `module_metadata`, `module_locale_getters` |
| `obs_module` load state | `load_state` | C | `encoder_module`, `output_module`, `source_module`, `create_disabled_module` |
| `obs_module` lists | `sources`, `outputs`, `encoders`, `services` | C | `module_lists_seam`, `create_disabled_module`, `encoder_module`, `output_module` |
| `obs_disabled_module` fields | `mod_name`, `load_state`, `metadata`, `next`, `sources`, `outputs`, `encoders`, `services` | R | none |
| `obs_module_path` fields | `bin`, `data`, `type` | M | `module_lists_seam` |

#### `obs_core` module lists

No known crash class. `obs.c.h` manages these lists; `obs-service.c.h` and the
`obs-*-module-roots.c.h` files read them.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Module heads | `first_module`, `first_disabled_module` | C | `module_lists_seam`, `module_post_load`, `set_locale` |
| Module path list | `module_paths` | C | `module_lists_seam` |
| Safe and disabled module lists | `safe_modules`, `disabled_modules` | C | `module_lists_seam` |

#### `obs_service`

No known crash class.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Embedded structs | `context`, `info` | C, not moved | `service_state`, `service_info_accessors`, `service_handler_getters` |
| Info ID ownership | `owns_info_id` | R | none. Live C: `obs-service.c.h` |
| Lifecycle and output | `active`, `destroy`, `output` | M | `service_state`, `output_destroy` |

#### `obs_display`

No known crash class.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Size and color | `cx`, `cy`, `next_cx`, `next_cy`, `background_color`, `update_color_space`, `enabled`, `swap`, `use_clear_workaround` | M | `display_lifecycle`, `display_render`, `display_seam`, `display_state`, `display_size` |
| List links | `next`, `prev_next` | M | `display_lifecycle`, `display_seam` |
| Callback list | `draw_callbacks` | C | `display_lifecycle`, `display_seam` |
| Locks | `draw_callbacks_mutex`, `draw_info_mutex` | C | `display_lifecycle`, `display_render`, `display_seam`, `display_size` |
