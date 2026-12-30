#include "libobs/build/libobs.pch.h"

/* Thin live adapters for the Rust port of the context name pair (#6398):
 * the private struct obs_context_data mutex and name fields, the table mutex,
 * the duplicate warning and the name's replacement stay in C while Rust decides
 * which calls are made, and in which order. obs_context_deduplicate_name()
 * moved to obs-context-runtime-fields.c.h. The tables are registries of
 * obs-core (#7702). */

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

void obs_context_table_name_warn_duplicate(const struct obs_context_data *context, const char *new_name);
void obs_context_table_name_warn_duplicate(const struct obs_context_data *context, const char *new_name)
{
	blog(LOG_WARNING,
	     "Attempted to insert context with duplicate name \"%s\"!"
	     " Name has been changed to \"%s\"",
	     context->name, new_name);
}

/* bfree(context->name), then context->name = new_name (taking it). */
void obs_context_table_name_replace(struct obs_context_data *context, char *new_name);
void obs_context_table_name_replace(struct obs_context_data *context, char *new_name)
{
	bfree(context->name);
	context->name = new_name;
}

const char *obs_context_table_name_get(const struct obs_context_data *context);
const char *obs_context_table_name_get(const struct obs_context_data *context)
{
	return context->name;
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
