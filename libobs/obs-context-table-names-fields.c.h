#include "libobs/build/libobs.pch.h"

/* Thin live adapters for the Rust port of the context name pair (#6398):
 * the private struct obs_context_data mutex and name fields, the uthash
 * table operations on hh, the table mutex, the duplicate warning and the
 * name's replacement stay in C while Rust decides which calls are made, and
 * in which order. obs_context_deduplicate_name() moved to
 * obs-context-runtime-fields.c.h. A table is passed as the address of its
 * head. */

/* The context runtime entry point (#7091) this file calls, defined by the
 * hidden Rust shims in the hybrid or obs-context-runtime-support.c.h in the C
 * reference. */
char *obs_context_runtime_deduplicate_name(void *phash, const char *name);

void obs_context_table_name_set_mutex(struct obs_context_data *context, pthread_mutex_t *mutex);
void obs_context_table_name_set_mutex(struct obs_context_data *context, pthread_mutex_t *mutex)
{
	context->mutex = mutex;
}

void obs_context_table_name_lock(pthread_mutex_t *mutex);
void obs_context_table_name_lock(pthread_mutex_t *mutex)
{
	pthread_mutex_lock(mutex);
}

void obs_context_table_name_unlock(pthread_mutex_t *mutex);
void obs_context_table_name_unlock(pthread_mutex_t *mutex)
{
	pthread_mutex_unlock(mutex);
}

/* NULL when context->name is free in the table whose head is *ptable, else
 * a new bmalloc'd unique name. */
char *obs_context_table_name_deduplicate(void *ptable, const struct obs_context_data *context);
char *obs_context_table_name_deduplicate(void *ptable, const struct obs_context_data *context)
{
	struct obs_context_data **table = ptable;

	return obs_context_runtime_deduplicate_name(*table, context->name);
}

/* Runs the log handler, so without a table's mutex. Frees name, which the
 * context has no more. */
void obs_context_table_name_warn_duplicate(char *name, const char *new_name);
void obs_context_table_name_warn_duplicate(char *name, const char *new_name)
{
	blog(LOG_WARNING,
	     "Attempted to insert context with duplicate name \"%s\"!"
	     " Name has been changed to \"%s\"",
	     name, new_name);
	bfree(name);
}

/* context->name = new_name (taking it); returns the old one. */
char *obs_context_table_name_replace(struct obs_context_data *context, char *new_name);
char *obs_context_table_name_replace(struct obs_context_data *context, char *new_name)
{
	char *name = context->name;

	context->name = new_name;
	return name;
}

const char *obs_context_table_name_get(const struct obs_context_data *context);
const char *obs_context_table_name_get(const struct obs_context_data *context)
{
	return context->name;
}

/* HASH_ADD_STR of context to the table whose head is *ptable. */
void obs_context_table_name_add(void *ptable, struct obs_context_data *context);
void obs_context_table_name_add(void *ptable, struct obs_context_data *context)
{
	struct obs_context_data **table = ptable;

	HASH_ADD_STR(*table, name, context);
}

/* context->hh.tbl != NULL: the context was added to a name table. */
bool obs_context_table_name_listed(const struct obs_context_data *context);
bool obs_context_table_name_listed(const struct obs_context_data *context)
{
	return context->hh.tbl != NULL;
}

/* HASH_DELETE of context from the table whose head is *ptable. A name
 * leaves the table, so its unique-name hints are dropped (#6515, #7778). */
void obs_context_table_name_delete(void *ptable, struct obs_context_data *context);
void obs_context_table_name_delete(void *ptable, struct obs_context_data *context)
{
	struct obs_context_data **table = ptable;
	struct obs_context_data *head = *table;

	HASH_DELETE(hh, *table, context);
	obs_context_name_hints_forget(head);
}

/* obs_context_deduplicate_name() of obs-context-runtime.c.h through
 * obs-context-runtime-fields.c.h, for the original
 * obs_context_data_insert_name() in the C reference's isolated group
 * libobs.ported-context-table-names (obs-context-table-names-support.c.h). */
char *obs_context_table_names_entry_deduplicate(void *phash, const char *name);
char *obs_context_table_names_entry_deduplicate(void *phash, const char *name)
{
	return obs_context_runtime_deduplicate_name(phash, name);
}
