#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_actual_start() (#6252). The Rust core runs
 * them in the original's order and decides the gates; C keeps the stopping
 * event wait, the stop code and last error writes, the starting atomic, the
 * plugin data read and the plugin's start, the frame baseline, the restart
 * reference load and drop, and each caption track's reset under its mutex,
 * so no layout is mirrored. The reset lock entries cover admission and
 * publication only, never the plugin start or caption resets. Hidden in
 * libobs: not EXPORT. */

void obs_video_reset_lock(void);
void obs_video_reset_unlock(void);

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool delay_active(const struct obs_output *output);

void obs_output_actual_start_entry_wait_stopping(obs_output_t *output);
void obs_output_actual_start_entry_clear_stop_code(obs_output_t *output);
bool obs_output_actual_start_entry_has_last_error(const obs_output_t *output);
void obs_output_actual_start_entry_free_last_error(obs_output_t *output);
void obs_output_actual_start_entry_reset_lock(void);
void obs_output_actual_start_entry_reset_unlock(void);
bool obs_output_actual_start_entry_starting(const obs_output_t *output);
bool obs_output_actual_start_entry_delay_active(const obs_output_t *output);
void obs_output_actual_start_entry_warn_already_starting(const obs_output_t *output);
void obs_output_actual_start_entry_set_starting(obs_output_t *output, bool starting);
bool obs_output_actual_start_entry_has_data(const obs_output_t *output);
bool obs_output_actual_start_entry_plugin_start(obs_output_t *output);
void obs_output_actual_start_entry_frame_baseline(obs_output_t *output);
long obs_output_actual_start_entry_restart_refs(obs_output_t *output);
void obs_output_actual_start_entry_drop_restart_ref(obs_output_t *output);
bool obs_output_actual_start_entry_has_caption_track(const obs_output_t *output, size_t idx);
void obs_output_actual_start_entry_reset_caption_track(obs_output_t *output, size_t idx);

void obs_output_actual_start_entry_wait_stopping(obs_output_t *output)
{
	os_event_wait(output->stopping_event);
}

void obs_output_actual_start_entry_clear_stop_code(obs_output_t *output)
{
	output->stop_code = 0;
}

bool obs_output_actual_start_entry_has_last_error(const obs_output_t *output)
{
	return output->last_error_message != NULL;
}

void obs_output_actual_start_entry_free_last_error(obs_output_t *output)
{
	bfree(output->last_error_message);
	output->last_error_message = NULL;
}

void obs_output_actual_start_entry_reset_lock(void)
{
	obs_video_reset_lock();
}

void obs_output_actual_start_entry_reset_unlock(void)
{
	obs_video_reset_unlock();
}

bool obs_output_actual_start_entry_starting(const obs_output_t *output)
{
	return os_atomic_load_bool(&output->starting);
}

bool obs_output_actual_start_entry_delay_active(const obs_output_t *output)
{
	return delay_active(output);
}

void obs_output_actual_start_entry_warn_already_starting(const obs_output_t *output)
{
	blog(LOG_WARNING, "Output '%s' is already starting", output->context.name);
}

void obs_output_actual_start_entry_set_starting(obs_output_t *output, bool starting)
{
	os_atomic_set_bool(&output->starting, starting);
}

bool obs_output_actual_start_entry_has_data(const obs_output_t *output)
{
	return output->context.data != NULL;
}

bool obs_output_actual_start_entry_plugin_start(obs_output_t *output)
{
	return output->info.start(output->context.data);
}

void obs_output_actual_start_entry_frame_baseline(obs_output_t *output)
{
	obs_video_stats_frame_counts(&obs->video.stats, &output->starting_drawn_count, &output->starting_lagged_count);
}

long obs_output_actual_start_entry_restart_refs(obs_output_t *output)
{
	return os_atomic_load_long(&output->delay_restart_refs);
}

void obs_output_actual_start_entry_drop_restart_ref(obs_output_t *output)
{
	os_atomic_dec_long(&output->delay_restart_refs);
}

bool obs_output_actual_start_entry_has_caption_track(const obs_output_t *output, size_t idx)
{
	return output->caption_tracks[idx] != NULL;
}

void obs_output_actual_start_entry_reset_caption_track(obs_output_t *output, size_t idx)
{
	struct caption_track_data *ctrack = output->caption_tracks[idx];
	pthread_mutex_lock(&ctrack->caption_mutex);
	ctrack->caption_timestamp = 0;
	deque_free(&ctrack->caption_data);
	deque_init(&ctrack->caption_data);
	pthread_mutex_unlock(&ctrack->caption_mutex);
}
