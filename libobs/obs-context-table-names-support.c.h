#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-context-runtime.c.h that the original
 * obs_context_data_insert_name() calls, for the C reference's isolated group
 * libobs.ported-context-table-names (#6398). It forwards to the live adapter
 * obs-context-table-names-fields.c.h in libobs.core, which calls the helper
 * itself, so the original runs the same code as before. */
char *obs_context_table_names_entry_deduplicate(void *phash, const char *name);

static inline char *obs_context_deduplicate_name(void *phash, const char *name)
{
	return obs_context_table_names_entry_deduplicate(phash, name);
}
