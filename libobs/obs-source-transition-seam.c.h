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

/* The Rust rules' constants against libobs's, checked in every build: moved
 * from obs-source-transition.c, which only the C reference compiles now. */
_Static_assert(OBS_SOURCE_TRANSITION_CLOCK_MODE_MANUAL == OBS_TRANSITION_MODE_MANUAL, "OBS_TRANSITION_MODE_MANUAL");
_Static_assert(OBS_SOURCE_TRANSITION_CLOCK_SCALE_MAX_ONLY == OBS_TRANSITION_SCALE_MAX_ONLY,
	       "OBS_TRANSITION_SCALE_MAX_ONLY");
_Static_assert(OBS_SOURCE_TRANSITION_CLOCK_SCALE_ASPECT == OBS_TRANSITION_SCALE_ASPECT, "OBS_TRANSITION_SCALE_ASPECT");
_Static_assert(OBS_SOURCE_TRANSITION_CLOCK_SCALE_STRETCH == OBS_TRANSITION_SCALE_STRETCH,
	       "OBS_TRANSITION_SCALE_STRETCH");
_Static_assert(OBS_SOURCE_TRANSITION_CLOCK_CS_SRGB == GS_CS_SRGB, "GS_CS_SRGB");
_Static_assert(OBS_SOURCE_TRANSITION_CLOCK_CS_SRGB_16F == GS_CS_SRGB_16F, "GS_CS_SRGB_16F");
_Static_assert(OBS_SOURCE_TRANSITION_CLOCK_CS_709_EXTENDED == GS_CS_709_EXTENDED, "GS_CS_709_EXTENDED");
_Static_assert(OBS_SOURCE_TRANSITION_CLOCK_CS_709_SCRGB == GS_CS_709_SCRGB, "GS_CS_709_SCRGB");
_Static_assert(sizeof(enum obs_transition_mode) == sizeof(int), "enum obs_transition_mode is passed as int");
_Static_assert(sizeof(enum obs_transition_scale_type) == sizeof(int),
	       "enum obs_transition_scale_type is passed as int");
_Static_assert(sizeof(enum gs_color_space) == sizeof(int), "enum gs_color_space is passed as int");
_Static_assert(OBS_SOURCE_TRANSITION_RENDER_TARGET_B == OBS_TRANSITION_SOURCE_B, "OBS_TRANSITION_SOURCE_B");
_Static_assert(OBS_SOURCE_TRANSITION_RENDER_AUDIO_FRAMES == AUDIO_OUTPUT_FRAMES, "AUDIO_OUTPUT_FRAMES");
_Static_assert(sizeof(enum obs_transition_target) == sizeof(int), "enum obs_transition_target is passed as int");
_Static_assert(OBS_SOURCE_TRANSITION_START_MODE_MANUAL == OBS_TRANSITION_MODE_MANUAL, "OBS_TRANSITION_MODE_MANUAL");
_Static_assert(OBS_SOURCE_TRANSITION_LOAD_TYPE_TRANSITION == OBS_SOURCE_TYPE_TRANSITION, "OBS_SOURCE_TYPE_TRANSITION");
_Static_assert(sizeof(enum obs_source_type) == sizeof(int), "enum obs_source_type is passed as int");
_Static_assert(OBS_SOURCE_TRANSITION_LOAD_SCALE_MAX_ONLY == OBS_TRANSITION_SCALE_MAX_ONLY,
	       "OBS_TRANSITION_SCALE_MAX_ONLY");
_Static_assert(OBS_SOURCE_TRANSITION_LOAD_SCALE_ASPECT == OBS_TRANSITION_SCALE_ASPECT, "OBS_TRANSITION_SCALE_ASPECT");
_Static_assert(OBS_SOURCE_TRANSITION_LOAD_SCALE_STRETCH == OBS_TRANSITION_SCALE_STRETCH,
	       "OBS_TRANSITION_SCALE_STRETCH");

/* Private adapter, not a new public API (obs-source-transition-seam.h). */

bool transition_valid(const obs_source_t *transition, const char *func)
{
	if (!obs_ptr_valid(transition, func))
		return false;
	else if (!obs_source_transition_load_is_transition((int)transition->info.type))
		return false;

	return true;
}

bool transition_active(obs_source_t *transition)
{
	return os_atomic_load_bool(&transition->transitioning_audio) ||
	       os_atomic_load_bool(&transition->transitioning_video);
}

enum obs_transition_scale_type valid_scale_type(int64_t type)
{
	return (enum obs_transition_scale_type)obs_source_transition_load_scale_type(type);
}

obs_source_t *obs_source_transition_seam_get_sources(const obs_source_t *transition, size_t idx)
{
	return transition->transition_sources[idx];
}

void obs_source_transition_seam_set_sources(obs_source_t *transition, size_t idx, obs_source_t *value)
{
	transition->transition_sources[idx] = value;
}

