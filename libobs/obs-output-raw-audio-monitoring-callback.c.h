#include "libobs/build/libobs.pch.h"

/* The monitoring mix's audio a raw output receives (#6792). Moved
 * verbatim out of obs-output.c.h. */

static inline bool data_active(struct obs_output *output);

static void raw_audio_monitoring_callback(void *param, struct audio_data *in)
{
	struct obs_output *output = param;

	if (!in || in->frames == 0 || !data_active(output))
		return;

	output->info.raw_audio_monitoring(output->context.data, in);
}
