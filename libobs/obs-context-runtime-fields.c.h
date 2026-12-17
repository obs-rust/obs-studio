#include "libobs/build/libobs.pch.h"

/* Thin live adapters for the Rust port of the context runtime helpers
 * (#7091): the address of obs->data.unnamed_index and the uthash lookup
 * stay in C while Rust decides the name. */

/* dup_name() of obs-context-runtime.c.h (#7091): ensures that names are
 * never blank (obs-context-names.c); the unnamed name comes from
 * obs->data.unnamed_index. */
char *obs_context_runtime_dup_name(const char *name, bool private);
char *obs_context_runtime_dup_name(const char *name, bool private)
{
	return obs_context_name_dup(name, private, &obs->data.unnamed_index);
}

/* context_name_exists() of obs-context-runtime.c.h: HASH_FIND_STR of name in
 * the table whose head is phash. */
bool obs_context_runtime_name_exists(void *phash, const char *name);
bool obs_context_runtime_name_exists(void *phash, const char *name)
{
	struct obs_context_data *head = phash;
	struct obs_context_data *item = NULL;

	HASH_FIND_STR(head, name, item);
	return item != NULL;
}

/* obs_context_deduplicate_name() of obs-context-runtime.c.h: NULL when the
 * name is free, else the name made unique (obs-context-names.c). The
 * table's head keys its unique-name hints, so many copies of one name stay
 * linear (#6515). */
char *obs_context_runtime_deduplicate_name(void *phash, const char *name);
char *obs_context_runtime_deduplicate_name(void *phash, const char *name)
{
	return obs_context_name_deduplicate_table(name, obs_context_runtime_name_exists, phash);
}
