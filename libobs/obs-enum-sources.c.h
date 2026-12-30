#include "libobs/build/libobs.pch.h"

extern const struct obs_source_info group_info;

/* `source` or the first one after it that has a reference left, with a new
 * one. Under sources_mutex. */
static obs_source_t *enum_sources_alive(obs_source_t *source)
{
	while (source) {
		obs_source_t *alive = obs_source_get_ref(source);
		if (alive)
			return alive;
		source = (obs_source_t *)source->context.hh_uuid.next;
	}
	return NULL;
}

/* The callback and the release run without the mutex (#8020). The walk's
 * reference keeps the source listed, so its next link can be read after them. */
void obs_enum_sources(bool (*enum_proc)(void *, obs_source_t *), void *param)
{
	pthread_mutex_lock(&obs->data.sources_mutex);
	obs_source_t *source = enum_sources_alive(obs->data.sources);
	pthread_mutex_unlock(&obs->data.sources_mutex);

	while (source) {
		obs_source_t *next = NULL;
		bool more = true;

		if (!source->context.private) {
			if (source->info.type == OBS_SOURCE_TYPE_INPUT)
				more = enum_proc(param, source);
			if (more && strcmp(source->info.id, group_info.id) == 0)
				more = enum_proc(param, source);
		}

		if (more) {
			pthread_mutex_lock(&obs->data.sources_mutex);
			next = enum_sources_alive((obs_source_t *)source->context.hh_uuid.next);
			pthread_mutex_unlock(&obs->data.sources_mutex);
		}

		obs_source_release(source);
		source = next;
	}
}

/* The first source at place `*from` of the canvas or after it that has a
 * reference left, with a new one. `*from` is the place after it then. A rename moves a source to the end of the
 * table, so its order is not that of the places. */
static obs_source_t *canvas_source_alive(obs_canvas_t *canvas, uint64_t *from)
{
	obs_source_t *alive = NULL;

	pthread_mutex_lock(&canvas->sources_mutex);
	while (!alive) {
		obs_source_t *first = NULL;
		for (obs_source_t *s = canvas->sources; s; s = (obs_source_t *)s->context.hh.next) {
			if (s->canvas_order >= *from && (!first || s->canvas_order < first->canvas_order))
				first = s;
		}
		if (!first)
			break;
		*from = first->canvas_order + 1;
		alive = obs_source_get_ref(first);
	}
	pthread_mutex_unlock(&canvas->sources_mutex);
	return alive;
}

/* The callback and the release run without the mutex (#8020). A scene can leave
 * the canvas meanwhile, so the walk goes on from its place, not its link. */
void obs_canvas_enum_scenes(obs_canvas_t *canvas, bool (*enum_proc)(void *, obs_source_t *), void *param)
{
	uint64_t place = 0;
	obs_source_t *source = canvas_source_alive(canvas, &place);

	while (source) {
		obs_source_t *next = NULL;

		if (source->info.type != OBS_SOURCE_TYPE_SCENE || enum_proc(param, source))
			next = canvas_source_alive(canvas, &place);

		obs_source_release(source);
		source = next;
	}
}

static inline void obs_enum_uuid(void *pstart, pthread_mutex_t *mutex, bool (*enum_proc)(void *, void *), void *param)
{
	struct obs_context_data **start = pstart, *context, *tmp;

	assert(start);
	assert(mutex);
	assert(enum_proc);

	pthread_mutex_lock(mutex);

	HASH_ITER (hh_uuid, *start, context, tmp) {
		if (!enum_proc(param, context))
			break;
	}

	pthread_mutex_unlock(mutex);
}

void obs_enum_all_sources(bool (*enum_proc)(void *, obs_source_t *), void *param)
{
	obs_enum_uuid(&obs->data.sources, &obs->data.sources_mutex, (bool (*)(void *, void *))enum_proc, param);
}

/* The first named canvas of this order or a later one. A rename moves a canvas
 * to the end of the table, so its order is not that of the list. */
static obs_canvas_t *named_canvas_from(long order)
{
	struct obs_context_data *start = (struct obs_context_data *)obs->data.named_canvases;
	struct obs_context_data *context, *tmp;
	obs_canvas_t *first = NULL;

	HASH_ITER (hh, start, context, tmp) {
		obs_canvas_t *canvas = (obs_canvas_t *)context;
		if (canvas->list_order >= order && (!first || canvas->list_order < first->list_order))
			first = canvas;
	}
	return first;
}

/* The callback can destroy and rename canvases, so the walk goes on from the
 * next one's order, not to that canvas (#7702). */
void obs_enum_canvases(bool (*enum_proc)(void *, obs_canvas_t *), void *param)
{
	pthread_mutex_lock(&obs->data.canvases_mutex);

	obs_canvas_t *canvas = named_canvas_from(0);
	while (canvas) {
		obs_canvas_t *next = named_canvas_from(canvas->list_order + 1);
		long order = next ? next->list_order : 0;
		if (!enum_proc(param, canvas) || !next)
			break;
		canvas = named_canvas_from(order);
	}

	pthread_mutex_unlock(&obs->data.canvases_mutex);
}
