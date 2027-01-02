/* Tier 3 for the registries of outputs, encoders and services (#7702): the
 * original list trio (obs-context-list.c.h), enumeration
 * (obs-enum-contexts.c.h) and lookup by name (obs-registry-by-name.c.h) on one
 * fixture, and the adapters through which the Rust registry reaches the same
 * kind of fixture.
 *
 * A fixture is a real core with real contexts, names, mutexes and control
 * blocks. The test runs the same operations on one fixture through the C table
 * and on another through the Rust table, and compares the traces and
 * snapshots. Traced: 'L' and 'U' with the type for each lock, 'c' with the type
 * and the object for each callback, 'D' for each destroy, and 'X' for a
 * callback without the lock. Everything is written as indices, so that two
 * fixtures compare equal.
 *
 * The third table is the C with the fix of #6486 reverted: its lookup ignores
 * that the object refused a reference. */
#define _NO_CRT_STDIO_INLINE
/* Not the precompiled header: it has obs-context-name-lookup.h, which must see
 * the traced locks below. */
#include "source_registry.h"
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CR_KINDS 3
#define CR_OBJECTS 10
#define CR_TRACE 4096
#define CR_NAME 32
#define CR_NONE (-1)
#define CR_FOREIGN (-2)

typedef bool (*cr_proc)(void *, void *);

struct cr_table {
	void (*insert)(struct obs_context_data *, pthread_mutex_t *, void *);
	void (*remove)(struct obs_context_data *);
	void (*wait)(struct obs_context_data *);
	struct obs_context_data *(*first)(int);
	struct obs_context_data *(*next)(struct obs_context_data *);
	void (*enumerate[CR_KINDS])(cr_proc, void *);
	void *(*by_name[CR_KINDS])(const char *);
};

struct cr_object {
	struct obs_context_data context;
	struct obs_weak_object control;
	char name[CR_NAME];
	volatile long destroys;
};

struct cr_fixture {
	struct obs_core core;
	struct cr_table table;
	struct cr_object objects[CR_KINDS][CR_OBJECTS];
	/* Called by the destroy while the object is still listed. */
	void (*dying)(void *);
	void *dying_param;
};

/* One object as fixture indices: a slot is a list head (0..CR_KINDS-1) or
 * CR_KINDS + the index of the object of the same type whose next it is. */
struct cr_snapshot {
	int32_t mutex[CR_KINDS][CR_OBJECTS];
	int32_t prev_next[CR_KINDS][CR_OBJECTS];
	int32_t next[CR_KINDS][CR_OBJECTS];
	int32_t refs[CR_KINDS][CR_OBJECTS];
	int32_t destroys[CR_KINDS][CR_OBJECTS];
	/* The walk over first() and next(). */
	int32_t walk[CR_KINDS][CR_OBJECTS + 1];
};

/* The fixture this thread works on, and what it did. */
static _Thread_local struct cr_fixture *cr;
static _Thread_local unsigned cr_depth[CR_KINDS];
static _Thread_local char cr_trace[CR_TRACE];
static _Thread_local size_t cr_trace_len;

static void cr_event(char value)
{
	if (cr_trace_len + 1 < sizeof(cr_trace)) {
		cr_trace[cr_trace_len++] = value;
		cr_trace[cr_trace_len] = '\0';
	}
}

static void cr_event2(char what, size_t kind)
{
	cr_event(what);
	cr_event((char)('0' + kind));
}

/* The core of another oracle's fixture (source_registry.h). */
static _Thread_local struct obs_core *cr_sources_core;
static const struct oracle_source_registry_ops *cr_sources_ops;

static struct obs_core *cr_core(void)
{
	/* No table is in this one: the shims ask for the registry of every
	 * table they get. */
	static struct obs_core none;

	return cr_sources_core ? cr_sources_core : cr ? &cr->core : &none;
}

static pthread_mutex_t *cr_mutex(struct cr_fixture *f, size_t kind)
{
	struct obs_core_data *data = &f->core.data;
	return kind == 0 ? &data->outputs_mutex : kind == 1 ? &data->encoders_mutex : &data->services_mutex;
}

static struct obs_context_data **cr_head(struct cr_fixture *f, size_t kind)
{
	struct obs_core_data *data = &f->core.data;
	return kind == 0   ? (struct obs_context_data **)&data->first_output
	       : kind == 1 ? (struct obs_context_data **)&data->first_encoder
			   : (struct obs_context_data **)&data->first_service;
}

