/* Original obs_gpu_owner_push() / obs_gpu_owner_pop() and gpu_memory_hook
 * (#6470), renamed oracle_*, and the real-named owner-name adapter of
 * obs-gpu-owner-fields.c.h (under cargo test the only definition of its
 * name). The original files through recording source_profiler_gpu_create()
 * / _destroy() stand-ins and reads the owner's plugin through a stand-in
 * obs_source_get_owner_mod_name(); the Rust probe records into the same
 * log and reads the same stand-in.
 *
 * The Tier 3 probe runs the original and the Rust shims over the same
 * push/pop sequences on several threads, comparing every returned owner,
 * and the original hook and the Rust hook body over the same owners and
 * resources, comparing every filed entry (resource, owner, name, plugin,
 * bytes) and every destroyed resource field by field. No exclusions or
 * intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define GPO_EVENTS 16
#define GPO_TEXT 32

/* One table call, as source_profiler_gpu_create() / _destroy() were asked:
 * kind 1 created, 2 destroyed. Strings are copied; has_* tells NULL. */
struct gpo_event {
	int32_t kind;
	const void *resource;
	const void *owner;
	bool has_name;
	bool has_plugin;
	char name[GPO_TEXT];
	char plugin[GPO_TEXT];
	uint64_t bytes;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct gpo_event gpo_events[GPO_EVENTS];
static _Thread_local size_t gpo_count;
static _Thread_local const char *gpo_plugin;

static void gpo_copy(char *out, bool *has, const char *text)
{
	*has = text != NULL;
	memset(out, 0, GPO_TEXT);
	if (text)
		strncpy(out, text, GPO_TEXT - 1);
}

/* Records a created resource; the Rust probe's table records here too. */
void oracle_gpo_created(const void *resource, const void *owner, const char *name, const char *plugin, uint64_t bytes);
void oracle_gpo_created(const void *resource, const void *owner, const char *name, const char *plugin, uint64_t bytes)
{
	if (gpo_count < GPO_EVENTS) {
		struct gpo_event *e = &gpo_events[gpo_count];
		e->kind = 1;
		e->resource = resource;
		e->owner = owner;
		gpo_copy(e->name, &e->has_name, name);
		gpo_copy(e->plugin, &e->has_plugin, plugin);
		e->bytes = bytes;
	}
	gpo_count++;
}

/* Records a destroyed resource. */
void oracle_gpo_destroyed(const void *resource);
void oracle_gpo_destroyed(const void *resource)
{
	if (gpo_count < GPO_EVENTS) {
		struct gpo_event *e = &gpo_events[gpo_count];
		memset(e, 0, sizeof(*e));
		e->kind = 2;
		e->resource = resource;
	}
	gpo_count++;
}

/* The owner's plugin: the stand-in obs_source_get_owner_mod_name() both
 * sides read, this thread's configured name (NULL: a core source). */
const char *oracle_gpo_plugin(const obs_source_t *source);
const char *oracle_gpo_plugin(const obs_source_t *source)
{
	UNUSED_PARAMETER(source);
	return gpo_plugin;
}

void oracle_gpo_set_plugin(const char *plugin);
void oracle_gpo_set_plugin(const char *plugin)
{
	gpo_plugin = plugin;
}

obs_source_t *oracle_obs_gpu_owner_push(obs_source_t *source);
void oracle_obs_gpu_owner_pop(obs_source_t *previous);
extern const struct gs_memory_hook oracle_gpu_memory_hook;

#define obs_gpu_owner_push oracle_obs_gpu_owner_push
#define obs_gpu_owner_pop oracle_obs_gpu_owner_pop
#define gpu_memory_created oracle_gpu_memory_created
#define gpu_memory_hook oracle_gpu_memory_hook
#define gpu_owner oracle_gpu_owner
#define source_profiler_gpu_create oracle_gpo_created
#define source_profiler_gpu_destroy oracle_gpo_destroyed
#define obs_source_get_owner_mod_name oracle_gpo_plugin
#include "libobs/obs-gpu-owner.c.h"
#undef obs_source_get_owner_mod_name
#undef source_profiler_gpu_destroy
#undef source_profiler_gpu_create
#undef gpu_owner
#undef gpu_memory_hook
#undef gpu_memory_created
#undef obs_gpu_owner_pop
#undef obs_gpu_owner_push

#include "gpu_owner_fields.inc"

/* The original hook's two calls, through the installed struct. */
void oracle_gpo_hook_created(const void *resource, uint64_t bytes);
void oracle_gpo_hook_created(const void *resource, uint64_t bytes)
{
	oracle_gpu_memory_hook.created(resource, bytes);
}

void oracle_gpo_hook_destroyed(const void *resource);
void oracle_gpo_hook_destroyed(const void *resource)
{
	oracle_gpu_memory_hook.destroyed(resource);
}

/* A fixture source: a real struct obs_source filled with 0x5a, named with
 * a copy of `name` (NULL allowed). */
obs_source_t *oracle_gpo_source(const char *name);
obs_source_t *oracle_gpo_source(const char *name)
{
	obs_source_t *source = malloc(sizeof(*source));
	if (!source)
		return NULL;
	memset(source, 0x5a, sizeof(*source));
	source->context.name = NULL;
	if (name) {
		size_t size = strlen(name) + 1;
		source->context.name = malloc(size);
		if (!source->context.name) {
			free(source);
			return NULL;
		}
		memcpy(source->context.name, name, size);
	}
	return source;
}

void oracle_gpo_source_free(obs_source_t *source);
void oracle_gpo_source_free(obs_source_t *source)
{
	if (source)
		free(source->context.name);
	free(source);
}

/* Clears this thread's log. */
void oracle_gpo_reset(void);
void oracle_gpo_reset(void)
{
	memset(gpo_events, 0, sizeof(gpo_events));
	gpo_count = 0;
}

/* How many table calls were made; the first `max` are copied to `out`. */
size_t oracle_gpo_events(struct gpo_event *out, size_t max);
size_t oracle_gpo_events(struct gpo_event *out, size_t max)
{
	for (size_t i = 0; i < max && i < gpo_count && i < GPO_EVENTS; i++)
		out[i] = gpo_events[i];
	return gpo_count;
}
