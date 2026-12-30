#include "libobs/build/libobs.pch.h"

/* The fields and the lock obs_source_get_width() and obs_source_get_height()
 * reach (the obs-source shims). The caller rejects NULL and keeps the source
 * alive; the filter list is read only between lock and unlock. */
bool obs_source_get_size_has_data(const obs_source_t *source);
bool obs_source_get_size_has_data(const obs_source_t *source)
{
	return source->context.data != NULL;
}

int obs_source_get_size_type(const obs_source_t *source);
int obs_source_get_size_type(const obs_source_t *source)
{
	return (int)source->info.type;
}