static size_t cr_mutex_kind(const pthread_mutex_t *mutex)
{
	size_t kind = 0;
	while (kind < CR_KINDS && mutex != cr_mutex(cr, kind))
		kind++;
	return kind;
}

static int cr_lock(pthread_mutex_t *mutex)
{
	if (cr_sources_core)
		return 0;
	size_t kind = cr_mutex_kind(mutex);
	int result = pthread_mutex_lock(mutex);
	cr_event2('L', kind);
	if (kind < CR_KINDS)
		cr_depth[kind]++;
	return result;
}

static int cr_unlock(pthread_mutex_t *mutex)
{
	if (cr_sources_core)
		return 0;
	size_t kind = cr_mutex_kind(mutex);
	cr_event2('U', kind);
	if (kind < CR_KINDS)
		cr_depth[kind]--;
	return pthread_mutex_unlock(mutex);
}

/* obs_*_get_ref() and obs_*_release() of the original, over libobs's own
 * inline count steps. */
static void *cr_get_ref(void *object)
{
	struct obs_context_data *context = object;
	return obs_weak_ref_get_ref(&context->control->ref) ? object : NULL;
}

static void cr_release(void *object)
{
	struct obs_context_data *context = object;
	if (obs_ref_release(&context->control->ref))
		context->destroy(object);
}

static obs_output_t *cr_output_get_ref(obs_output_t *output)
{
	return cr_get_ref(output);
}
static obs_encoder_t *cr_encoder_get_ref(obs_encoder_t *encoder)
{
	return cr_get_ref(encoder);
}
static obs_service_t *cr_service_get_ref(obs_service_t *service)
{
	return cr_get_ref(service);
}
static void cr_output_release(obs_output_t *output)
{
	cr_release(output);
}
static void cr_encoder_release(obs_encoder_t *encoder)
{
	cr_release(encoder);
}
static void cr_service_release(obs_service_t *service)
{
	cr_release(service);
}

struct obs_context_data *cr_original_first(int type);
struct obs_context_data *cr_original_next(struct obs_context_data *context);

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock cr_lock
#define pthread_mutex_unlock cr_unlock
#define obs cr_core()

#define obs_output_get_ref cr_output_get_ref
#define obs_encoder_get_ref cr_encoder_get_ref
#define obs_service_get_ref cr_service_get_ref
#define obs_output_release cr_output_release
#define obs_encoder_release cr_encoder_release
#define obs_service_release cr_service_release
#include "obs-context-name-lookup.h"

/* The Rust registry's adapters, under their real names. */
#include "libobs/obs-context-registry-fields.c.h"

#define obs_context_data_insert cr_original_insert
#define obs_context_data_remove cr_original_remove
#define obs_context_wait cr_original_wait
#define obs_context_registry_first cr_original_first
#define obs_context_registry_next cr_original_next
#define obs_source_registry_walk oracle_source_registry_original_walk
#define obs_canvas_list_walk oracle_canvas_list_original_walk
#define obs_enum_outputs cr_original_enum_outputs
#define obs_enum_encoders cr_original_enum_encoders
#define obs_enum_services cr_original_enum_services
#define obs_get_output_by_name cr_original_output_by_name
#define obs_get_encoder_by_name cr_original_encoder_by_name
#define obs_get_service_by_name cr_original_service_by_name
void cr_original_insert(struct obs_context_data *context, pthread_mutex_t *mutex, void *first);
void cr_original_remove(struct obs_context_data *context);
void cr_original_wait(struct obs_context_data *context);
void cr_original_enum_outputs(bool (*enum_proc)(void *, obs_output_t *), void *param);
void cr_original_enum_encoders(bool (*enum_proc)(void *, obs_encoder_t *), void *param);
void cr_original_enum_services(bool (*enum_proc)(void *, obs_service_t *), void *param);
obs_output_t *cr_original_output_by_name(const char *name);
obs_encoder_t *cr_original_encoder_by_name(const char *name);
obs_service_t *cr_original_service_by_name(const char *name);
#include "libobs/obs-context-list.c.h"
#include "libobs/obs-context-registry-reference.c.h"
#include "libobs/obs-enum-contexts.c.h"
#include "libobs/obs-registry-by-name.c.h"

