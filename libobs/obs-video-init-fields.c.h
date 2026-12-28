#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_init_video() and stop_video() (#6475): the
 * core's video state, the two intervals, the mix walk's lock and the thread the
 * host created. The order, the early returns and the join are the Rust shim's;
 * the C reference (obs-video-init.c.h) reaches the same steps through here. */

void obs_video_init_set_intervals(uint64_t frame_ns, uint64_t half_frame_ns);
void obs_video_init_set_intervals(uint64_t frame_ns, uint64_t half_frame_ns)
{
	obs->video.video_frame_interval_ns = frame_ns;
	obs->video.video_half_frame_interval_ns = half_frame_ns;
}

/* The main canvas, reset first so it stays first in the rendering order. */
bool obs_video_init_reset_main_canvas(struct obs_video_info *ovi);
bool obs_video_init_reset_main_canvas(struct obs_video_info *ovi)
{
	return obs_canvas_reset_video_internal(obs->data.main_canvas, ovi);
}

bool obs_video_init_restore_canvases(void);
bool obs_video_init_restore_canvases(void)
{
	return restore_canvases();
}

/* The graphics thread the host creates for the core. */
bool obs_video_init_create_graphics_thread(void);
bool obs_video_init_create_graphics_thread(void)
{
	return obs_host_create_graphics_thread(&obs->video.video_thread, obs) == 0;
}

void obs_video_init_signal_video_reset(void);
void obs_video_init_signal_video_reset(void)
{
	calldata_t parameters = {0};
	signal_handler_signal(obs->signals, "video_reset", &parameters);
}

void obs_video_init_set_thread_initialized(bool value);
void obs_video_init_set_thread_initialized(bool value)
{
	/* obs_queue_task() reads it under this lock. */
	pthread_mutex_lock(&obs->video.task_mutex);
	obs->video.thread_initialized = value;
	pthread_mutex_unlock(&obs->video.task_mutex);
}

bool obs_video_init_thread_initialized(void);
bool obs_video_init_thread_initialized(void)
{
	return obs->video.thread_initialized;
}

void obs_video_init_join_graphics_thread(void);
void obs_video_init_join_graphics_thread(void)
{
	void *thread_retval;
	pthread_join(obs->video.video_thread, &thread_retval);
}

/* The mix list, locked for the whole walk as the original held it. */
void obs_video_init_lock_mixes(void);
void obs_video_init_lock_mixes(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
}

void obs_video_init_unlock_mixes(void);
void obs_video_init_unlock_mixes(void)
{
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

size_t obs_video_init_mix_count(void);
size_t obs_video_init_mix_count(void)
{
	return obs->video.mixes.num;
}

/* The mix's video, as the original dereferenced it: no null test on either. */
video_t *obs_video_init_mix_video(size_t index);
video_t *obs_video_init_mix_video(size_t index)
{
	return obs->video.mixes.array[index]->video;
}
