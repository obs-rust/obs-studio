#include "libobs/build/libobs.pch.h"

/* The C reference's obs_context_runtime_dup_name() and
 * obs_context_runtime_deduplicate_name(), which the live adapters of
 * obs-context-runtime-fields.c.h call: the original statics of
 * obs-context-runtime.c.h, later in the same group (#7091). The hybrid's are
 * the Rust shims of obs-core::ffi::context_runtime. */
static inline char *dup_name(const char *name, bool private);
static inline char *obs_context_deduplicate_name(void *phash, const char *name);

char *obs_context_runtime_dup_name(const char *name, bool private);
char *obs_context_runtime_dup_name(const char *name, bool private)
{
	return dup_name(name, private);
}

char *obs_context_runtime_deduplicate_name(void *phash, const char *name);
char *obs_context_runtime_deduplicate_name(void *phash, const char *name)
{
	return obs_context_deduplicate_name(phash, name);
}