/* get_context_by_name() before #6486, for a list without a hash table. */
static void *cr_reverted_by_name(size_t kind, const char *name)
{
	struct obs_context_data *context;

	pthread_mutex_lock(cr_mutex(cr, kind));
	context = *cr_head(cr, kind);
	while (context) {
		if (!context->private && strcmp(context->name, name) == 0) {
			cr_get_ref(context);
			break;
		}
		context = context->next;
	}
	pthread_mutex_unlock(cr_mutex(cr, kind));
	return context;
}
#undef obs_get_service_by_name
#undef obs_get_encoder_by_name
#undef obs_get_output_by_name
#undef obs_enum_services
#undef obs_enum_encoders
#undef obs_enum_outputs
#undef obs_canvas_list_walk
#undef obs_source_registry_walk
#undef obs_context_registry_next
#undef obs_context_registry_first
#undef obs_context_wait
#undef obs_context_data_remove
#undef obs_context_data_insert
#undef obs_service_release
#undef obs_encoder_release
#undef obs_output_release
#undef obs_service_get_ref
#undef obs_encoder_get_ref
#undef obs_output_get_ref
#undef obs
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

static void *cr_reverted_output(const char *name)
{
	return cr_reverted_by_name(0, name);
}
static void *cr_reverted_encoder(const char *name)
{
	return cr_reverted_by_name(1, name);
}
static void *cr_reverted_service(const char *name)
{
	return cr_reverted_by_name(2, name);
}

static void *cr_output_by_name(const char *name)
{
	return cr_original_output_by_name(name);
}
static void *cr_encoder_by_name(const char *name)
{
	return cr_original_encoder_by_name(name);
}
static void *cr_service_by_name(const char *name)
{
	return cr_original_service_by_name(name);
}

static void cr_enum_outputs(cr_proc proc, void *param)
{
	cr_original_enum_outputs((bool (*)(void *, obs_output_t *))proc, param);
}
static void cr_enum_encoders(cr_proc proc, void *param)
{
	cr_original_enum_encoders((bool (*)(void *, obs_encoder_t *))proc, param);
}
static void cr_enum_services(cr_proc proc, void *param)
{
	cr_original_enum_services((bool (*)(void *, obs_service_t *))proc, param);
}

static void cr_index(const struct cr_fixture *f, const void *object, size_t *kind, int32_t *index)
{
	*index = object ? CR_FOREIGN : CR_NONE;
	for (*kind = 0; *kind < CR_KINDS; ++*kind) {
		for (int32_t i = 0; i < CR_OBJECTS; i++) {
			if (object == &f->objects[*kind][i].context) {
				*index = i;
				return;
			}
		}
	}
}

/* The last reference is gone: 'D', the hook, then off the list, as
 * obs_encoder_destroy() does it. The storage stays, so a use after this is a
 * wrong answer and not a crash. */
static void cr_destroy(void *data)
{
	size_t kind;
	int32_t index;
	cr_index(cr, data, &kind, &index);
	cr_event2('D', kind);
	cr_event((char)('a' + index));
	if (cr->dying)
		cr->dying(cr->dying_param);
	os_atomic_inc_long(&cr->objects[kind][index].destroys);
	cr->table.remove(data);
}

/* Fill `table`: 0 the original, 1 the original with #6486 reverted. */
void oracle_context_registry_original(struct cr_table *table, bool reverted);
void oracle_context_registry_original(struct cr_table *table, bool reverted)
{
	*table = (struct cr_table){
		.insert = cr_original_insert,
		.remove = cr_original_remove,
		.wait = cr_original_wait,
		.first = cr_original_first,
		.next = cr_original_next,
		.enumerate = {cr_enum_outputs, cr_enum_encoders, cr_enum_services},
		.by_name = {cr_output_by_name, cr_encoder_by_name, cr_service_by_name},
	};
	if (reverted) {
		table->by_name[0] = cr_reverted_output;
		table->by_name[1] = cr_reverted_encoder;
		table->by_name[2] = cr_reverted_service;
	}
}

/* Make `f` this thread's fixture, with an empty trace. */
void oracle_context_registry_select(struct cr_fixture *f);
void oracle_context_registry_select(struct cr_fixture *f)
{
	cr = f;
	memset(cr_depth, 0, sizeof(cr_depth));
	cr_trace_len = 0;
	cr_trace[0] = '\0';
}

