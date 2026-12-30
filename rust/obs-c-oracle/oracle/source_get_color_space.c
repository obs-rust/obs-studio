/* Tier 3: the unchanged extracted obs_source_get_color_space(), renamed
 * oracle_*, with its routing calls bound to the original C routing
 * (oracle/source_color_space.c), and the production field adapters the Rust
 * shims go through (obs-source-get-color-space-fields.c.h, defined once,
 * here), over the real private layout.
 *
 * A case is up to GET_CS_NODES sources linked to higher indices only (no
 * cycles: the C recurses without end on one), each with its routing fields,
 * async format and transfer, and an optional callback that records which
 * source asked it with which list and answers that source's value.
 *
 * Both sides keep a filter's chain alive with their own real walk: the
 * original with the C one of oracle/source_filter_walk.c. Every source has a
 * filter_mutex, an empty list and real reference counts, so the callback also
 * records the references of the first source's parent, which a walk holds. */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#define obs_source_get_color_space oracle_obs_source_get_color_space
#define obs_source_color_space_route oracle_obs_source_color_space_route
#define obs_source_color_space_pick oracle_obs_source_color_space_pick
#include "libobs/build/libobs.pch.h"
#define obs_source_filter_walk_begin oracle_obs_source_filter_walk_begin
#define obs_source_filter_walk_end oracle_obs_source_filter_walk_end
struct obs_source_filter_walk obs_source_filter_walk_begin(obs_source_t *source);
bool obs_source_filter_walk_end(obs_source_t *source, struct obs_source_filter_walk walk);
#include "source-get-color-space.inc"
#undef obs_source_filter_walk_end
#undef obs_source_filter_walk_begin
#undef obs_source_color_space_pick
#undef obs_source_color_space_route
#undef obs_source_get_color_space
#include "source_get_color_space_fields.inc"

#define GET_CS_NODES 4
#define GET_CS_LIST 4
#define GET_CS_CALLS 8

struct get_cs_case {
	int8_t start; /* -1: NULL */
	uint8_t noise;
	uint8_t count;
	bool null_list;
	int32_t list[GET_CS_LIST];
	int32_t type[GET_CS_NODES];
	uint32_t flags[GET_CS_NODES];
	bool has_data[GET_CS_NODES];
	bool enabled[GET_CS_NODES];
	int8_t parent[GET_CS_NODES]; /* -1: NULL */
	int8_t target[GET_CS_NODES];
	int32_t format[GET_CS_NODES];
	int32_t trc[GET_CS_NODES];
	bool has_callback[GET_CS_NODES];
	int32_t answer[GET_CS_NODES];
};

struct get_cs_result {
	int32_t returned;
	uint32_t calls;
	/* per callback call: the source index, the count, whether the list
	 * pointer was the caller's */
	int32_t call_source[GET_CS_CALLS];
	uint64_t call_count[GET_CS_CALLS];
	bool call_list[GET_CS_CALLS];
	int64_t call_parent_refs[GET_CS_CALLS];
	uint32_t log_count;
	int32_t log_level;
	char log[160];
	bool untouched;
};

struct get_cs_fixture {
	struct obs_source nodes[GET_CS_NODES];
	int data[GET_CS_NODES];
	struct obs_weak_object controls[GET_CS_NODES];
};

void oracle_obs_source_filter_walks_free(obs_source_t *source);
/* Asked by oracle/source_refs.c: this thread's sources have real controls. */
void oracle_filter_walk_real_refs(bool real);

static struct get_cs_result *get_cs_out;
static const enum gs_color_space *get_cs_list;
static const obs_source_t *get_cs_parent;

static enum gs_color_space get_cs_callback(void *data, size_t count, const enum gs_color_space *preferred_spaces)
{
	int index = *(int *)data;
	struct get_cs_result *out = get_cs_out;
	if (out->calls < GET_CS_CALLS) {
		out->call_source[out->calls] = index;
		out->call_count[out->calls] = (uint64_t)count;
		out->call_list[out->calls] = preferred_spaces == get_cs_list;
		out->call_parent_refs[out->calls] =
			get_cs_parent ? os_atomic_load_long(&get_cs_parent->context.control->ref.refs) : -1;
	}
	out->calls++;
	return (enum gs_color_space)(index + 100);
}

