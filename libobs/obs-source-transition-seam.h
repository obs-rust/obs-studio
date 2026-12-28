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

#pragma once

#include "obs-internal.h"

/* Private adapter, not a new public API: the seam between the transition
 * code and the transition fields of struct obs_source
 * (obs-source-transition-seam.c).
 *
 * - transition_valid(), transition_active() and valid_scale_type(): the
 *   checks every transition file of libobs.core-source asks, moved from
 *   obs-source-transition.c unchanged.
 * - One get and one set per transition field of struct obs_source, each a
 *   single read or write of the field (idx is the slot, 0 or 1, of the
 *   two-slot fields), and lock, unlock and trylock of transition_mutex and
 *   transition_tex_mutex, each a single pthread_mutex_*() call returning its
 *   result. None checks its arguments or takes a lock of its own: a caller
 *   takes the same locks around them as the code that reads the field today.
 * - obs_source_transition_seam_get_child_name(): the context.name of a child
 *   in a slot, read as obs_transition_save() reads it.
 * - obs_source_transition_seam_call_start() and _call_stop(): the type's
 *   transition_start (or transition_stop) callback on the context data, when
 *   it has one; each returns whether it had one.
 * - obs_source_transition_seam_dosignal(): obs_source_dosignal(), signal_obs
 *   on the core's handler (unless NULL, or the source is private) and
 *   signal_source on the transition's (unless NULL), both passed through.
 * - obs_source_transition_seam_get_video_time(): the latest video frame's
 *   time. It takes obs->video.stats.mutex, which its callers take with
 *   transition_mutex held.
 * - obs_source_transition_seam_get_context_data(): the transition's
 *   context.data, which the type's render and audio mix callbacks get.
 * - obs_source_transition_seam_get_transparent_texture() and _get_graphics():
 *   the core's obs->video.transparent_texture and obs->video.graphics, each
 *   a single read.
 * - obs_source_transition_seam_get_child_audio_pending() and
 *   _get_child_audio_is_duplicated(): a child's audio_pending and
 *   audio_is_duplicated. They take no lock: the audio render reads them with
 *   transition_mutex held and none of the child's.
 * - obs_source_transition_seam_get_child_audio_output_buf(): a child's
 *   audio_output_buf[0][0], the start of the one block its output buffers
 *   share. The audio render copies TOTAL_AUDIO_SIZE bytes from it (every mix
 *   and channel), which only that one allocation makes valid.
 * - obs_source_transition_seam_init_mutex_values(): pthread_mutex_init_value()
 *   on transition_mutex, then transition_tex_mutex.
 * - obs_source_transition_seam_mutex_init() and _tex_mutex_init():
 *   pthread_mutex_init() of transition_mutex (or transition_tex_mutex) with
 *   no attributes, returning its result; _mutex_destroy() and
 *   _tex_mutex_destroy(): pthread_mutex_destroy() of the same.
 *
 * Hidden in libobs: not EXPORT. */

bool transition_valid(const obs_source_t *transition, const char *func);
bool transition_active(obs_source_t *transition);
enum obs_transition_scale_type valid_scale_type(int64_t type);

