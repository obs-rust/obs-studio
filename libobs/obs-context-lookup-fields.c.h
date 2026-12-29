#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust context lookup shims: the core's UUID
 * and name tables, the mutex that guards each one, the reference helpers and
 * the per-context fields stay in C so Rust mirrors no private struct layout.
 * kind: 0 all sources, 1 obs->data.canvases (UUID), 2 the public sources,
 * 3 the main canvas's sources (name), 4 obs->data.named_canvases (name),
 * 5 the caller's canvas's sources (name). All but 1 and 4 are registries of
 * obs-core (#7702): only their mutex and references are here. */
static pthread_mutex_t *obs_context_lookup_mutex(uint32_t kind, obs_canvas_t *canvas)
{
	switch (kind) {
	case 0:
	case 2:
		return &obs->data.sources_mutex;
	case 1:
	case 4:
		return &obs->data.canvases_mutex;
	case 3:
		return &obs->data.main_canvas->sources_mutex;
	default:
		return &canvas->sources_mutex;
	}
}

void obs_context_lookup_lock(uint32_t kind, obs_canvas_t *canvas);
void obs_context_lookup_lock(uint32_t kind, obs_canvas_t *canvas)
{
	pthread_mutex_lock(obs_context_lookup_mutex(kind, canvas));
}

void obs_context_lookup_unlock(uint32_t kind, obs_canvas_t *canvas);
void obs_context_lookup_unlock(uint32_t kind, obs_canvas_t *canvas)
{
	pthread_mutex_unlock(obs_context_lookup_mutex(kind, canvas));
}

/* The caller always passes a UUID of exactly UUID_STR_LENGTH bytes, which is
 * the length HASH_FIND_UUID hashes and compares. */
struct obs_context_data *obs_context_lookup_find_uuid(uint32_t kind, const char *uuid);
struct obs_context_data *obs_context_lookup_find_uuid(uint32_t kind, const char *uuid)
{
	struct obs_context_data *first = (struct obs_context_data *)obs->data.canvases;
	struct obs_context_data *context = NULL;

	UNUSED_PARAMETER(kind);
	HASH_FIND_UUID(first, uuid, context);
	return context;
}

/* The named canvases, the only name table that is still in C. */
struct obs_context_data *obs_context_lookup_first(void);
struct obs_context_data *obs_context_lookup_first(void)
{
	return (struct obs_context_data *)obs->data.named_canvases;
}

/* The registry of a canvas's sources: the main canvas's for kind 3. */
void **obs_context_lookup_canvas_registry(uint32_t kind, obs_canvas_t *canvas);
void **obs_context_lookup_canvas_registry(uint32_t kind, obs_canvas_t *canvas)
{
	return kind == 3 ? &obs->data.main_canvas->sources_registry : &canvas->sources_registry;
}

bool obs_context_lookup_has_hash_table(const struct obs_context_data *first);
bool obs_context_lookup_has_hash_table(const struct obs_context_data *first)
{
	return first->hh.tbl != NULL;
}

struct obs_context_data *obs_context_lookup_hash_find(struct obs_context_data *first, const char *name);
struct obs_context_data *obs_context_lookup_hash_find(struct obs_context_data *first, const char *name)
{
	struct obs_context_data *context = NULL;
	HASH_FIND_STR(first, name, context);
	return context;
}

bool obs_context_lookup_is_private(const struct obs_context_data *context);
bool obs_context_lookup_is_private(const struct obs_context_data *context)
{
	return context->private;
}

const char *obs_context_lookup_name(const struct obs_context_data *context);
const char *obs_context_lookup_name(const struct obs_context_data *context)
{
	return obs_context_name_load(context);
}

struct obs_context_data *obs_context_lookup_next(const struct obs_context_data *context);
struct obs_context_data *obs_context_lookup_next(const struct obs_context_data *context)
{
	return context->next;
}

/* For obs_get_transition_by_name(), which walks all sources. */
bool obs_context_lookup_is_transition(const struct obs_source *source);
bool obs_context_lookup_is_transition(const struct obs_source *source)
{
	return source->info.type == OBS_SOURCE_TYPE_TRANSITION;
}

/* One more strong reference on a matched context, or NULL for one that is
 * being destroyed (its last reference is already gone), which the lookup then
 * returns (#6486). */
struct obs_context_data *obs_context_lookup_addref_safe(uint32_t kind, struct obs_context_data *context);
struct obs_context_data *obs_context_lookup_addref_safe(uint32_t kind, struct obs_context_data *context)
{
	switch (kind) {
	case 1:
	case 4:
		return (struct obs_context_data *)obs_canvas_get_ref((obs_canvas_t *)context);
	default:
		return (struct obs_context_data *)obs_source_get_ref((obs_source_t *)context);
	}
}

/* The transition walk's reference: like the name and UUID lookups, it returns
 * the answer, so a matched source that is going away yields NULL. */
struct obs_source *obs_context_lookup_source_addref_safe(struct obs_source *source);
struct obs_source *obs_context_lookup_source_addref_safe(struct obs_source *source)
{
	return obs_source_get_ref(source);
}