#if defined(__GNUC__) || defined(__clang__)
static void get_cs_capture(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void get_cs_capture(int level, const char *format, va_list args, void *param)
{
	struct get_cs_result *out = param;
	out->log_count++;
	out->log_level = level;
	vsnprintf(out->log, sizeof(out->log), format, args);
}

typedef enum gs_color_space (*get_cs_fn)(obs_source_t *, size_t, const enum gs_color_space *);
typedef void (*get_cs_get_log)(log_handler_t *, void **);
typedef void (*get_cs_set_log)(log_handler_t, void *);

get_cs_fn oracle_source_get_color_space_original(void);
get_cs_fn oracle_source_get_color_space_original(void)
{
	return oracle_obs_source_get_color_space;
}

static obs_source_t *get_cs_node(struct get_cs_fixture *f, int8_t i)
{
	return i >= 0 && i < GET_CS_NODES ? &f->nodes[i] : NULL;
}

/* Runs one case through `fn` on fresh noise-filled sources. False when the
 * fixture could not be built. */
typedef void (*get_cs_free)(obs_source_t *);
bool oracle_source_get_color_space_run(get_cs_fn fn, get_cs_free free_walks, get_cs_get_log get, get_cs_set_log set,
				       const struct get_cs_case *c, struct get_cs_result *out);
bool oracle_source_get_color_space_run(get_cs_fn fn, get_cs_free free_walks, get_cs_get_log get, get_cs_set_log set,
				       const struct get_cs_case *c, struct get_cs_result *out)
{
	struct get_cs_fixture *f = malloc(sizeof(*f));
	struct obs_source *before = malloc(sizeof(f->nodes));
	enum gs_color_space list[GET_CS_LIST];
	if (!f || !before) {
		free(f);
		free(before);
		return false;
	}
	memset(f, c->noise, sizeof(*f));
	memset(out, 0, sizeof(*out));
	out->log_level = -1;
	for (size_t i = 0; i < GET_CS_LIST; i++)
		list[i] = (enum gs_color_space)c->list[i];
	for (int i = 0; i < GET_CS_NODES; i++) {
		struct obs_source *s = &f->nodes[i];
		f->data[i] = i;
		s->info.type = (enum obs_source_type)c->type[i];
		s->info.output_flags = c->flags[i];
		s->context.data = c->has_data[i] ? &f->data[i] : NULL;
		s->enabled = c->enabled[i];
		s->filter_parent = get_cs_node(f, c->parent[i]);
		s->filter_target = get_cs_node(f, c->target[i]);
		s->async_format = (enum video_format)c->format[i];
		s->async_trc = (uint8_t)c->trc[i];
		s->info.video_get_color_space = c->has_callback[i] ? get_cs_callback : NULL;
		da_init(s->filters);
		s->filter_walk_state = NULL;
		f->controls[i].ref.refs = 100;
		f->controls[i].ref.weak_refs = 1;
		f->controls[i].object = (obs_object_t *)&s->context;
		s->context.control = &f->controls[i];
		if (pthread_mutex_init(&s->filter_mutex, NULL) != 0)
			abort();
	}
	memcpy(before, f->nodes, sizeof(f->nodes));

	log_handler_t old_handler;
	void *old_param;
	get(&old_handler, &old_param);
	get_cs_out = out;
	get_cs_list = c->null_list ? NULL : list;
	get_cs_parent = c->start >= 0 && c->start < GET_CS_NODES ? f->nodes[c->start].filter_parent : NULL;
	oracle_filter_walk_real_refs(true);
	set(get_cs_capture, out);
	out->returned = (int32_t)fn(get_cs_node(f, c->start), c->count, get_cs_list);
	set(old_handler, old_param);
	get_cs_out = NULL;
	get_cs_list = NULL;
	get_cs_parent = NULL;
	oracle_filter_walk_real_refs(false);

	bool released = true;
	for (int i = 0; i < GET_CS_NODES; i++) {
		struct obs_source *s = &f->nodes[i];
		free_walks ? free_walks(s) : oracle_obs_source_filter_walks_free(s);
		released = released && f->controls[i].ref.refs == 100 && pthread_mutex_trylock(&s->filter_mutex) == 0 &&
			   pthread_mutex_unlock(&s->filter_mutex) == 0;
		/* a used mutex may differ from a new one */
		memcpy(&before[i].filter_mutex, &s->filter_mutex, sizeof(s->filter_mutex));
	}

	out->untouched = released && memcmp(before, f->nodes, sizeof(f->nodes)) == 0;
	for (int i = 0; i < GET_CS_NODES; i++)
		pthread_mutex_destroy(&f->nodes[i].filter_mutex);
	free(before);
	free(f);
	return true;
}
