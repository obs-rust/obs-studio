#include "libobs/build/libobs.pch.h"

/* Thin live adapters for the Rust port of the context runtime helpers
 * (#7091): the address of obs->data.unnamed_index and the uthash lookup
 * stay in C while Rust decides the name. The two entry points below are
 * declared here and defined by the hidden Rust shims
 * (obs-core::ffi::context_runtime), or by obs-context-runtime-support.c.h
 * in the C reference. */

/* &obs->data.unnamed_index, for the Rust dup_name(): ensures that names are
 * never blank (obs-context-names.c); the unnamed name comes from the
 * counter. */
long long *obs_context_runtime_unnamed_index(void);
long long *obs_context_runtime_unnamed_index(void)
{
	return &obs->data.unnamed_index;
}

/* HASH_FIND_STR of name in the table whose head is phash, for the Rust
 * deduplication callback. */
bool obs_context_runtime_table_contains(void *phash, const char *name);
bool obs_context_runtime_table_contains(void *phash, const char *name)
{
	struct obs_context_data *head = phash;
	struct obs_context_data *item = NULL;

	HASH_FIND_STR(head, name, item);
	return item != NULL;
}

/* dup_name() and obs_context_deduplicate_name() of
 * obs-context-runtime.c.h: the entry points obs-context-setname-fields.c.h,
 * obs-context-setup-fields.c.h and obs-context-table-names-fields.c.h call.
 * In the hybrid they are the Rust shims, which reuse
 * obs_context_name_deduplicate_table so the table's head keys its
 * unique-name hints and many copies of one name stay linear (#6515); in the
 * C reference they are forwarded to the original statics by
 * obs-context-runtime-support.c.h. */
char *obs_context_runtime_dup_name(const char *name, bool private);
char *obs_context_runtime_deduplicate_name(void *phash, const char *name);
