#include "libobs/build/libobs.pch.h"

obs_data_t *obs_source_settings_getter_ref(const obs_source_t *source);
obs_data_t *obs_source_settings_getter_ref(const obs_source_t *source)
{
	return obs_source_settings_ref(source);
}
