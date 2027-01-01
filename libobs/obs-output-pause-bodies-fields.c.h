#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_encoded_output_pause() and
 * obs_raw_output_pause() (#6710), the two pause bodies obs_output_pause()
 * runs: the output's encoder slots, each encoder's paused flag, the first video
 * encoder index, the core frame interval and the clock. Rust decides which are
 * used and in which order. The pause records have their own owner
 * (obs-pause-record-fields.c.h, #7706). Hidden in libobs: not EXPORT.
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

void obs_output_pause_bodies_set_encoder_paused(struct obs_encoder *encoder, bool paused);
void obs_output_pause_bodies_set_encoder_paused(struct obs_encoder *encoder, bool paused)
{
	os_atomic_set_bool(&encoder->paused, paused);
}
