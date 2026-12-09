#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-context-runtime.c.h that the original
 * obs_context_data_setname() and obs_context_data_setname_ht() call, for the
 * C reference's isolated group libobs.ported-context-setname (#6402). They
 * forward to the live adapters in obs-context-setname-fields.c.h in
 * libobs.core, which call the helpers themselves, so the original runs the
 * same code as before. */
char *obs_context_setname_entry_dup_name(const char *name, bool private);
char *obs_context_setname_entry_deduplicate(void *phash, const char *name);

static inline char *dup_name(const char *name, bool private)
{
	return obs_context_setname_entry_dup_name(name, private);
}

static inline char *obs_context_deduplicate_name(void *phash, const char *name)
{
	return obs_context_setname_entry_deduplicate(phash, name);
}
