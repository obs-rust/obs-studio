#include "libobs/build/libobs.pch.h"

/*
 * The audio-monitoring deduplication handler and its queued task,
 * byte for byte out of obs.c.h (#6456): apply_monitoring_deduplication()
 * is what obs_init_audio() connects to the core's
 * deduplication_changed signal, and set_monitoring_duplication_source()
 * stores the source the audio render skips while a capture device
 * duplicates the monitor. Included by the libobs.core unity group before
 * obs.c.h, their one user. The Rust swap into obs-core is a later unit.
 */

void set_monitoring_duplication_source(void *param);
void set_monitoring_duplication_source(void *param)
{
	obs_source_t *src = param;
	struct obs_core_audio *audio = &obs->audio;

	audio->monitoring_duplicating_source = src;
}

static void apply_monitoring_deduplication(void *ignored, calldata_t *cd)
{
	UNUSED_PARAMETER(ignored);
	obs_source_t *src = calldata_ptr(cd, "source");

	obs_queue_task(OBS_TASK_AUDIO, set_monitoring_duplication_source, src, false);
}
