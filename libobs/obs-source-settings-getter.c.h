#include "libobs/build/libobs.pch.h"

obs_data_t *obs_source_get_settings(const obs_source_t *source)
{
	if (!obs_source_valid(source, "obs_source_get_settings"))
		return NULL;

	return obs_source_settings_ref(source);
}
