#include "libobs/build/libobs.pch.h"

/* What the Rust owner of a source's audio input buffers and their timing
 * (obs-core, ffi/source_audio_buffers.rs, #7708) needs from C: where the
 * fields it owns are, and audio_buf_mutex. The fields stay in struct
 * obs_source, because the unchanged C tests read and write them there;
 * ci/test_audio_buffers_field_access.py lists who else may.
 *
 * The mutex is locked here, not from Rust: on Windows, C and Rust can link
 * two pthread libraries with different mutex types. */

/* the owner checks its channel against this */
_Static_assert(MAX_AUDIO_CHANNELS == 8, "MAX_AUDIO_CHANNELS");

const struct obs_source_audio_buffers_offsets obs_source_audio_buffers_offsets = {
	.input = offsetof(struct obs_source, audio_input_buf),
	.last_input_size = offsetof(struct obs_source, last_audio_input_buf_size),
	.audio_ts = offsetof(struct obs_source, audio_ts),
	.timing_set = offsetof(struct obs_source, timing_set),
	.timing_adjust = offsetof(struct obs_source, timing_adjust),
	.next_audio_sys_ts_min = offsetof(struct obs_source, next_audio_sys_ts_min),
	.resample_offset = offsetof(struct obs_source, resample_offset),
	.sync_offset = offsetof(struct obs_source, sync_offset),
	.last_sync_offset = offsetof(struct obs_source, last_sync_offset),
	.last_output_frame_ts = offsetof(struct obs_source, last_output_frame_ts),
	.own_clock_timing_adjust = offsetof(struct obs_source, own_clock_timing_adjust),
	.own_clock_timing_set = offsetof(struct obs_source, own_clock_timing_set),
	.own_clock_compensation = offsetof(struct obs_source, own_clock_compensation),
	.own_clock_drift = offsetof(struct obs_source, own_clock_drift),
	.pending = offsetof(struct obs_source, audio_pending),
	.pending_stop = offsetof(struct obs_source, pending_stop),
};

void obs_source_audio_buffers_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->audio_buf_mutex);
}

void obs_source_audio_buffers_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->audio_buf_mutex);
}

/* audio_output_buf[0][0]: MAX_AUDIO_MIXES rows of MAX_AUDIO_CHANNELS. Only
 * obs_source_get_audio_mix() asks for it, to hand the buffers out. */
float *const *obs_source_audio_output_buf_field(const obs_source_t *source);
float *const *obs_source_audio_output_buf_field(const obs_source_t *source)
{
	obs_source_audio_share(source);
	return &source->audio_output_buf[0][0];
}
