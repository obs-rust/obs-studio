#pragma once

#include <stddef.h>
#include <util/bmem.h>

/* The mids array simple_alloc() (common_utils_linux.cpp) hands to oneVPL: one
 * mfxMemId (a void *) per surface, then, as FFmpeg does, one more slot that
 * holds the surface_info array, which simple_free() reads back: room for
 * num_surfaces + 1 pointers, not num_surfaces and a byte (#6772). Free it with
 * bfree(). */
static inline void **qsv_mids_alloc(unsigned int num_surfaces)
{
	return (void **)bmalloc(sizeof(void *) * ((size_t)num_surfaces + 1));
}
