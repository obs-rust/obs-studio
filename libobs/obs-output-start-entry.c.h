#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool delay_active(const struct obs_output *output);

void obs_video_reset_lock(void);
void obs_video_reset_unlock(void);
bool obs_output_start(obs_output_t *output)
{
	if (!obs_output_valid(output, "obs_output_start"))
		return false;
	if (!output->context.data)
		return false;

	/* Hold off a video reset until the start no longer uses the video. */
	obs_video_reset_lock();

	/* A start is still in progress (a stream still connecting): starting
	 * again would run start() on the output data the first start is still
	 * using. A delayed output handles its own restarts. */
	if (os_atomic_load_bool(&output->starting) && !delay_active(output)) {
		blog(LOG_WARNING, "Output '%s' is already starting", output->context.name);
		obs_video_reset_unlock();
		return false;
	}

	if (obs_output_start_service(output->info.flags) &&
	    !(obs_service_can_try_to_connect(output->service) && obs_service_initialize(output->service, output))) {
		obs_video_reset_unlock();
		return false;
	}

	if (obs_output_raw_audio_delay_on(output->delay_sec)) {
		bool started = obs_output_delay_start_checked(output);
		obs_video_reset_unlock();
		return started;
	} else {
		/* The stopping wait must stay outside the reset lock: an end
		 * thread runs "deactivate" callbacks before signalling it, and
		 * one may start another output (#8092). */
		obs_video_reset_unlock();
		bool started = obs_output_actual_start_checked(output);
		if (started)
			do_output_signal(output, "starting");
		return started;
	}
}
