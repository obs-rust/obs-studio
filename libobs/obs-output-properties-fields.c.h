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

/* The source profiler for the get_properties timing (#6085), set by
 * obs_startup; NULL: not timed */
static const struct obs_settings_profiler_hook *output_properties_profiler;

void obs_output_properties_fields_set_profiler(const struct obs_settings_profiler_hook *hook)
{
	output_properties_profiler = hook;
}

uint64_t obs_output_properties_profiler_start(void)
{
	return output_properties_profiler && output_properties_profiler->measures() ? os_gettime_ns() : 0;
}

void obs_output_properties_profiler_end(const obs_output_t *output, uint64_t start)
{
	if (start && output_properties_profiler)
		output_properties_profiler->call(SOURCE_PROFILER_SETTINGS_PROPERTIES, SOURCE_PROFILER_SETTINGS_OUTPUT,
						 output->context.name, obs_settings_profiler_plugin(&output->context),
						 os_gettime_ns() - start);
}
