#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool stopping(const struct obs_output *output);

void obs_output_force_stop(obs_output_t *output)
{
	if (!obs_output_valid(output, "obs_output_force_stop"))
		return;

	if (!stopping(output)) {
		output->stop_code = 0;
		do_output_signal(output, "stopping");
	}
	obs_output_actual_stop(output, true, 0);
}