const char *obs_source_transition_seam_get_child_name(const obs_source_t *child)
{
	/* The transition lock protects which child is active, not the child's own
	 * rename (#8027): load the name pointer atomically. */
	return obs_context_name_load(&child->context);
}

bool obs_source_transition_seam_get_source_active(const obs_source_t *transition, size_t idx)
{
	return transition->transition_source_active[idx];
}

void obs_source_transition_seam_set_source_active(obs_source_t *transition, size_t idx, bool value)
{
	transition->transition_source_active[idx] = value;
}

bool obs_source_transition_seam_get_transitioning_video(const obs_source_t *transition)
{
	return os_atomic_load_bool(&transition->transitioning_video);
}

void obs_source_transition_seam_set_transitioning_video(obs_source_t *transition, bool value)
{
	os_atomic_store_bool(&transition->transitioning_video, value);
}

bool obs_source_transition_seam_get_transitioning_audio(const obs_source_t *transition)
{
	return os_atomic_load_bool(&transition->transitioning_audio);
}

void obs_source_transition_seam_set_transitioning_audio(obs_source_t *transition, bool value)
{
	os_atomic_store_bool(&transition->transitioning_audio, value);
}

enum obs_transition_mode obs_source_transition_seam_get_mode(const obs_source_t *transition)
{
	return transition->transition_mode;
}

void obs_source_transition_seam_set_mode(obs_source_t *transition, enum obs_transition_mode value)
{
	transition->transition_mode = value;
}

float obs_source_transition_seam_get_manual_val(const obs_source_t *transition)
{
	return transition->transition_manual_val;
}

void obs_source_transition_seam_set_manual_val(obs_source_t *transition, float value)
{
	transition->transition_manual_val = value;
}

float obs_source_transition_seam_get_manual_target(const obs_source_t *transition)
{
	return transition->transition_manual_target;
}

void obs_source_transition_seam_set_manual_target(obs_source_t *transition, float value)
{
	transition->transition_manual_target = value;
}

float obs_source_transition_seam_get_manual_torque(const obs_source_t *transition)
{
	return transition->transition_manual_torque;
}

void obs_source_transition_seam_set_manual_torque(obs_source_t *transition, float value)
{
	transition->transition_manual_torque = value;
}

float obs_source_transition_seam_get_manual_clamp(const obs_source_t *transition)
{
	return transition->transition_manual_clamp;
}

void obs_source_transition_seam_set_manual_clamp(obs_source_t *transition, float value)
{
	transition->transition_manual_clamp = value;
}

uint64_t obs_source_transition_seam_get_start_time(const obs_source_t *transition)
{
	return transition->transition_start_time;
}

void obs_source_transition_seam_set_start_time(obs_source_t *transition, uint64_t value)
{
	transition->transition_start_time = value;
}

uint64_t obs_source_transition_seam_get_duration(const obs_source_t *transition)
{
	return transition->transition_duration;
}

void obs_source_transition_seam_set_duration(obs_source_t *transition, uint64_t value)
{
	transition->transition_duration = value;
}

uint32_t obs_source_transition_seam_get_cx(const obs_source_t *transition)
{
	return (uint32_t)os_atomic_load_long(&transition->transition_cx);
}

void obs_source_transition_seam_set_cx(obs_source_t *transition, uint32_t value)
{
	os_atomic_store_long(&transition->transition_cx, (long)value);
}

uint32_t obs_source_transition_seam_get_cy(const obs_source_t *transition)
{
	return (uint32_t)os_atomic_load_long(&transition->transition_cy);
}

void obs_source_transition_seam_set_cy(obs_source_t *transition, uint32_t value)
{
	os_atomic_store_long(&transition->transition_cy, (long)value);
}

uint32_t obs_source_transition_seam_get_actual_cx(const obs_source_t *transition)
{
	return (uint32_t)os_atomic_load_long(&transition->transition_actual_cx);
}

void obs_source_transition_seam_set_actual_cx(obs_source_t *transition, uint32_t value)
{
	os_atomic_store_long(&transition->transition_actual_cx, (long)value);
}

uint32_t obs_source_transition_seam_get_actual_cy(const obs_source_t *transition)
{
	return (uint32_t)os_atomic_load_long(&transition->transition_actual_cy);
}

void obs_source_transition_seam_set_actual_cy(obs_source_t *transition, uint32_t value)
{
	os_atomic_store_long(&transition->transition_actual_cy, (long)value);
}

uint32_t obs_source_transition_seam_get_alignment(const obs_source_t *transition)
{
	return transition->transition_alignment;
}

void obs_source_transition_seam_set_alignment(obs_source_t *transition, uint32_t value)
{
	transition->transition_alignment = value;
}

enum obs_transition_scale_type obs_source_transition_seam_get_scale_type(const obs_source_t *transition)
{
	return transition->transition_scale_type;
}

