#include "libobs/build/libobs.pch.h"

size_t obs_source_filter_count_read(const obs_source_t *source)
{
	return obs_source_filter_num(source);
}