struct cr_fixture *oracle_context_registry_new(const struct cr_table *table);
struct cr_fixture *oracle_context_registry_new(const struct cr_table *table)
{
	struct cr_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	f->table = *table;
	for (size_t kind = 0; kind < CR_KINDS; kind++) {
		if (pthread_mutex_init_recursive(cr_mutex(f, kind)) != 0)
			abort();
		/* Each object here takes one at most, so that no release frees
		 * the block, which is part of the fixture. */
		for (size_t i = 0; i < CR_OBJECTS; i++)
			f->objects[kind][i].control.ref.weak_refs = LONG_MAX / 2;
	}
	oracle_context_registry_select(f);
	return f;
}

/* Every object must be off its list. True when no state is left behind. */
bool oracle_context_registry_free(struct cr_fixture *f);
bool oracle_context_registry_free(struct cr_fixture *f)
{
	const struct obs_core_data *data = &f->core.data;
	bool clean = !data->outputs_registry && !data->encoders_registry && !data->services_registry;
	for (size_t kind = 0; kind < CR_KINDS; kind++)
		pthread_mutex_destroy(cr_mutex(f, kind));
	free(f);
	if (cr == f)
		cr = NULL;
	return clean;
}

/* A new object with one owner. A NULL name needs `private`. */
void oracle_context_registry_insert(uint32_t kind, uint32_t index, const char *name, bool private);
void oracle_context_registry_insert(uint32_t kind, uint32_t index, const char *name, bool private)
{
	struct cr_object *object = &cr->objects[kind][index];
	memset(&object->context, 0, sizeof(object->context));
	memset(object->name, 0, sizeof(object->name));
	object->destroys = 0;
	/* Not the weak count: the thread that destroyed the previous object may
	 * still give back that one's weak reference. */
	object->control.ref.refs = 0;
	object->control.object = (obs_object_t *)&object->context;
	object->context.control = &object->control;
	object->context.destroy = cr_destroy;
	object->context.type = (enum obs_obj_type)(OBS_OBJ_TYPE_OUTPUT + kind);
	object->context.private = private;
	if (name) {
		strncpy(object->name, name, CR_NAME - 1);
		object->context.name = object->name;
	}
	cr->table.insert(&object->context, cr_mutex(cr, kind), cr_head(cr, kind));
}

void oracle_context_registry_remove(uint32_t kind, uint32_t index);
void oracle_context_registry_remove(uint32_t kind, uint32_t index)
{
	cr->table.remove(&cr->objects[kind][index].context);
}

void oracle_context_registry_wait(uint32_t kind, uint32_t index);
void oracle_context_registry_wait(uint32_t kind, uint32_t index)
{
	cr->table.wait(&cr->objects[kind][index].context);
}

/* Give back one strong reference, as the owner. */
void oracle_context_registry_release(uint32_t kind, uint32_t index);
void oracle_context_registry_release(uint32_t kind, uint32_t index)
{
	cr_release(&cr->objects[kind][index].context);
}

/* Write a new name, as the inside of obs_context_data_setname() does. */
void oracle_context_registry_name(uint32_t kind, uint32_t index, const char *name);
void oracle_context_registry_name(uint32_t kind, uint32_t index, const char *name)
{
	strncpy(cr->objects[kind][index].name, name, CR_NAME - 1);
}

struct obs_context_data *oracle_context_registry_context(uint32_t kind, uint32_t index);
struct obs_context_data *oracle_context_registry_context(uint32_t kind, uint32_t index)
{
	return &cr->objects[kind][index].context;
}

/* The index of what the lookup returned, which keeps its new reference. */
int32_t oracle_context_registry_by_name(uint32_t kind, const char *name);
int32_t oracle_context_registry_by_name(uint32_t kind, const char *name)
{
	size_t found_kind;
	int32_t index;
	cr_index(cr, cr->table.by_name[kind](name), &found_kind, &index);
	return index >= 0 && found_kind != kind ? CR_FOREIGN : index;
}

/* Called by a test callback: 'c', the object, and 'X' without the lock. */
int32_t oracle_context_registry_visit(const void *object);
int32_t oracle_context_registry_visit(const void *object)
{
	size_t kind;
	int32_t index;
	cr_index(cr, object, &kind, &index);
	cr_event2('c', kind);
	cr_event((char)('a' + index));
	if (kind >= CR_KINDS || !cr_depth[kind])
		cr_event('X');
	return index;
}

