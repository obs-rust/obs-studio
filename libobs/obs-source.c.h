/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

/* Every function of obs-source.c.h is in Rust now: its pieces moved to their
 * own files over the years (the comments below say where), and the last
 * four followed in the obs-source crate (#5605 and the issue that closed
 * this file): obs_source_get_filter_by_name() (filter_by_name),
 * set_filter_index() and obs_source_filter_set_index()
 * (filter_set_order::set_index), the two hidden draws of
 * obs_source_skip_video_filter() (ffi::source_skip_video_filter), and the
 * audio hotkey selectors, which moved to the files that define the
 * callbacks they select.
 *
 * What stays: the declarations the rest of the unity group reads, and the
 * checks below, which compare the constants the ported units decide by
 * against the ones they were ported from. Only the C reference compiles
 * this file now, so nothing here may be defined for the hybrid libobs. */

/* get_source_info2(), the versioned source type lookup, and the hidden
 * export obs_enable_source_type() are in obs-source-info-versioned.c.h
 * (#6014). */

extern char *find_libobs_data_file(const char *file);

/* The public source constructors are in obs-source-public-constructors.c.h
 * (#6010). */

_Static_assert(OBS_SOURCE_DUPLICATE_TYPE_FILTER == OBS_SOURCE_TYPE_FILTER, "OBS_SOURCE_TYPE_FILTER");
_Static_assert(OBS_SOURCE_DUPLICATE_TYPE_SCENE == OBS_SOURCE_TYPE_SCENE, "OBS_SOURCE_TYPE_SCENE");
_Static_assert(OBS_SOURCE_DUPLICATE_DO_NOT_DUPLICATE == OBS_SOURCE_DO_NOT_DUPLICATE, "OBS_SOURCE_DO_NOT_DUPLICATE");
_Static_assert(OBS_SOURCE_DUPLICATE_DUP_REFS == OBS_SCENE_DUP_REFS, "OBS_SCENE_DUP_REFS");
_Static_assert(OBS_SOURCE_DUPLICATE_DUP_COPY == OBS_SCENE_DUP_COPY, "OBS_SCENE_DUP_COPY");
_Static_assert(OBS_SOURCE_DUPLICATE_DUP_PRIVATE_REFS == OBS_SCENE_DUP_PRIVATE_REFS, "OBS_SCENE_DUP_PRIVATE_REFS");
_Static_assert(OBS_SOURCE_DUPLICATE_DUP_PRIVATE_COPY == OBS_SCENE_DUP_PRIVATE_COPY, "OBS_SCENE_DUP_PRIVATE_COPY");

/* obs_source_destroy(), with is_audio_source() and requires_canvas(), is in
 * obs-source-destroy.c.h (#5998); obs_source_destroy_defer(), which it
 * queues on the destruction thread, with obs_source_frame_decref(), in
 * obs-source-destroy-defer.c.h (#6001). */

/* The source type owner registry (obs_register_source_owner(),
 * obs_source_get_registered_owner(), obs_source_owners_free()) and
 * obs_source_get_owner_mod_name() are in obs-source-owners.c.h (#6018). */

_Static_assert(MEDIA_ACTION_NONE == OBS_SOURCE_MEDIA_ACTION_NONE, "MEDIA_ACTION_NONE");
_Static_assert(MEDIA_ACTION_PLAY_PAUSE == OBS_SOURCE_MEDIA_ACTION_PLAY_PAUSE, "MEDIA_ACTION_PLAY_PAUSE");
_Static_assert(MEDIA_ACTION_RESTART == OBS_SOURCE_MEDIA_ACTION_RESTART, "MEDIA_ACTION_RESTART");
_Static_assert(MEDIA_ACTION_STOP == OBS_SOURCE_MEDIA_ACTION_STOP, "MEDIA_ACTION_STOP");
_Static_assert(MEDIA_ACTION_NEXT == OBS_SOURCE_MEDIA_ACTION_NEXT, "MEDIA_ACTION_NEXT");
_Static_assert(MEDIA_ACTION_PREVIOUS == OBS_SOURCE_MEDIA_ACTION_PREVIOUS, "MEDIA_ACTION_PREVIOUS");
_Static_assert(MEDIA_ACTION_SET_TIME == OBS_SOURCE_MEDIA_ACTION_SET_TIME, "MEDIA_ACTION_SET_TIME");
_Static_assert(sizeof(enum media_action_type) == sizeof(int), "enum media_action_type is passed as int");

