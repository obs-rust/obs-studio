#include "libobs/build/libobs.pch.h"

/* What get_new_filter_name() and filter_compatible() call and read (the
 * obs-source shim, #5978): each is one libobs call or one field read. The
 * caller passes the destination and the names on as the original did. */
obs_source_t *obs_source_filter_name_lookup(obs_source_t *dst, const char *name);
obs_source_t *obs_source_filter_name_lookup(obs_source_t *dst, const char *name)
{
	return obs_source_get_filter_by_name(dst, name);
}

void obs_source_filter_name_release(obs_source_t *filter);
void obs_source_filter_name_release(obs_source_t *filter)
{
	obs_source_release(filter);
}

uint32_t obs_source_filter_name_output_flags(const obs_source_t *source);
uint32_t obs_source_filter_name_output_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}