void oracle_context_registry_enumerate(uint32_t kind, cr_proc proc, void *param);
void oracle_context_registry_enumerate(uint32_t kind, cr_proc proc, void *param)
{
	cr->table.enumerate[kind](proc, param);
}

void oracle_context_registry_on_dying(void (*dying)(void *), void *param);
void oracle_context_registry_on_dying(void (*dying)(void *), void *param)
{
	cr->dying = dying;
	cr->dying_param = param;
}

void oracle_context_registry_hold(uint32_t kind, bool hold);
void oracle_context_registry_hold(uint32_t kind, bool hold)
{
	if (hold)
		pthread_mutex_lock(cr_mutex(cr, kind));
	else
		pthread_mutex_unlock(cr_mutex(cr, kind));
}

const char *oracle_context_registry_trace(void);
const char *oracle_context_registry_trace(void)
{
	return cr_trace;
}

/* This thread holds no lock. */
bool oracle_context_registry_idle(void);
bool oracle_context_registry_idle(void)
{
	return !cr_depth[0] && !cr_depth[1] && !cr_depth[2];
}

void oracle_context_registry_snapshot(struct cr_snapshot *out);
void oracle_context_registry_snapshot(struct cr_snapshot *out)
{
	/* The registry's own first() and next() lock; the C ones do not. */
	const size_t trace_len = cr_trace_len;
	memset(out, 0xff, sizeof(*out));
	for (size_t kind = 0; kind < CR_KINDS; kind++) {
		size_t other;
		for (size_t i = 0; i < CR_OBJECTS; i++) {
			const struct cr_object *object = &cr->objects[kind][i];
			const struct obs_context_data *c = &object->context;
			out->mutex[kind][i] = c->mutex ? (int32_t)cr_mutex_kind(c->mutex) : CR_NONE;
			cr_index(cr, c->next, &other, &out->next[kind][i]);
			int32_t slot = c->prev_next ? CR_FOREIGN : CR_NONE;
			for (int32_t j = 0; j < CR_KINDS; j++) {
				if (c->prev_next == cr_head(cr, (size_t)j))
					slot = j;
			}
			for (int32_t j = 0; j < CR_OBJECTS; j++) {
				if (c->prev_next == &cr->objects[kind][j].context.next)
					slot = CR_KINDS + j;
			}
			out->prev_next[kind][i] = slot;
			out->refs[kind][i] = (int32_t)object->control.ref.refs;
			out->destroys[kind][i] = (int32_t)object->destroys;
		}
		struct obs_context_data *at = cr->table.first((int)(OBS_OBJ_TYPE_OUTPUT + kind));
		for (size_t i = 0; at && i <= CR_OBJECTS; i++) {
			cr_index(cr, at, &other, &out->walk[kind][i]);
			at = cr->table.next(at);
		}
	}
	cr_trace_len = trace_len;
	cr_trace[cr_trace_len] = '\0';
}

/* Whether the object is on its list, read under the lock. */
bool oracle_context_registry_listed(uint32_t kind, uint32_t index);
bool oracle_context_registry_listed(uint32_t kind, uint32_t index)
{
	pthread_mutex_lock(cr_mutex(cr, kind));
	bool listed = cr->objects[kind][index].context.prev_next != NULL;
	pthread_mutex_unlock(cr_mutex(cr, kind));
	return listed;
}

/* For the benchmark: `count` encoders named "object 0" (the oldest), and so
 * on, each with one owner. */
struct cr_object *oracle_context_registry_fill(struct cr_fixture *f, size_t count);
struct cr_object *oracle_context_registry_fill(struct cr_fixture *f, size_t count)
{
	struct cr_object *objects = calloc(count, sizeof(*objects));
	if (!objects)
		abort();
	for (size_t i = 0; i < count; i++) {
		struct cr_object *object = &objects[i];
		snprintf(object->name, sizeof(object->name), "object %zu", i);
		object->control.object = (obs_object_t *)&object->context;
		object->control.ref.weak_refs = 1;
		object->context.control = &object->control;
		object->context.destroy = cr_destroy;
		object->context.type = OBS_OBJ_TYPE_ENCODER;
		object->context.name = object->name;
		f->table.insert(&object->context, cr_mutex(f, 1), cr_head(f, 1));
	}
	return objects;
}