/* obs_source_video_tick() (declared in obs-internal.h, no EXPORT), with the
 * declarations of process_media_actions() and async_tick() and the checks
 * of the flags it asks about, is in obs-source-video-tick-entry.c.h
 * (#5964). */

/* maximum buffer size */
#define MAX_BUF_SIZE (1000 * AUDIO_OUTPUT_FRAMES * sizeof(float))

/* time threshold in nanoseconds to ensure audio timing is as seamless as
 * possible */
#define TS_SMOOTHING_THRESHOLD 70000000ULL

/* obs-source-audio-timing.c decides with the same thresholds */
_Static_assert(OBS_SOURCE_AUDIO_TS_SMOOTHING_THRESHOLD == TS_SMOOTHING_THRESHOLD, "TS_SMOOTHING_THRESHOLD");
_Static_assert(OBS_SOURCE_AUDIO_MAX_TS_VAR == MAX_TS_VAR, "MAX_TS_VAR");

/* The placement decisions are obs-source-audio-place.c's, on values: each
 * read of the source and each call stays here, in its order. The timestamps
 * are read before get_buf_placement() asks for the sample rate, as they were
 * when the difference was its argument, and audio_ts again after
 * reset_audio_data() has set it. */
_Static_assert(OBS_SOURCE_AUDIO_PLACE_FRAMES == AUDIO_OUTPUT_FRAMES, "AUDIO_OUTPUT_FRAMES");
_Static_assert(OBS_SOURCE_AUDIO_PLACE_MAX_BUF_SIZE == MAX_BUF_SIZE, "MAX_BUF_SIZE");
_Static_assert(OBS_SOURCE_AUDIO_PLACE_MONITOR_ONLY == OBS_MONITORING_TYPE_MONITOR_ONLY, "MONITOR_ONLY");
_Static_assert(sizeof(enum obs_monitoring_type) == sizeof(int), "enum obs_monitoring_type is passed as int");

/* set_async_texture_size() (declared in obs-internal.h, no EXPORT), its
 * init_gpu_conversion() step, get_convert_type() and enum convert_type are
 * in obs-source-async-texture-size.c.h (#5951). */

/* update_async_textures() and update_async_texture() (declared in
 * obs-internal.h, no EXPORT) and their update_async_texrender(),
 * upload_raw_frame(), select_conversion_technique(), need_linear_output()
 * and set_eparam() steps are in obs-source-async-textures.c.h (#5948). */

/* obs_source_update_async_video(), run by source_render_video(), and its
 * check_to_swap_bgrx_bgra() and recreate_async_texture() steps are in
 * obs-source-async-update.c.h (#5938); no EXPORT. */
void obs_source_update_async_video(obs_source_t *source);

/* obs_source_render_async_video(), drawn by source_render_video() and
 * obs_source_skip_video_filter(), and its rotate_async_video() and
 * obs_source_draw_texture() steps are in obs-source-async-render.c.h
 * (#5941); no EXPORT. */
void obs_source_render_async_video(obs_source_t *source);

_Static_assert(OBS_SOURCE_SIZE_TYPE_FILTER == OBS_SOURCE_TYPE_FILTER, "OBS_SOURCE_TYPE_FILTER");
_Static_assert(OBS_SOURCE_SIZE_TYPE_TRANSITION == OBS_SOURCE_TYPE_TRANSITION, "OBS_SOURCE_TYPE_TRANSITION");
_Static_assert(sizeof(enum obs_source_type) == sizeof(int), "enum obs_source_type is passed as int");

