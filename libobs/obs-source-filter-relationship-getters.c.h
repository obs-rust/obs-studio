#include "libobs/build/libobs-ported-service-getters.pch.h"

obs_source_t *obs_filter_get_parent(const obs_source_t *filter)
{
	return obs_ptr_valid(filter, "obs_filter_get_parent") ? obs_filter_link_load(&filter->filter_parent) : NULL;
}

obs_source_t *obs_filter_get_target(const obs_source_t *filter)
{
	return obs_ptr_valid(filter, "obs_filter_get_target") ? obs_filter_link_load(&filter->filter_target) : NULL;
}