void oracle_context_registry_drain(struct cr_fixture *f, struct cr_object *objects, size_t count);
void oracle_context_registry_drain(struct cr_fixture *f, struct cr_object *objects, size_t count)
{
	for (size_t i = 0; i < count; i++)
		f->table.remove(&objects[i].context);
	free(objects);
}

/* One lookup and the release of what it found. */
bool oracle_context_registry_find(const char *name);
bool oracle_context_registry_find(const char *name)
{
	void *found = cr->table.by_name[1](name);
	if (found)
		cr_release(found);
	return found != NULL;
}

void oracle_source_registry_set_ops(const struct oracle_source_registry_ops *ops)
{
	cr_sources_ops = ops;
}

const struct oracle_source_registry_ops *oracle_source_registry_ops(void)
{
	return cr_sources_ops;
}

void oracle_source_registry_use(struct obs_core *core)
{
	if (core && !cr_sources_ops)
		abort();
	cr_sources_core = core;
}

static struct obs_context_data *cr_sources_head(int registry)
{
	const struct obs_core_data *data = &cr_sources_core->data;

	switch (registry) {
	case ORACLE_SOURCES:
		return (struct obs_context_data *)data->sources;
	case ORACLE_PUBLIC_SOURCES:
		return (struct obs_context_data *)data->public_sources;
	case ORACLE_CANVASES:
		return (struct obs_context_data *)data->canvases;
	default:
		return (struct obs_context_data *)data->named_canvases;
	}
}

static bool cr_sources_by_name(int registry)
{
	return registry == ORACLE_PUBLIC_SOURCES || registry == ORACLE_NAMED_CANVASES;
}

static struct obs_context_data *cr_sources_next(int registry, const struct obs_context_data *context)
{
	return cr_sources_by_name(registry) ? context->hh.next : context->hh_uuid.next;
}

static bool cr_sources_in_table(int registry, const struct obs_context_data *context)
{
	const struct obs_context_data *at = cr_sources_head(registry);
	while (at && at != context)
		at = cr_sources_next(registry, at);
	return at != NULL;
}

static void cr_sources_sync(int registry)
{
	struct obs_context_data *context;
	uint64_t place = 0;

	while ((context = cr_sources_ops->walk(registry, &place)) != NULL) {
		if (!cr_sources_in_table(registry, context))
			cr_sources_ops->remove(registry, context);
	}
	for (context = cr_sources_head(registry); context; context = cr_sources_next(registry, context)) {
		if (!cr_sources_ops->contains(registry, context))
			cr_sources_ops->insert(registry, context,
					       cr_sources_by_name(registry) ? context->name : context->uuid);
	}
}

void oracle_source_registry_sync(void)
{
	for (int registry = 0; registry < ORACLE_REGISTRIES; registry++)
		cr_sources_sync(registry);
}

void oracle_source_registry_end(void)
{
	const struct obs_core_data *data = &cr_sources_core->data;

	for (int registry = 0; registry < ORACLE_REGISTRIES; registry++) {
		struct obs_context_data *context;
		uint64_t place = 0;

		while ((context = cr_sources_ops->walk(registry, &place)) != NULL)
			cr_sources_ops->remove(registry, context);
	}
	if (data->sources_registry || data->public_sources_registry || data->canvases_registry ||
	    data->named_canvases_registry)
		abort();
	cr_sources_core = NULL;
}

void oracle_canvas_registry_fill(struct obs_canvas *canvas)
{
	for (struct obs_source *s = canvas->sources; s; s = (struct obs_source *)s->context.hh.next)
		cr_sources_ops->canvas_insert(&canvas->sources_registry, &s->context, s->context.name);
}

void oracle_canvas_registry_end(struct obs_canvas *canvas)
{
	struct obs_context_data *context;

	while ((context = cr_sources_ops->canvas_first(&canvas->sources_registry)) != NULL)
		cr_sources_ops->canvas_remove(&canvas->sources_registry, context);
	if (canvas->sources_registry)
		abort();
}

size_t oracle_source_registry_count(bool public_only)
{
	uint64_t place = 0;
	size_t count = 0;

	while (cr_sources_ops->walk(public_only, &place))
		count++;
	return count;
}
