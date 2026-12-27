#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool delay_active(const struct obs_output *output);
void obs_video_reset_lock(void);
void obs_video_reset_unlock(void);
bool obs_output_actual_start(obs_output_t *output)
{
	bool success = false;

	os_event_wait(output->stopping_event);
	output->stop_code = 0;
	if (output->last_error_message) {
		bfree(output->last_error_message);
		output->last_error_message = NULL;
	}
	obs_video_reset_lock();

	os_atomic_set_bool(&output->starting, true);
	if (output->context.data)
		success = output->info.start(output->context.data);

	if (success) {
		obs_video_stats_frame_counts(&obs->video.stats, &output->starting_drawn_count,
					     &output->starting_lagged_count);
	}

	if (!success)
		os_atomic_set_bool(&output->starting, false);

	if (obs_output_start_drop_restart_ref(os_atomic_load_long(&output->delay_restart_refs)))
		os_atomic_dec_long(&output->delay_restart_refs);

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		struct caption_track_data *ctrack = output->caption_tracks[i];
		if (!ctrack) {
			continue;
		}
		pthread_mutex_lock(&ctrack->caption_mutex);
		ctrack->caption_timestamp = 0;
		deque_free(&ctrack->caption_data);
		deque_init(&ctrack->caption_data);
		pthread_mutex_unlock(&ctrack->caption_mutex);
	}
	obs_video_reset_unlock();

	return success;
}

/* The public start's actual start (#8092): the stopping wait stays outside
 * the reset critical section, and the starting gate is checked again under
 * the lock before anything on the output changes. */
bool obs_output_actual_start_checked(obs_output_t *output)
{
	bool success = false;

	os_event_wait(output->stopping_event);
	obs_video_reset_lock();

	if (os_atomic_load_bool(&output->starting) && !delay_active(output)) {
		blog(LOG_WARNING, "Output '%s' is already starting", output->context.name);
		obs_video_reset_unlock();
		return false;
	}

	output->stop_code = 0;
	if (output->last_error_message) {
		bfree(output->last_error_message);
		output->last_error_message = NULL;
	}

	os_atomic_set_bool(&output->starting, true);
	if (output->context.data)
		success = output->info.start(output->context.data);

	if (success) {
		obs_video_stats_frame_counts(&obs->video.stats, &output->starting_drawn_count,
					     &output->starting_lagged_count);
	}

	if (!success)
		os_atomic_set_bool(&output->starting, false);

	if (obs_output_start_drop_restart_ref(os_atomic_load_long(&output->delay_restart_refs)))
		os_atomic_dec_long(&output->delay_restart_refs);

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		struct caption_track_data *ctrack = output->caption_tracks[i];
		if (!ctrack) {
			continue;
		}
		pthread_mutex_lock(&ctrack->caption_mutex);
		ctrack->caption_timestamp = 0;
		deque_free(&ctrack->caption_data);
		deque_init(&ctrack->caption_data);
		pthread_mutex_unlock(&ctrack->caption_mutex);
	}
	obs_video_reset_unlock();

	return success;
}
