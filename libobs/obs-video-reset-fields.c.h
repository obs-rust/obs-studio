#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_reset_video() (#6469): the core's video
 * state, the `core_video_release` signal and the five video steps of obs.c.h.
 * The gates, the reset sequence, the settings log line and the graphics branch
 * are the Rust shim's; the C reference (obs-video-reset.c.h) reaches the same
 * steps through here. */

/* obs_init_video() and stop_video() are shared with the ported group (#6475),
 * and the teardown with #6478's; obs-video-init.h and obs-video-free.h declare
 * them, and the precompiled header pulls both in. obs_init_graphics() is
 * obs.c.h's static, later in this core unity group. */
static int obs_init_graphics(struct obs_video_info *ovi);

bool obs_video_reset_core(void);
bool obs_video_reset_core(void)
{
	return obs != NULL;
}

/* One reset at a time (#6495). The core owns the mutex, so it outlives every
 * reset. Only called when the core is there. */
void obs_video_reset_lock(void);
void obs_video_reset_lock(void)
{
	pthread_mutex_lock(&obs->video.reset_mutex);
}

void obs_video_reset_unlock(void);
void obs_video_reset_unlock(void)
{
	pthread_mutex_unlock(&obs->video.reset_mutex);
}

/* The original's `!obs->video.graphics`. */
bool obs_video_reset_graphics_present(void);
bool obs_video_reset_graphics_present(void)
{
	return obs->video.graphics != NULL;
}

int obs_video_reset_init_graphics(struct obs_video_info *ovi);
int obs_video_reset_init_graphics(struct obs_video_info *ovi)
{
	return obs_init_graphics(ovi);
}

void obs_video_reset_free_graphics(void);
void obs_video_reset_free_graphics(void)
{
	obs_free_graphics();
}

int obs_video_reset_init_video(struct obs_video_info *ovi);
int obs_video_reset_init_video(struct obs_video_info *ovi)
{
	return obs_init_video(ovi);
}

void obs_video_reset_stop_video(void);
void obs_video_reset_stop_video(void)
{
	stop_video();
}

void obs_video_reset_free_video(void);
void obs_video_reset_free_video(void)
{
	obs_free_video();
}

/* The original's zeroed calldata and obs->signals. */
void obs_video_reset_signal_core_video_release(void);
void obs_video_reset_signal_core_video_release(void)
{
	calldata_t release_params = {0};
	signal_handler_signal(obs->signals, "core_video_release", &release_params);
}
