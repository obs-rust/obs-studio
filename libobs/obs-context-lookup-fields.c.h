#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust context lookup shims: the core's UUID
 * and name tables, the mutex that guards each one, the reference helpers and
 * the per-context fields stay in C so Rust mirrors no private struct layout.
 * kind: 0 obs->data.sources (UUID), 1 obs->data.canvases (UUID),
 * 2 obs->data.public_sources (name), 3 obs->data.main_canvas->sources (name),
 * 4 obs->data.named_canvases (name), 5 canvas->sources (name, the caller's
 * canvas). Every 0-3 and 5 table holds sources, 1 and 4 hold canvases. */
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
	struct obs_context_data *context = NULL;

	switch (kind) {
	case 0: {
		struct obs_context_data *first = (struct obs_context_data *)obs->data.sources;
		HASH_FIND_UUID(first, uuid, context);
		break;
	}
	default: {
		struct obs_context_data *first = (struct obs_context_data *)obs->data.canvases;
		HASH_FIND_UUID(first, uuid, context);
		break;
	}
	}

	return context;
}

struct obs_context_data *obs_context_lookup_first(uint32_t kind, obs_canvas_t *canvas);
struct obs_context_data *obs_context_lookup_first(uint32_t kind, obs_canvas_t *canvas)
{
	switch (kind) {
	case 0:
		return (struct obs_context_data *)obs->data.sources;
	case 1:
		return (struct obs_context_data *)obs->data.canvases;
	case 2:
		return (struct obs_context_data *)obs->data.public_sources;
	case 3:
		return (struct obs_context_data *)obs->data.main_canvas->sources;
	case 4:
		return (struct obs_context_data *)obs->data.named_canvases;
	default:
		return (struct obs_context_data *)canvas->sources;
	}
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
	return context->name;
}

struct obs_context_data *obs_context_lookup_next(const struct obs_context_data *context);
struct obs_context_data *obs_context_lookup_next(const struct obs_context_data *context)
{
	return context->next;
}

/* obs_get_transition_by_name() walks the UUID table's own chain, not the
 * name list's, so it needs that link and the source type separately. */
bool obs_context_lookup_is_transition(const struct obs_source *source);
bool obs_context_lookup_is_transition(const struct obs_source *source)
{
	return source->info.type == OBS_SOURCE_TYPE_TRANSITION;
}

struct obs_source *obs_context_lookup_uuid_next(const struct obs_source *source);
struct obs_source *obs_context_lookup_uuid_next(const struct obs_source *source)
{
	return (struct obs_source *)source->context.hh_uuid.next;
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
