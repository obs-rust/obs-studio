#include "libobs/build/libobs.pch.h"

size_t obs_source_filter_count(const obs_source_t *source)
{
	return obs_source_valid(source, "obs_source_filter_count") ? obs_source_filter_num(source) : 0;
}