/* source_render(), the draw behind obs_source_default_render() and
 * obs_source_main_render(), and its hidden wrapper
 * obs_source_default_render_source_render() (no EXPORT) are in
 * obs-source-convert-render.c.h (#5976). */
void obs_source_default_render_source_render(obs_source_t *source, gs_effect_t *effect);

_Static_assert(sizeof(enum obs_source_type) == sizeof(int), "enum obs_source_type is passed as int");
_Static_assert(sizeof(enum obs_allow_direct_render) == sizeof(int), "enum obs_allow_direct_render is passed as int");
_Static_assert(sizeof(enum gs_color_space) == sizeof(int), "enum gs_color_space is passed as int");
_Static_assert(sizeof(enum gs_color_format) == sizeof(int), "enum gs_color_format is passed as int");

/* obs_source_render_filters() and obs_source_main_render(), the static draws
 * obs_source_video_render() makes, and their hidden wrappers
 * obs_source_video_render_render_filters() and
 * obs_source_video_render_main_render() (no EXPORT) are in
 * obs-source-video-render-draws.c.h (#5972). */
void obs_source_video_render_main_render(obs_source_t *source);

_Static_assert(OBS_SOURCE_COLOR_SPACE_TYPE_FILTER == OBS_SOURCE_TYPE_FILTER, "OBS_SOURCE_TYPE_FILTER");
_Static_assert(OBS_SOURCE_COLOR_SPACE_VIDEO == OBS_SOURCE_VIDEO, "OBS_SOURCE_VIDEO");
_Static_assert(OBS_SOURCE_COLOR_SPACE_ASYNC == OBS_SOURCE_ASYNC, "OBS_SOURCE_ASYNC");
_Static_assert(sizeof(enum gs_color_space) == sizeof(int), "enum gs_color_space is passed as int");
_Static_assert(sizeof(enum obs_source_type) == sizeof(int), "enum obs_source_type is passed as int");

_Static_assert(OBS_SOURCE_FILTER_CHAIN_VIDEO == OBS_SOURCE_VIDEO, "OBS_SOURCE_VIDEO");
_Static_assert(OBS_SOURCE_FILTER_CHAIN_AUDIO == OBS_SOURCE_AUDIO, "OBS_SOURCE_AUDIO");
_Static_assert(OBS_SOURCE_FILTER_CHAIN_ASYNC == OBS_SOURCE_ASYNC, "OBS_SOURCE_ASYNC");
_Static_assert(OBS_SOURCE_FILTER_CHAIN_MOVE_UP == OBS_ORDER_MOVE_UP, "OBS_ORDER_MOVE_UP");
_Static_assert(OBS_SOURCE_FILTER_CHAIN_MOVE_DOWN == OBS_ORDER_MOVE_DOWN, "OBS_ORDER_MOVE_DOWN");
_Static_assert(OBS_SOURCE_FILTER_CHAIN_MOVE_TOP == OBS_ORDER_MOVE_TOP, "OBS_ORDER_MOVE_TOP");
_Static_assert(OBS_SOURCE_FILTER_CHAIN_MOVE_BOTTOM == OBS_ORDER_MOVE_BOTTOM, "OBS_ORDER_MOVE_BOTTOM");

/* reorder_filter_targets() (obs-internal.h, no EXPORT) is in
 * obs-source-reorder-filter-targets.c.h (#6021). set_filter_index() and
 * obs_source_filter_set_index() are in the obs-source crate
 * (filter_set_order::set_index), over the same field adapters as the
 * set-order move beside them. */

/* cache_video() and free_async_cache() (obs-internal.h, no EXPORT), with
 * clean_cache() and the async_cache_key() and async_frame_key() helpers, are
 * in obs-source-async-cache.c.h (#5934). The limits they decide by stay
 * checked here. */
#define MAX_UNUSED_FRAME_DURATION 5
_Static_assert(MAX_UNUSED_FRAME_DURATION == OBS_SOURCE_FRAME_COPY_MAX_UNUSED, "MAX_UNUSED_FRAME_DURATION");

