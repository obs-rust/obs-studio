#include "libobs/build/libobs.pch.h"

/* Live adapter for obs_source_update() in rust/obs-source. Called only after
 * Rust checks the source; each function reads what the C read at that point. */
void obs_source_update_apply(obs_source_t *source, obs_data_t *settings);
void obs_source_update_apply(obs_source_t *source, obs_data_t *settings)
{
	obs_source_settings_apply(source, settings);
}

uint32_t obs_source_update_output_flags(const obs_source_t *source);
uint32_t obs_source_update_output_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

volatile long *obs_source_update_defer_count(obs_source_t *source);
volatile long *obs_source_update_defer_count(obs_source_t *source)
{
	return &source->defer_update_count;
}

bool obs_source_update_can_update(const obs_source_t *source);
bool obs_source_update_can_update(const obs_source_t *source)
{
	return source->context.data && source->info.update;
}

void obs_source_update_call(obs_source_t *source);
void obs_source_update_call(obs_source_t *source)
{
	/* Timed for the source profiler (#6085) */
	const uint64_t start = obs_settings_profiler_begin();
	obs_source_t *gpu_previous = obs_gpu_owner_push(source); /* #6087 */
	source->info.update(source->context.data, source->context.settings);
	obs_gpu_owner_pop(gpu_previous);
	obs_source_settings_profiler_end(source, SOURCE_PROFILER_SETTINGS_UPDATE, start);
}

void obs_source_update_signal(obs_source_t *source);
void obs_source_update_signal(obs_source_t *source)
{
	obs_source_dosignal(source, "source_update", "update");
}
