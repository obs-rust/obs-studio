#include "libobs/build/libobs.pch.h"

struct obs_output_properties_fields obs_output_properties_type_fields(const struct obs_output_info *info)
{
	return (struct obs_output_properties_fields){info->get_defaults, info->get_properties, NULL, NULL};
}

struct obs_output_properties_fields obs_output_properties_instance_fields(const obs_output_t *output)
{
	return (struct obs_output_properties_fields){output->info.get_defaults, output->info.get_properties,
						     output->context.data, output->context.settings};
}

void obs_output_properties_profiler_end(const obs_output_t *output, uint64_t start)
{
	obs_output_settings_profiler_end(output, SOURCE_PROFILER_SETTINGS_PROPERTIES, start);
}
