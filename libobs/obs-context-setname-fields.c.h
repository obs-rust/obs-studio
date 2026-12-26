#include "libobs/build/libobs.pch.h"

/* Thin live adapters for the Rust port of the context rename pair (#6402):
 * the private struct obs_context_data mutex, name and rename cache fields,
 * the uthash table operations on hh, the mutex calls and the duplicate
 * warning stay in C while Rust decides which calls are made, and in which
 * order. dup_name() and obs_context_deduplicate_name() moved to
 * obs-context-runtime-fields.c.h. A table is passed as the address of its
 * head. */

/* The context runtime entry points (#7091) this file calls, defined by the
 * hidden Rust shims in the hybrid or obs-context-runtime-support.c.h in the C
 * reference. */
char *obs_context_runtime_dup_name(const char *name, bool private);
char *obs_context_runtime_deduplicate_name(void *phash, const char *name);

/* context->mutex: the mutex of the name table the context is in. */
pthread_mutex_t *obs_context_setname_table_mutex(const struct obs_context_data *context);
pthread_mutex_t *obs_context_setname_table_mutex(const struct obs_context_data *context)
{
	return context->mutex;
}

/* &context->rename_cache_mutex. */
pthread_mutex_t *obs_context_setname_rename_mutex(struct obs_context_data *context);
pthread_mutex_t *obs_context_setname_rename_mutex(struct obs_context_data *context)
{
	return &context->rename_cache_mutex;
}

void obs_context_setname_lock(pthread_mutex_t *mutex);
void obs_context_setname_lock(pthread_mutex_t *mutex)
{
	pthread_mutex_lock(mutex);
}

void obs_context_setname_unlock(pthread_mutex_t *mutex);
void obs_context_setname_unlock(pthread_mutex_t *mutex)
{
	pthread_mutex_unlock(mutex);
}

/* HASH_DEL of context from the table whose head is *ptable. A name leaves
 * the table, so its unique-name hints are dropped (#6515, #7778). */
void obs_context_setname_delete(void *ptable, struct obs_context_data *context);
void obs_context_setname_delete(void *ptable, struct obs_context_data *context)
{
	struct obs_context_data **table = ptable;
	struct obs_context_data *head = *table;

	HASH_DEL(*table, context);
	obs_context_name_hints_forget(head);
}

/* context->name. */
char *obs_context_setname_name(const struct obs_context_data *context);
char *obs_context_setname_name(const struct obs_context_data *context)
{
	return context->name;
}

/* da_push_back of context->name to context->rename_cache, which keeps the
 * old name alive for callers still holding it. */
void obs_context_setname_cache_name(struct obs_context_data *context);
void obs_context_setname_cache_name(struct obs_context_data *context)
{
	da_push_back(context->rename_cache, &context->name);
}

/* NULL when name is free in the table whose head is *ptable, else a new
 * bmalloc'd unique name. */
char *obs_context_setname_deduplicate(void *ptable, const char *name);
char *obs_context_setname_deduplicate(void *ptable, const char *name)
{
	struct obs_context_data **table = ptable;

	return obs_context_runtime_deduplicate_name(*table, name);
}

/* Runs the log handler, so without a table's mutex. */
void obs_context_setname_warn_duplicate(const char *name, const char *new_name);
void obs_context_setname_warn_duplicate(const char *name, const char *new_name)
{
	blog(LOG_WARNING,
	     "Attempted to rename context to duplicate name \"%s\"!"
	     " New name has been changed to \"%s\"",
	     name, new_name);
}

/* context->name = new_name (taking it). */
void obs_context_setname_assign(struct obs_context_data *context, char *new_name);
void obs_context_setname_assign(struct obs_context_data *context, char *new_name)
{
	context->name = new_name;
}

/* context->name = obs_context_runtime_dup_name(name, context->private). */
void obs_context_setname_assign_dup(struct obs_context_data *context, const char *name);
void obs_context_setname_assign_dup(struct obs_context_data *context, const char *name)
{
	context->name = obs_context_runtime_dup_name(name, context->private);
}

/* HASH_ADD_STR of context to the table whose head is *ptable. */
void obs_context_setname_add(void *ptable, struct obs_context_data *context);
void obs_context_setname_add(void *ptable, struct obs_context_data *context)
{
	struct obs_context_data **table = ptable;

	HASH_ADD_STR(*table, name, context);
}

/* dup_name() and obs_context_deduplicate_name() of obs-context-runtime.c.h
 * through obs-context-runtime-fields.c.h, for the original pair in the C
 * reference's isolated group libobs.ported-context-setname
 * (obs-context-setname-support.c.h). */
char *obs_context_setname_entry_dup_name(const char *name, bool private);
char *obs_context_setname_entry_dup_name(const char *name, bool private)
{
	return obs_context_runtime_dup_name(name, private);
}

char *obs_context_setname_entry_deduplicate(void *phash, const char *name);
char *obs_context_setname_entry_deduplicate(void *phash, const char *name)
{
	return obs_context_runtime_deduplicate_name(phash, name);
}
