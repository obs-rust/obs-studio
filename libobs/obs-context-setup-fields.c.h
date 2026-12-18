#include "libobs/build/libobs.pch.h"

/* Thin live adapters for the Rust port of the context setup trio (#6406):
 * the private struct obs_context_data fields, the zeroing, the mutex calls,
 * the signal and proc handlers, the UUID copy and generation, the obs_data
 * references, the hotkey release, the list removal, the frees and the
 * weak-reference control block stay in C while Rust decides which calls are
 * made, and in which order. dup_name() moved to
 * obs-context-runtime-fields.c.h. */

/* The context runtime entry point (#7091) this file calls, defined by the
 * hidden Rust shims in the hybrid or obs-context-runtime-support.c.h in the C
 * reference. */
char *obs_context_runtime_dup_name(const char *name, bool private);

/* memset(context, 0, sizeof(*context)), then its private flag and type. */
void obs_context_setup_reset(struct obs_context_data *context, enum obs_obj_type type, bool private);
void obs_context_setup_reset(struct obs_context_data *context, enum obs_obj_type type, bool private)
{
	assert(context);
	memset(context, 0, sizeof(*context));
	context->private = private;
	context->type = type;
}

/* pthread_mutex_init_value, then pthread_mutex_init of the rename-cache
 * mutex: false when it failed. */
bool obs_context_setup_init_rename_mutex(struct obs_context_data *context);
bool obs_context_setup_init_rename_mutex(struct obs_context_data *context)
{
	pthread_mutex_init_value(&context->rename_cache_mutex);
	return pthread_mutex_init(&context->rename_cache_mutex, NULL) == 0;
}

/* context->signals = signal_handler_create(): false when it failed. */
bool obs_context_setup_create_signals(struct obs_context_data *context);
bool obs_context_setup_create_signals(struct obs_context_data *context)
{
	context->signals = signal_handler_create();
	return context->signals != NULL;
}

/* context->procs = proc_handler_create(): false when it failed. */
bool obs_context_setup_create_procs(struct obs_context_data *context);
bool obs_context_setup_create_procs(struct obs_context_data *context)
{
	context->procs = proc_handler_create();
	return context->procs != NULL;
}

/* strlen(uuid) == UUID_STR_LENGTH. */
bool obs_context_setup_uuid_is_full(const char *uuid);
bool obs_context_setup_uuid_is_full(const char *uuid)
{
	return strlen(uuid) == UUID_STR_LENGTH;
}

/* context->uuid = bstrdup(uuid). */
void obs_context_setup_copy_uuid(struct obs_context_data *context, const char *uuid);
void obs_context_setup_copy_uuid(struct obs_context_data *context, const char *uuid)
{
	context->uuid = bstrdup(uuid);
}

/* context->uuid = os_generate_uuid(). */
void obs_context_setup_generate_uuid(struct obs_context_data *context);
void obs_context_setup_generate_uuid(struct obs_context_data *context)
{
	context->uuid = os_generate_uuid();
}

/* context->name = obs_context_runtime_dup_name(name, context->private). */
void obs_context_setup_assign_name(struct obs_context_data *context, const char *name);
void obs_context_setup_assign_name(struct obs_context_data *context, const char *name)
{
	context->name = obs_context_runtime_dup_name(name, context->private);
}

/* context->settings = obs_data_newref(settings). */
void obs_context_setup_take_settings(struct obs_context_data *context, obs_data_t *settings);
void obs_context_setup_take_settings(struct obs_context_data *context, obs_data_t *settings)
{
	context->settings = obs_data_newref(settings);
}

/* context->hotkey_data = obs_data_newref(hotkey_data). */
void obs_context_setup_take_hotkey_data(struct obs_context_data *context, obs_data_t *hotkey_data);
void obs_context_setup_take_hotkey_data(struct obs_context_data *context, obs_data_t *hotkey_data)
{
	context->hotkey_data = obs_data_newref(hotkey_data);
}

void obs_context_setup_release_hotkeys(struct obs_context_data *context);
void obs_context_setup_release_hotkeys(struct obs_context_data *context)
{
	obs_hotkeys_context_release(context);
}

void obs_context_setup_destroy_signals(struct obs_context_data *context);
void obs_context_setup_destroy_signals(struct obs_context_data *context)
{
	signal_handler_destroy(context->signals);
}

void obs_context_setup_destroy_procs(struct obs_context_data *context);
void obs_context_setup_destroy_procs(struct obs_context_data *context)
{
	proc_handler_destroy(context->procs);
}

void obs_context_setup_release_settings(struct obs_context_data *context);
void obs_context_setup_release_settings(struct obs_context_data *context)
{
	obs_data_release(context->settings);
}

/* obs_context_data_remove(context): out of its encoder, output or service
 * list. */
void obs_context_setup_remove(struct obs_context_data *context);
void obs_context_setup_remove(struct obs_context_data *context)
{
	obs_context_data_remove(context);
}

void obs_context_setup_destroy_rename_mutex(struct obs_context_data *context);
void obs_context_setup_destroy_rename_mutex(struct obs_context_data *context)
{
	pthread_mutex_destroy(&context->rename_cache_mutex);
}

/* bfree(context->name). */
void obs_context_setup_free_name(struct obs_context_data *context);
void obs_context_setup_free_name(struct obs_context_data *context)
{
	bfree(context->name);
}

/* bfree(context->uuid). */
void obs_context_setup_free_uuid(struct obs_context_data *context);
void obs_context_setup_free_uuid(struct obs_context_data *context)
{
	bfree((void *)(uintptr_t)context->uuid);
}

/* context->rename_cache.num. */
size_t obs_context_setup_cached_names(const struct obs_context_data *context);
size_t obs_context_setup_cached_names(const struct obs_context_data *context)
{
	return context->rename_cache.num;
}

/* bfree(context->rename_cache.array[index]). */
void obs_context_setup_free_cached_name(struct obs_context_data *context, size_t index);
void obs_context_setup_free_cached_name(struct obs_context_data *context, size_t index)
{
	bfree(context->rename_cache.array[index]);
}

/* da_free(context->rename_cache). */
void obs_context_setup_free_rename_cache(struct obs_context_data *context);
void obs_context_setup_free_rename_cache(struct obs_context_data *context)
{
	da_free(context->rename_cache);
}

/* memset(context, 0, sizeof(*context)). */
void obs_context_setup_clear(struct obs_context_data *context);
void obs_context_setup_clear(struct obs_context_data *context)
{
	memset(context, 0, sizeof(*context));
}

/* context->control = bzalloc(sizeof(obs_weak_object_t)), its object set. */
void obs_context_setup_create_control(struct obs_context_data *context, void *object);
void obs_context_setup_create_control(struct obs_context_data *context, void *object)
{
	context->control = bzalloc(sizeof(obs_weak_object_t));
	context->control->object = object;
}

/* context->destroy = destroy. */
void obs_context_setup_set_destroy(struct obs_context_data *context, obs_destroy_cb destroy);
void obs_context_setup_set_destroy(struct obs_context_data *context, obs_destroy_cb destroy)
{
	context->destroy = destroy;
}

/* dup_name() of obs-context-runtime.c.h through
 * obs-context-runtime-fields.c.h, for the original trio in the C
 * reference's isolated group libobs.ported-context-setup
 * (obs-context-setup-support.c.h). */
char *obs_context_setup_entry_dup_name(const char *name, bool private);
char *obs_context_setup_entry_dup_name(const char *name, bool private)
{
	return obs_context_runtime_dup_name(name, private);
}
