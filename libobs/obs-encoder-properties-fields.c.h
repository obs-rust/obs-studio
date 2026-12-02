#include "libobs/build/libobs.pch.h"

struct obs_encoder_properties_fields obs_encoder_properties_type_fields(const struct obs_encoder_info *info)
{
	return (struct obs_encoder_properties_fields){info->get_properties,
						      info->get_properties2,
						      info->get_defaults,
						      info->get_defaults2,
						      info->type_data,
						      NULL,
						      NULL};
}

struct obs_encoder_properties_fields obs_encoder_properties_instance_fields(const obs_encoder_t *encoder)
{
	return (struct obs_encoder_properties_fields){
		encoder->orig_info.get_properties, encoder->orig_info.get_properties2, encoder->orig_info.get_defaults,
		encoder->orig_info.get_defaults2,  encoder->orig_info.type_data,       encoder->context.data,
		encoder->context.settings};
}

/* The source profiler for the get_properties timing (#6085), set by
 * obs_startup; NULL: not timed */
static const struct obs_settings_profiler_hook *encoder_properties_profiler;

void obs_encoder_properties_fields_set_profiler(const struct obs_settings_profiler_hook *hook)
{
	encoder_properties_profiler = hook;
}

uint64_t obs_encoder_properties_profiler_start(void)
{
	return encoder_properties_profiler && encoder_properties_profiler->measures() ? os_gettime_ns() : 0;
}

void obs_encoder_properties_profiler_end(const obs_encoder_t *encoder, uint64_t start)
{
	if (start && encoder_properties_profiler)
		encoder_properties_profiler->call(SOURCE_PROFILER_SETTINGS_PROPERTIES, SOURCE_PROFILER_SETTINGS_ENCODER,
						  encoder->context.name,
						  obs_settings_profiler_plugin(&encoder->context),
						  os_gettime_ns() - start);
}
