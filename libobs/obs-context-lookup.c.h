#include "libobs/build/libobs.pch.h"

/* get_context_by_uuid(), obs_source_addref_safe_(), obs_canvas_addref_safe_(),
 * obs_get_source_by_name(), obs_get_source_by_uuid(), obs_get_canvas_by_name(),
 * obs_get_canvas_by_uuid(), obs_canvas_get_source_by_name() and
 * obs_get_transition_by_name(), moved out of obs.c.h byte for byte. They were
 * the context getters at the top of that file's task section; get_context_by_name()
 * stays in obs-context-name-lookup.h and the core's tables, locks and reference
 * helpers stay where they are. Every one of the seven is declared in obs.h.
 * Since the move, get_context_by_uuid() returns the addref's answer, so a
 * context being destroyed reads as not found (#6486). */

static void *get_context_by_uuid(void *ptable, const char *uuid, pthread_mutex_t *mutex, void *(*addref)(void *))
{
	struct obs_context_data **ht = ptable;
	struct obs_context_data *context;

	/* HASH_FIND_UUID hashes and compares exactly UUID_STR_LENGTH bytes of
	 * the key, so anything that is not that long (an old scene collection's
	 * missing canvas_uuid, an obs-websocket request field) would be read
	 * past its end, and a longer string would match on its prefix. */
	if (!uuid || strnlen(uuid, UUID_STR_LENGTH + 1) != UUID_STR_LENGTH)
		return NULL;

	pthread_mutex_lock(mutex);

	HASH_FIND_UUID(*ht, uuid, context);
	/* A context being destroyed is still in the table at refcount 0: the
	 * addref refuses it and the lookup reads it as not found (#6486). */
	if (context)
		context = (struct obs_context_data *)addref(context);

	pthread_mutex_unlock(mutex);
	return context;
}

static inline void *obs_source_addref_safe_(void *ref)
{
	return obs_source_get_ref(ref);
}

static inline void *obs_canvas_addref_safe_(void *ref)
{
	return obs_canvas_get_ref(ref);
}

obs_source_t *obs_get_source_by_name(const char *name)
{
	obs_source_t *source =
		get_context_by_name(&obs->data.public_sources, name, &obs->data.sources_mutex, obs_source_addref_safe_);
	/* For backwards compat: Also look up source name in main canvas's scenes list. */
	if (!source) {
		source = get_context_by_name(&obs->data.main_canvas->sources, name,
					     &obs->data.main_canvas->sources_mutex, obs_source_addref_safe_);
	}
	return source;
}

obs_source_t *obs_get_source_by_uuid(const char *uuid)
{
	return get_context_by_uuid(&obs->data.sources, uuid, &obs->data.sources_mutex, obs_source_addref_safe_);
}

obs_canvas_t *obs_get_canvas_by_name(const char *name)
{
	return get_context_by_name(&obs->data.named_canvases, name, &obs->data.canvases_mutex, obs_canvas_addref_safe_);
}

obs_canvas_t *obs_get_canvas_by_uuid(const char *uuid)
{
	return get_context_by_uuid(&obs->data.canvases, uuid, &obs->data.canvases_mutex, obs_canvas_addref_safe_);
}

obs_source_t *obs_canvas_get_source_by_name(obs_canvas_t *canvas, const char *name)
{
	return get_context_by_name(&canvas->sources, name, &canvas->sources_mutex, obs_source_addref_safe_);
}

obs_source_t *obs_get_transition_by_name(const char *name)
{
	struct obs_source **first = &obs->data.sources;
	struct obs_source *source;

	pthread_mutex_lock(&obs->data.sources_mutex);

	/* Transitions are private but can be found via this method, so we
	 * can't look them up by name in the public_sources hash table. */
	source = *first;
	while (source) {
		/* A private transition created without a name has none to
		 * match (#6964). */
		const char *source_name = obs_context_name_load(&source->context);
		if (source->info.type == OBS_SOURCE_TYPE_TRANSITION && source_name &&
		    strcmp(source_name, name) == 0) {
			source = obs_source_addref_safe_(source);
			break;
		}
		source = (void *)source->context.hh_uuid.next;
	}

	pthread_mutex_unlock(&obs->data.sources_mutex);
	return source;
}
