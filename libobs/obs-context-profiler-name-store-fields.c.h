#include "libobs/build/libobs.pch.h"

/* Borrow the same field as the original getter; the core keeps ownership. */
profiler_name_store_t *const *obs_core_profiler_name_store_field(void)
{
	return &obs->name_store;
}
