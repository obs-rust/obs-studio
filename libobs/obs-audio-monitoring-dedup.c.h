#include "libobs/build/libobs.pch.h"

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
