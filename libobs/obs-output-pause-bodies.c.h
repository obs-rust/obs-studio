#include "libobs/build/libobs.pch.h"

/* The two pause bodies obs_output_pause() runs (#6710): the encoded one locks
 * the pause records of the output's encoders, the raw one the output's own,
 * and each checks and updates them. Moved verbatim out of obs-output.c.h. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static bool get_first_video_encoder_index(const struct obs_output *output, size_t *index);

static inline void end_pause(struct pause_data *pause, uint64_t ts)
{
	if (!obs_output_pause_ended(pause->ts_end)) {
		pause->ts_end = ts;
		pause->ts_offset = obs_output_pause_offset(pause->ts_offset, pause->ts_start, pause->ts_end);
	}
}

static inline uint64_t get_closest_v_ts(struct pause_data *pause)
{
	uint64_t interval = obs->video.video_frame_interval_ns;
	uint64_t ts = os_gettime_ns();

	return obs_output_pause_closest_ts(pause->last_video_ts, interval, ts);
}

static inline bool pause_can_start(struct pause_data *pause)
{
	return !obs_output_pause_started(pause->ts_start) && !obs_output_pause_ended(pause->ts_end);
}

static inline bool pause_can_stop(struct pause_data *pause)
{
	return obs_output_pause_started(pause->ts_start) && !obs_output_pause_ended(pause->ts_end);
}

static bool obs_encoded_output_pause(obs_output_t *output, bool pause)
{
	obs_encoder_t *venc[MAX_OUTPUT_VIDEO_ENCODERS];
	obs_encoder_t *aenc[MAX_OUTPUT_AUDIO_ENCODERS];
	uintptr_t venc_id[MAX_OUTPUT_VIDEO_ENCODERS];
	uintptr_t aenc_id[MAX_OUTPUT_AUDIO_ENCODERS];
	uint32_t vlock;
	uint32_t alock;
	uint64_t closest_v_ts;
	bool success = false;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		venc[i] = output->video_encoders[i];
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		aenc[i] = output->audio_encoders[i];

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		venc_id[i] = (uintptr_t)venc[i];
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		aenc_id[i] = (uintptr_t)aenc[i];
	obs_output_pause_lock_set(venc_id, aenc_id, &vlock, &alock);

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (vlock & ((uint32_t)1 << i)) {
			pthread_mutex_lock(&venc[i]->pause.mutex);
		}
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (alock & ((uint32_t)1 << i)) {
			pthread_mutex_lock(&aenc[i]->pause.mutex);
		}
	}

	/* ---------------------------- */

	size_t first_venc_index;
	if (!get_first_video_encoder_index(output, &first_venc_index))
		goto fail;

	closest_v_ts = get_closest_v_ts(&venc[first_venc_index]->pause);

	if (pause) {
		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
			if ((vlock & ((uint32_t)1 << i)) && !pause_can_start(&venc[i]->pause)) {
				goto fail;
			}
		}
		for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
			if ((alock & ((uint32_t)1 << i)) && !pause_can_start(&aenc[i]->pause)) {
				goto fail;
			}
		}

		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
			if (vlock & ((uint32_t)1 << i)) {
				os_atomic_set_bool(&venc[i]->paused, true);
				venc[i]->pause.ts_start = closest_v_ts;
			}
		}
		for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
			if (alock & ((uint32_t)1 << i)) {
				os_atomic_set_bool(&aenc[i]->paused, true);
				aenc[i]->pause.ts_start = closest_v_ts;
			}
		}
	} else {
		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
			if ((vlock & ((uint32_t)1 << i)) && !pause_can_stop(&venc[i]->pause)) {
				goto fail;
			}
		}
		for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
			if ((alock & ((uint32_t)1 << i)) && !pause_can_stop(&aenc[i]->pause)) {
				goto fail;
			}
		}

		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
			if (vlock & ((uint32_t)1 << i)) {
				os_atomic_set_bool(&venc[i]->paused, false);
				end_pause(&venc[i]->pause, closest_v_ts);
			}
		}
		for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
			if (alock & ((uint32_t)1 << i)) {
				os_atomic_set_bool(&aenc[i]->paused, false);
				end_pause(&aenc[i]->pause, closest_v_ts);
			}
		}
	}

	/* ---------------------------- */

	success = true;

fail:
	for (size_t i = MAX_OUTPUT_AUDIO_ENCODERS; i > 0; i--) {
		if (alock & ((uint32_t)1 << (i - 1))) {
			pthread_mutex_unlock(&aenc[i - 1]->pause.mutex);
		}
	}
	for (size_t i = MAX_OUTPUT_VIDEO_ENCODERS; i > 0; i--) {
		if (vlock & ((uint32_t)1 << (i - 1))) {
			pthread_mutex_unlock(&venc[i - 1]->pause.mutex);
		}
	}

	return success;
}

static bool obs_raw_output_pause(obs_output_t *output, bool pause)
{
	bool success;
	uint64_t closest_v_ts;

	pthread_mutex_lock(&output->pause.mutex);
	closest_v_ts = get_closest_v_ts(&output->pause);
	if (pause) {
		success = pause_can_start(&output->pause);
		if (success)
			output->pause.ts_start = closest_v_ts;
	} else {
		success = pause_can_stop(&output->pause);
		if (success)
			end_pause(&output->pause, closest_v_ts);
	}
	pthread_mutex_unlock(&output->pause.mutex);

	return success;
}
