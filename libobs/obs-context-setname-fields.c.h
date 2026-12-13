#include "libobs/build/libobs.pch.h"

/* Thin live adapters for the Rust port of the context rename pair (#6402):
 * the private struct obs_context_data mutex, name and rename cache fields,
 * the uthash table operations on hh, the mutex calls, dup_name(),
 * obs_context_deduplicate_name() and the duplicate warning stay in C while
 * Rust decides which calls are made, and in which order. A table is passed
 * as the address of its head. */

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
 * the table, so the unique-name hints are dropped (#6515). */
void obs_context_setname_delete(void *ptable, struct obs_context_data *context);
void obs_context_setname_delete(void *ptable, struct obs_context_data *context)
{
	struct obs_context_data **table = ptable;

	HASH_DEL(*table, context);
	obs_context_name_hints_forget();
}

/* context->name != NULL. */
bool obs_context_setname_has_name(const struct obs_context_data *context);
bool obs_context_setname_has_name(const struct obs_context_data *context)
{
	return context->name != NULL;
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

	return obs_context_deduplicate_name(*table, name);
}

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

/* context->name = dup_name(name, context->private). */
void obs_context_setname_assign_dup(struct obs_context_data *context, const char *name);
void obs_context_setname_assign_dup(struct obs_context_data *context, const char *name)
{
	context->name = dup_name(name, context->private);
}

/* HASH_ADD_STR of context to the table whose head is *ptable. */
void obs_context_setname_add(void *ptable, struct obs_context_data *context);
void obs_context_setname_add(void *ptable, struct obs_context_data *context)
{
	struct obs_context_data **table = ptable;

	HASH_ADD_STR(*table, name, context);
}

/* dup_name() and obs_context_deduplicate_name() of obs-context-runtime.c.h,
 * for the original pair in the C reference's isolated group
 * libobs.ported-context-setname (obs-context-setname-support.c.h). */
char *obs_context_setname_entry_dup_name(const char *name, bool private);
char *obs_context_setname_entry_dup_name(const char *name, bool private)
{
	return dup_name(name, private);
}

char *obs_context_setname_entry_deduplicate(void *phash, const char *name);
char *obs_context_setname_entry_deduplicate(void *phash, const char *name)
{
	return obs_context_deduplicate_name(phash, name);
}
