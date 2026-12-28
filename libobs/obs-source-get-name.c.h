#include "libobs/build/libobs.pch.h"

const char *obs_source_get_name(const obs_source_t *source)
{
	return obs_source_valid(source, "obs_source_get_name") ? obs_context_name_load(&source->context) : NULL;
}
