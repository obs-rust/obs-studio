#include "libobs/build/libobs.pch.h"

struct obs_source_properties_fields obs_source_properties_info_fields(const struct obs_source_info *info)
{
	return (struct obs_source_properties_fields){info->get_properties,
						     info->get_properties2,
						     info->get_defaults,
						     info->get_defaults2,
						     info->type_data,
						     NULL,
						     NULL};
}

struct obs_source_properties_fields obs_source_properties_instance_fields(const obs_source_t *source)
{
	struct obs_source_properties_fields fields = obs_source_properties_info_fields(&source->info);
	fields.data = source->context.data;
	fields.settings = &source->context.settings;
	return fields;
}

/* The source profiler for the get_properties timing (#6085), set by
 * obs_startup; NULL: not timed */
static const struct obs_settings_profiler_hook *source_properties_profiler;

void obs_source_properties_fields_set_profiler(const struct obs_settings_profiler_hook *hook)
{
	source_properties_profiler = hook;
}

uint64_t obs_source_properties_profiler_start(void)
{
	return source_properties_profiler && source_properties_profiler->measures() ? os_gettime_ns() : 0;
}

void obs_source_properties_profiler_end(const obs_source_t *source, uint64_t start)
{
	if (start && source_properties_profiler)
		/* Handing the name to the profiler does not synchronize the pointer
		 * read (#8027): load it atomically. */
		source_properties_profiler->call(SOURCE_PROFILER_SETTINGS_PROPERTIES, SOURCE_PROFILER_SETTINGS_SOURCE,
						 obs_context_name_load(&source->context),
						 obs_source_get_owner_mod_name(source), os_gettime_ns() - start);
}
