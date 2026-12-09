#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-context-runtime.c.h that the original
 * obs_context_data_init() calls, for the C reference's isolated group
 * libobs.ported-context-setup (#6406). It forwards to the live adapter in
 * obs-context-setup-fields.c.h in libobs.core, which calls the helper
 * itself, so the original runs the same code as before. */
char *obs_context_setup_entry_dup_name(const char *name, bool private);

static inline char *dup_name(const char *name, bool private)
{
	return obs_context_setup_entry_dup_name(name, private);
}
