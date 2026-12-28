#include "libobs/build/libobs.pch.h"

/* restore_canvases() is obs.c.h's, later in the core unity group; this file's
 * two are declared by obs-video-init.h, which the precompiled header pulls in. */

int obs_init_video(struct obs_video_info *ovi)
{
	struct obs_core_video *video = &obs->video;
	video->video_frame_interval_ns = util_mul_div64(1000000000ULL, ovi->fps_den, ovi->fps_num);
	video->video_half_frame_interval_ns = util_mul_div64(500000000ULL, ovi->fps_den, ovi->fps_num);

	/* Reset main canvas mix first so it remains first in the rendering order. */
	if (!obs_canvas_reset_video_internal(obs->data.main_canvas, ovi))
		return OBS_VIDEO_FAIL;
	/* Reset mixes for remaining canvases using their existing video info. */
	if (!restore_canvases())
		return OBS_VIDEO_FAIL;

	int errorcode = obs_host_create_graphics_thread(&video->video_thread, obs);
	if (errorcode != 0)
		return OBS_VIDEO_FAIL;

	/* obs_queue_task() reads it under this lock. */
	pthread_mutex_lock(&video->task_mutex);
	video->thread_initialized = true;
	pthread_mutex_unlock(&video->task_mutex);

	calldata_t parameters = {0};
	signal_handler_signal(obs->signals, "video_reset", &parameters);

	return OBS_VIDEO_SUCCESS;
}

void stop_video(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
	for (size_t i = 0, num = obs->video.mixes.num; i < num; i++)
		video_output_stop(obs->video.mixes.array[i]->video);
	pthread_mutex_unlock(&obs->video.mixes_mutex);

	struct obs_core_video *video = &obs->video;
	void *thread_retval;

	if (video->thread_initialized) {
		pthread_join(video->video_thread, &thread_retval);
		pthread_mutex_lock(&video->task_mutex);
		video->thread_initialized = false;
		pthread_mutex_unlock(&video->task_mutex);
	}
}