#define MAX_ASYNC_FRAMES 30
_Static_assert(MAX_ASYNC_FRAMES == OBS_SOURCE_FRAME_COPY_MAX_ASYNC_FRAMES, "MAX_ASYNC_FRAMES");

_Static_assert(OBS_SOURCE_AUDIO_INPUT_SMOOTHING_THRESHOLD == TS_SMOOTHING_THRESHOLD, "TS_SMOOTHING_THRESHOLD");
_Static_assert(OBS_SOURCE_AUDIO_INPUT_SPEAKERS_STEREO == SPEAKERS_STEREO, "SPEAKERS_STEREO");
_Static_assert(OBS_SOURCE_AUDIO_INPUT_FORCE_MONO == OBS_SOURCE_FLAG_FORCE_MONO, "OBS_SOURCE_FLAG_FORCE_MONO");
_Static_assert(OBS_SOURCE_AUDIO_INPUT_SINE_LAW == OBS_BALANCE_TYPE_SINE_LAW, "OBS_BALANCE_TYPE_SINE_LAW");
_Static_assert(OBS_SOURCE_AUDIO_INPUT_SQUARE_LAW == OBS_BALANCE_TYPE_SQUARE_LAW, "OBS_BALANCE_TYPE_SQUARE_LAW");
_Static_assert(OBS_SOURCE_AUDIO_INPUT_LINEAR == OBS_BALANCE_TYPE_LINEAR, "OBS_BALANCE_TYPE_LINEAR");
_Static_assert(sizeof(enum audio_format) == sizeof(int), "enum audio_format is passed as int");
_Static_assert(sizeof(enum speaker_layout) == sizeof(int), "enum speaker_layout is passed as int");

/* obs-source-async-pacing.c decides with the same threshold */
_Static_assert(OBS_SOURCE_ASYNC_PACING_MAX_TS_VAR == MAX_TS_VAR, "MAX_TS_VAR");

/* The static draws obs_source_skip_video_filter() makes are in the
 * obs-source crate (ffi::source_skip_video_filter), under the same hidden
 * names in rust-hidden.d. */

_Static_assert(OBS_SOURCE_MONITORING_AUDIO == OBS_SOURCE_AUDIO, "OBS_SOURCE_AUDIO");
_Static_assert(OBS_SOURCE_MONITORING_TYPE_NONE == OBS_MONITORING_TYPE_NONE, "OBS_MONITORING_TYPE_NONE");
_Static_assert(OBS_SOURCE_MONITORING_TYPE_MONITOR_ONLY == OBS_MONITORING_TYPE_MONITOR_ONLY,
	       "OBS_MONITORING_TYPE_MONITOR_ONLY");
_Static_assert(OBS_SOURCE_MONITORING_TYPE_MONITOR_AND_OUTPUT == OBS_MONITORING_TYPE_MONITOR_AND_OUTPUT,
	       "OBS_MONITORING_TYPE_MONITOR_AND_OUTPUT");
_Static_assert(sizeof(enum obs_monitoring_type) == sizeof(int), "enum obs_monitoring_type is passed as int");

/* obs_source_get_filter_by_name() is in the obs-source crate
 * (filter_by_name), beside obs_source_enum_filters() in enum_filters. */

_Static_assert(OBS_SOURCE_MEDIA_CONTROLLABLE == OBS_SOURCE_CONTROLLABLE_MEDIA, "OBS_SOURCE_CONTROLLABLE_MEDIA");
_Static_assert(OBS_SOURCE_MEDIA_STATE_NONE == OBS_MEDIA_STATE_NONE, "OBS_MEDIA_STATE_NONE");
_Static_assert(sizeof(enum obs_media_state) == sizeof(int), "enum obs_media_state is passed as int");

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef MAX_BUF_SIZE
#undef TS_SMOOTHING_THRESHOLD
#undef OBS_SOURCE_AV
#undef MAX_UNUSED_FRAME_DURATION
#undef MAX_ASYNC_FRAMES
