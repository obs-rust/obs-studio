#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_encoded_output_pause() and
 * obs_raw_output_pause() (#6710), the two pause bodies obs_output_pause()
 * runs: the output's encoder slots, each encoder's pause record and paused
 * flag, the output's own record, each record's mutex and fields, the first
 * video encoder index, the core frame interval and the clock. Rust decides
 * which are used and in which order. Hidden in libobs: not EXPORT.
 *
 * The bodies are static in obs-output.c.h's unity group, where
 * obs-output-pause-entry-fields.c.h calls them: the inline forwarders below
 * keep those names for it, on the hybrid's Rust bodies or the C reference's
 * originals (libobs.ported-output-pause-bodies). */

/* Defined by obs-output.c.h in the same core-output unity group. */
static bool get_first_video_encoder_index(const struct obs_output *output, size_t *index);

bool obs_output_pause_bodies_encoded(obs_output_t *output, bool pause);
bool obs_output_pause_bodies_raw(obs_output_t *output, bool pause);

static inline bool obs_encoded_output_pause(obs_output_t *output, bool pause)
{
	return obs_output_pause_bodies_encoded(output, pause);
}

static inline bool obs_raw_output_pause(obs_output_t *output, bool pause)
{
	return obs_output_pause_bodies_raw(output, pause);
}

struct obs_encoder *obs_output_pause_bodies_video_encoder(const obs_output_t *output, size_t slot);
struct obs_encoder *obs_output_pause_bodies_video_encoder(const obs_output_t *output, size_t slot)
{
	return output->video_encoders[slot];
}

struct obs_encoder *obs_output_pause_bodies_audio_encoder(const obs_output_t *output, size_t slot);
struct obs_encoder *obs_output_pause_bodies_audio_encoder(const obs_output_t *output, size_t slot)
{
	return output->audio_encoders[slot];
}

struct pause_data *obs_output_pause_bodies_encoder_record(struct obs_encoder *encoder);
struct pause_data *obs_output_pause_bodies_encoder_record(struct obs_encoder *encoder)
{
	return &encoder->pause;
}

struct pause_data *obs_output_pause_bodies_output_record(obs_output_t *output);
struct pause_data *obs_output_pause_bodies_output_record(obs_output_t *output)
{
	return &output->pause;
}

void obs_output_pause_bodies_lock(struct pause_data *pause);
void obs_output_pause_bodies_lock(struct pause_data *pause)
{
	pthread_mutex_lock(&pause->mutex);
}

void obs_output_pause_bodies_unlock(struct pause_data *pause);
void obs_output_pause_bodies_unlock(struct pause_data *pause)
{
	pthread_mutex_unlock(&pause->mutex);
}

bool obs_output_pause_bodies_first_video_encoder_index(const obs_output_t *output, size_t *index);
bool obs_output_pause_bodies_first_video_encoder_index(const obs_output_t *output, size_t *index)
{
	return get_first_video_encoder_index(output, index);
}

uint64_t obs_output_pause_bodies_frame_interval(void);
uint64_t obs_output_pause_bodies_frame_interval(void)
{
	return obs->video.video_frame_interval_ns;
}

uint64_t obs_output_pause_bodies_now(void);
uint64_t obs_output_pause_bodies_now(void)
{
	return os_gettime_ns();
}

uint64_t obs_output_pause_bodies_last_video_ts(const struct pause_data *pause);
uint64_t obs_output_pause_bodies_last_video_ts(const struct pause_data *pause)
{
	return pause->last_video_ts;
}

uint64_t obs_output_pause_bodies_ts_start(const struct pause_data *pause);
uint64_t obs_output_pause_bodies_ts_start(const struct pause_data *pause)
{
	return pause->ts_start;
}

uint64_t obs_output_pause_bodies_ts_end(const struct pause_data *pause);
uint64_t obs_output_pause_bodies_ts_end(const struct pause_data *pause)
{
	return pause->ts_end;
}

uint64_t obs_output_pause_bodies_ts_offset(const struct pause_data *pause);
uint64_t obs_output_pause_bodies_ts_offset(const struct pause_data *pause)
{
	return pause->ts_offset;
}

void obs_output_pause_bodies_set_ts_start(struct pause_data *pause, uint64_t ts);
void obs_output_pause_bodies_set_ts_start(struct pause_data *pause, uint64_t ts)
{
	pause->ts_start = ts;
}

void obs_output_pause_bodies_set_ts_end(struct pause_data *pause, uint64_t ts);
void obs_output_pause_bodies_set_ts_end(struct pause_data *pause, uint64_t ts)
{
	pause->ts_end = ts;
}

void obs_output_pause_bodies_set_ts_offset(struct pause_data *pause, uint64_t ts);
void obs_output_pause_bodies_set_ts_offset(struct pause_data *pause, uint64_t ts)
{
	pause->ts_offset = ts;
}

void obs_output_pause_bodies_set_encoder_paused(struct obs_encoder *encoder, bool paused);
void obs_output_pause_bodies_set_encoder_paused(struct obs_encoder *encoder, bool paused)
{
	os_atomic_set_bool(&encoder->paused, paused);
}