void obs_source_transition_seam_set_scale_type(obs_source_t *transition, enum obs_transition_scale_type value)
{
	transition->transition_scale_type = value;
}

bool obs_source_transition_seam_get_use_fixed_duration(const obs_source_t *transition)
{
	return transition->transition_use_fixed_duration;
}

void obs_source_transition_seam_set_use_fixed_duration(obs_source_t *transition, bool value)
{
	transition->transition_use_fixed_duration = value;
}

uint32_t obs_source_transition_seam_get_fixed_duration(const obs_source_t *transition)
{
	return transition->transition_fixed_duration;
}

void obs_source_transition_seam_set_fixed_duration(obs_source_t *transition, uint32_t value)
{
	transition->transition_fixed_duration = value;
}

gs_texrender_t *obs_source_transition_seam_get_texrender(const obs_source_t *transition, size_t idx)
{
	return transition->transition_texrender[idx];
}

void obs_source_transition_seam_set_texrender(obs_source_t *transition, size_t idx, gs_texrender_t *value)
{
	transition->transition_texrender[idx] = value;
}

void obs_source_transition_seam_get_matrix(const obs_source_t *transition, size_t idx, struct matrix4 *out)
{
	matrix4_copy(out, &transition->transition_matrices[idx]);
}

void obs_source_transition_seam_set_matrix(obs_source_t *transition, size_t idx, const struct matrix4 *value)
{
	matrix4_copy(&transition->transition_matrices[idx], value);
}

int obs_source_transition_seam_lock(obs_source_t *transition)
{
	return pthread_mutex_lock(&transition->transition_mutex);
}

int obs_source_transition_seam_unlock(obs_source_t *transition)
{
	return pthread_mutex_unlock(&transition->transition_mutex);
}

int obs_source_transition_seam_trylock(obs_source_t *transition)
{
	return pthread_mutex_trylock(&transition->transition_mutex);
}

int obs_source_transition_seam_lock_textures(obs_source_t *transition)
{
	return pthread_mutex_lock(&transition->transition_tex_mutex);
}

int obs_source_transition_seam_unlock_textures(obs_source_t *transition)
{
	return pthread_mutex_unlock(&transition->transition_tex_mutex);
}

int obs_source_transition_seam_trylock_textures(obs_source_t *transition)
{
	return pthread_mutex_trylock(&transition->transition_tex_mutex);
}

bool obs_source_transition_seam_call_start(obs_source_t *transition)
{
	if (!transition->info.transition_start)
		return false;
	transition->info.transition_start(transition->context.data);
	return true;
}

bool obs_source_transition_seam_call_stop(obs_source_t *transition)
{
	if (!transition->info.transition_stop)
		return false;
	transition->info.transition_stop(transition->context.data);
	return true;
}

void obs_source_transition_seam_dosignal(obs_source_t *transition, const char *signal_obs, const char *signal_source)
{
	obs_source_dosignal(transition, signal_obs, signal_source);
}

uint64_t obs_source_transition_seam_get_video_time(void)
{
	return obs_video_stats_frame_time(&obs->video.stats);
}

void *obs_source_transition_seam_get_context_data(const obs_source_t *transition)
{
	return transition->context.data;
}

gs_texture_t *obs_source_transition_seam_get_transparent_texture(void)
{
	return obs->video.transparent_texture;
}

graphics_t *obs_source_transition_seam_get_graphics(void)
{
	return obs->video.graphics;
}

bool obs_source_transition_seam_get_child_audio_pending(const obs_source_t *child)
{
	return child->audio_pending;
}

bool obs_source_transition_seam_get_child_audio_is_duplicated(const obs_source_t *child)
{
	return child->audio_is_duplicated;
}

float *obs_source_transition_seam_get_child_audio_output_buf(const obs_source_t *child)
{
	return child->audio_output_buf[0][0];
}

void obs_source_transition_seam_read_child_audio_mix(const obs_source_t *child, struct obs_source_audio_mix *audio)
{
	obs_source_read_audio_mix(child, audio);
}

void obs_source_transition_seam_init_mutex_values(obs_source_t *transition)
{
	pthread_mutex_init_value(&transition->transition_mutex);
	pthread_mutex_init_value(&transition->transition_tex_mutex);
}

int obs_source_transition_seam_mutex_init(obs_source_t *transition)
{
	return pthread_mutex_init(&transition->transition_mutex, NULL);
}

int obs_source_transition_seam_tex_mutex_init(obs_source_t *transition)
{
	return pthread_mutex_init(&transition->transition_tex_mutex, NULL);
}

void obs_source_transition_seam_mutex_destroy(obs_source_t *transition)
{
	pthread_mutex_destroy(&transition->transition_mutex);
}

void obs_source_transition_seam_tex_mutex_destroy(obs_source_t *transition)
{
	pthread_mutex_destroy(&transition->transition_tex_mutex);
}
