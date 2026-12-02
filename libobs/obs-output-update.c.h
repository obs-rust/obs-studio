#include "libobs/build/libobs.pch.h"

void obs_output_update(obs_output_t *output, obs_data_t *settings)
{
	if (!obs_output_valid(output, "obs_output_update"))
		return;

	obs_data_apply(output->context.settings, settings);

	if (output->info.update) {
		/* Timed for the source profiler (#6085) */
		const uint64_t start = obs_settings_profiler_begin();
		output->info.update(output->context.data, output->context.settings);
		obs_output_settings_profiler_end(output, SOURCE_PROFILER_SETTINGS_UPDATE, start);
	}
}
