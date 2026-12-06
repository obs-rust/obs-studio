#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool flag_encoded(const struct obs_output *output);
static bool obs_encoded_output_pause(obs_output_t *output, bool pause);
static bool obs_raw_output_pause(obs_output_t *output, bool pause);

bool obs_output_pause(obs_output_t *output, bool pause)
{
	bool success;

	if (!obs_output_valid(output, "obs_output_pause"))
		return false;
	if (!obs_output_pause_allowed(output->info.flags))
		return false;
	if (!os_atomic_load_bool(&output->active))
		return false;
	if (obs_output_pause_already(os_atomic_load_bool(&output->paused), pause))
		return true;

	success = flag_encoded(output) ? obs_encoded_output_pause(output, pause) : obs_raw_output_pause(output, pause);
	if (success) {
		os_atomic_set_bool(&output->paused, pause);
		do_output_signal(output, pause ? "pause" : "unpause");

		blog(LOG_INFO, "output %s %spaused", output->context.name, pause ? "" : "un");
	}
	return success;
}