obs_source_t *obs_source_transition_seam_get_sources(const obs_source_t *transition, size_t idx);
void obs_source_transition_seam_set_sources(obs_source_t *transition, size_t idx, obs_source_t *value);
const char *obs_source_transition_seam_get_child_name(const obs_source_t *child);
bool obs_source_transition_seam_get_source_active(const obs_source_t *transition, size_t idx);
void obs_source_transition_seam_set_source_active(obs_source_t *transition, size_t idx, bool value);
bool obs_source_transition_seam_get_transitioning_video(const obs_source_t *transition);
void obs_source_transition_seam_set_transitioning_video(obs_source_t *transition, bool value);
bool obs_source_transition_seam_get_transitioning_audio(const obs_source_t *transition);
void obs_source_transition_seam_set_transitioning_audio(obs_source_t *transition, bool value);
enum obs_transition_mode obs_source_transition_seam_get_mode(const obs_source_t *transition);
void obs_source_transition_seam_set_mode(obs_source_t *transition, enum obs_transition_mode value);
float obs_source_transition_seam_get_manual_val(const obs_source_t *transition);
void obs_source_transition_seam_set_manual_val(obs_source_t *transition, float value);
float obs_source_transition_seam_get_manual_target(const obs_source_t *transition);
void obs_source_transition_seam_set_manual_target(obs_source_t *transition, float value);
float obs_source_transition_seam_get_manual_torque(const obs_source_t *transition);
void obs_source_transition_seam_set_manual_torque(obs_source_t *transition, float value);
float obs_source_transition_seam_get_manual_clamp(const obs_source_t *transition);
void obs_source_transition_seam_set_manual_clamp(obs_source_t *transition, float value);
uint64_t obs_source_transition_seam_get_start_time(const obs_source_t *transition);
void obs_source_transition_seam_set_start_time(obs_source_t *transition, uint64_t value);
uint64_t obs_source_transition_seam_get_duration(const obs_source_t *transition);
void obs_source_transition_seam_set_duration(obs_source_t *transition, uint64_t value);
uint32_t obs_source_transition_seam_get_cx(const obs_source_t *transition);
void obs_source_transition_seam_set_cx(obs_source_t *transition, uint32_t value);
uint32_t obs_source_transition_seam_get_cy(const obs_source_t *transition);
void obs_source_transition_seam_set_cy(obs_source_t *transition, uint32_t value);
uint32_t obs_source_transition_seam_get_actual_cx(const obs_source_t *transition);
void obs_source_transition_seam_set_actual_cx(obs_source_t *transition, uint32_t value);
uint32_t obs_source_transition_seam_get_actual_cy(const obs_source_t *transition);
void obs_source_transition_seam_set_actual_cy(obs_source_t *transition, uint32_t value);
uint32_t obs_source_transition_seam_get_alignment(const obs_source_t *transition);
void obs_source_transition_seam_set_alignment(obs_source_t *transition, uint32_t value);
enum obs_transition_scale_type obs_source_transition_seam_get_scale_type(const obs_source_t *transition);
void obs_source_transition_seam_set_scale_type(obs_source_t *transition, enum obs_transition_scale_type value);
bool obs_source_transition_seam_get_use_fixed_duration(const obs_source_t *transition);
void obs_source_transition_seam_set_use_fixed_duration(obs_source_t *transition, bool value);
uint32_t obs_source_transition_seam_get_fixed_duration(const obs_source_t *transition);
void obs_source_transition_seam_set_fixed_duration(obs_source_t *transition, uint32_t value);
gs_texrender_t *obs_source_transition_seam_get_texrender(const obs_source_t *transition, size_t idx);
void obs_source_transition_seam_set_texrender(obs_source_t *transition, size_t idx, gs_texrender_t *value);
void obs_source_transition_seam_get_matrix(const obs_source_t *transition, size_t idx, struct matrix4 *out);
void obs_source_transition_seam_set_matrix(obs_source_t *transition, size_t idx, const struct matrix4 *value);
int obs_source_transition_seam_lock(obs_source_t *transition);
int obs_source_transition_seam_unlock(obs_source_t *transition);
int obs_source_transition_seam_trylock(obs_source_t *transition);
int obs_source_transition_seam_lock_textures(obs_source_t *transition);
int obs_source_transition_seam_unlock_textures(obs_source_t *transition);
int obs_source_transition_seam_trylock_textures(obs_source_t *transition);
bool obs_source_transition_seam_call_start(obs_source_t *transition);
bool obs_source_transition_seam_call_stop(obs_source_t *transition);
void obs_source_transition_seam_dosignal(obs_source_t *transition, const char *signal_obs, const char *signal_source);
uint64_t obs_source_transition_seam_get_video_time(void);
void *obs_source_transition_seam_get_context_data(const obs_source_t *transition);
gs_texture_t *obs_source_transition_seam_get_transparent_texture(void);
graphics_t *obs_source_transition_seam_get_graphics(void);
bool obs_source_transition_seam_get_child_audio_pending(const obs_source_t *child);
bool obs_source_transition_seam_get_child_audio_is_duplicated(const obs_source_t *child);
float *obs_source_transition_seam_get_child_audio_output_buf(const obs_source_t *child);
void obs_source_transition_seam_read_child_audio_mix(const obs_source_t *child, struct obs_source_audio_mix *audio);
void obs_source_transition_seam_init_mutex_values(obs_source_t *transition);
int obs_source_transition_seam_mutex_init(obs_source_t *transition);
int obs_source_transition_seam_tex_mutex_init(obs_source_t *transition);
void obs_source_transition_seam_mutex_destroy(obs_source_t *transition);
void obs_source_transition_seam_tex_mutex_destroy(obs_source_t *transition);
