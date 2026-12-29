#include "libobs/build/libobs.pch.h"

const char *obs_source_name_field(const obs_source_t *source);
const char *obs_source_name_field(const obs_source_t *source)
{
	return obs_context_name_load(&source->context);
}
