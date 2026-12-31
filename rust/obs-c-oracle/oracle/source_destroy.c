/* Tier 3: the unchanged extracted obs_source_destroy()
 * (libobs/obs-source-destroy.c.h) over the real private layouts, and the
 * production field adapters the Rust export calls
 * (obs-source-destroy-fields.c.h, defined once, here).
 *
 * The core global is a per-thread stand-in core, so the audio source list
 * head, its mutex, the sources mutex, the name and UUID lists and the
 * destruction task queue are the fixture's. Both sides reach the same
 * recording stand-ins for the validity check, the log, the mutex lock and
 * unlock, the two list frees, obs_transition_clear(), the refless and the
 * plain filter removal, the UUID and name removals,
 * obs_canvas_remove_source(), obs_weak_canvas_release(), the profiler and
 * the task queue (obs_source_destroy_defer() is a stand-in whose address the
 * queue names), so the log of calls compares exactly. The destroying store
 * is the real atomic. A stand-in call can rewrite the source's flags, type,
 * privacy, canvas, filter parent and filter count, which the C reads after
 * calls, and clear its next audio source. The source's, its audio list neighbours', the filter array's and
 * the core data's bytes come back with every pointer to one of the
 * fixture's objects written as a fixed number. The real calls run through
 * the real core in test_source_destroy_state. */
#define _NO_CRT_STDIO_INLINE
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"
#include "source_audio_list.h"

#define SDY_LOG 2048
#define SDY_FILTERS 4

/* One case, mirrored by the Rust test (#[repr(C)]). */
struct sdy_case {
	uint8_t noise;
	uint8_t null_source;
	uint8_t private_source;
	uint8_t with_canvas;
	uint8_t with_parent;
	uint8_t clobber_private;
	uint8_t clobber_canvas;
	uint8_t clobber_parent;
	int64_t destroying;
	uint32_t output_flags;
	uint32_t type;
	/* 0 off the list, 1 alone, 2 head, 3 middle, 4 tail. */
	uint32_t list_place;
	uint32_t filters;
	int64_t clobber_at;
	uint32_t clobber_flags;
	uint32_t clobber_type;
	uint32_t clobber_filters;
	/* Non-zero: the clobber also clears the source's next_audio_source. */
	uint32_t clobber_list;
};

struct sdy_fixture {
	struct obs_core core;
	struct obs_source source;
	struct obs_source prev;
	struct obs_source next;
	struct obs_source *filters[SDY_FILTERS];
	char filter_sentinels[SDY_FILTERS];
	char parent_sentinel;
	char canvas_sentinel;
	char queue_sentinel;
	char audio_cb_sentinel;
	char caption_cb_sentinel;
	struct sdy_case c;
	long calls;
	char log[SDY_LOG];
	size_t log_len;
	bool overflow;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct sdy_fixture *sdy_current;
static _Thread_local struct obs_core *sdy_obs;

static void sdy_put(const char *text)
{
	struct sdy_fixture *f = sdy_current;
	size_t len = strlen(text);
	if (f->log_len + len >= SDY_LOG) {
		f->overflow = true;
		return;
	}
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void sdy_put_u(unsigned long value)
{
	char digits[24];
	size_t at = sizeof(digits) - 1;
	digits[at] = '\0';
	do {
		digits[--at] = (char)('0' + value % 10);
		value /= 10;
	} while (value && at);
	sdy_put(digits + at);
}

/* The name of one of the fixture's objects, or "?". */
static const char *sdy_name(const void *pointer)
{
	static const char *const filter_names[SDY_FILTERS] = {"f0", "f1", "f2", "f3"};
	struct sdy_fixture *f = sdy_current;
	if (pointer == NULL)
		return "null";
	/* The context is the source's first member: one address. */
	if (pointer == &f->source || pointer == &f->source.context)
		return "source";
	if (pointer == &f->prev)
		return "prev";
	if (pointer == &f->next)
		return "next";
	for (size_t i = 0; i < SDY_FILTERS; i++) {
		if (pointer == &f->filter_sentinels[i])
			return filter_names[i];
	}
	if (pointer == &f->parent_sentinel)
		return "parent";
	if (pointer == &f->canvas_sentinel)
		return "canvas";
	if (pointer == &f->queue_sentinel)
		return "queue";
	if (pointer == &f->source.audio_cb_mutex)
		return "audio_cb_mutex";
	if (pointer == &f->source.caption_cb_mutex)
		return "caption_cb_mutex";
	if (pointer == &f->source.audio_cb_list.da)
		return "audio_cb_list";
	if (pointer == &f->source.caption_cb_list.da)
		return "caption_cb_list";
	if (pointer == &f->core.data.audio_sources_mutex)
		return "audio_sources_mutex";
	if (pointer == &f->core.data.sources_mutex)
		return "sources_mutex";
	if (pointer == &f->core.data.public_sources)
		return "public_sources";
	if (pointer == &f->core.data.sources)
		return "sources";
	return "?";
}

/* Counts the call and rewrites the flags, the type, the privacy, the
 * canvas, the parent, the filter count and (when asked) the next audio
 * source after the chosen one. */
static void sdy_after(void)
{
	struct sdy_fixture *f = sdy_current;
	if (f->calls++ == f->c.clobber_at) {
		f->source.info.output_flags = f->c.clobber_flags;
		f->source.info.type = (enum obs_source_type)f->c.clobber_type;
		f->source.context.private = f->c.clobber_private;
		f->source.canvas = f->c.clobber_canvas ? (obs_weak_canvas_t *)&f->canvas_sentinel : NULL;
		f->source.filter_parent = f->c.clobber_parent ? (obs_source_t *)&f->parent_sentinel : NULL;
		f->source.filters.num = f->c.clobber_filters;
		if (f->c.clobber_list)
			f->source.next_audio_source = NULL;
		sdy_put("!;");
	}
}

static void sdy_call(const char *name, const void *a, const void *b, const void *c)
{
	sdy_put(name);
	sdy_put("(");
	sdy_put(sdy_name(a));
	if (b) {
		sdy_put(",");
		sdy_put(sdy_name(b));
	}
	if (c) {
		sdy_put(",");
		sdy_put(sdy_name(c));
	}
	sdy_put(");");
}

static bool sdy_object_valid(const void *obj, const char *f, const char *t)
{
	sdy_put("V(");
	sdy_put(sdy_name(obj));
	sdy_put(",");
	sdy_put(f);
	sdy_put(",");
	sdy_put(t);
	sdy_put(");");
	sdy_after();
	return obj != NULL;
}

static void sdy_blog(int level, const char *format, ...)
{
	sdy_put("B(");
	sdy_put_u((unsigned long)level);
	sdy_put(",");
	sdy_put(format);
	sdy_put(");");
	sdy_after();
}

static int sdy_lock(pthread_mutex_t *mutex)
{
	sdy_call("L", mutex, NULL, NULL);
	sdy_after();
	return 0;
}

static int sdy_unlock(pthread_mutex_t *mutex)
{
	sdy_call("U", mutex, NULL, NULL);
	sdy_after();
	return 0;
}

/* darray_free() without the bfree() of the fixture's sentinel array. */
static void sdy_darray_free(struct darray *da)
{
	sdy_call("F", da, NULL, NULL);
	da->array = NULL;
	da->num = 0;
	da->capacity = 0;
	sdy_after();
}

static void sdy_transition_clear(obs_source_t *source)
{
	sdy_call("T", source, NULL, NULL);
	sdy_after();
}

static bool sdy_filter_remove_refless(obs_source_t *source, obs_source_t *filter)
{
	sdy_call("P", source, filter, NULL);
	/* As the real one leaves the removed filter. */
	if (filter == &sdy_current->source)
		filter->filter_parent = NULL;
	sdy_after();
	return true;
}

/* The real one takes the filter out of the chain; this one shifts the
 * fixture's array. */
static void sdy_filter_remove(obs_source_t *source, obs_source_t *filter)
{
	struct sdy_fixture *f = sdy_current;
	sdy_call("R", source, filter, NULL);
	if (source == &f->source && f->source.filters.num) {
		size_t num = f->source.filters.num;
		if (num > SDY_FILTERS)
			num = SDY_FILTERS;
		memmove(&f->filters[0], &f->filters[1], (num - 1) * sizeof(f->filters[0]));
		f->filters[num - 1] = NULL;
		f->source.filters.num--;
	}
	sdy_after();
}

static void sdy_remove_uuid(struct obs_context_data *context, pthread_mutex_t *mutex, void *puuid_head)
{
	sdy_call("Hu", context, mutex, puuid_head);
	sdy_after();
}

static void sdy_remove_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *phead)
{
	sdy_call("Hn", context, mutex, phead);
	sdy_after();
}

static void sdy_canvas_remove_source(obs_source_t *source)
{
	sdy_call("N", source, NULL, NULL);
	sdy_after();
}

static void sdy_weak_canvas_release(obs_weak_canvas_t *weak)
{
	sdy_call("W", weak, NULL, NULL);
	sdy_after();
}

static void sdy_profiler_remove(obs_source_t *source)
{
	sdy_call("Pr", source, NULL, NULL);
	sdy_after();
}

static void sdy_destroy_defer(struct obs_source *source)
{
	(void)source;
}

static bool sdy_queue_task(os_task_queue_t *tq, os_task_t task, void *param)
{
	sdy_call("Q", tq, param, NULL);
	sdy_put(task == (os_task_t)sdy_destroy_defer ? "defer;" : "?;");
	sdy_after();
	return true;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock sdy_lock
#define pthread_mutex_unlock sdy_unlock
#define obs sdy_obs
#define obs_object_valid sdy_object_valid
#define blog sdy_blog
#define darray_free sdy_darray_free
#define obs_transition_clear sdy_transition_clear
#define obs_source_filter_remove_refless sdy_filter_remove_refless
#define obs_source_filter_remove sdy_filter_remove
#define obs_context_data_remove_uuid sdy_remove_uuid
#define obs_context_data_remove_name sdy_remove_name
#define obs_canvas_remove_source sdy_canvas_remove_source
#define obs_weak_canvas_release sdy_weak_canvas_release
#define source_profiler_remove_source sdy_profiler_remove
#define os_task_queue_queue_task sdy_queue_task
#define obs_source_destroy_defer sdy_destroy_defer
void oracle_obs_source_destroy(struct obs_source *source);
#define obs_source_destroy oracle_obs_source_destroy
#include "source-destroy.inc"
#undef obs_source_destroy
#include "source_destroy_fields.inc"
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef obs
#undef obs_object_valid
#undef blog
#undef darray_free
#undef obs_transition_clear
#undef obs_source_filter_remove_refless
#undef obs_source_filter_remove
#undef obs_context_data_remove_uuid
#undef obs_context_data_remove_name
#undef obs_canvas_remove_source
#undef obs_weak_canvas_release
#undef source_profiler_remove_source
#undef os_task_queue_queue_task
#undef obs_source_destroy_defer
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* A pointer to one of the fixture's objects as a fixed number; anything
 * else unchanged. */
static void *sdy_normalize(const struct sdy_fixture *f, const void *pointer)
{
	const void *known[] = {
		&f->core.data.first_audio_source,
		&f->source,
		&f->prev,
		&f->next,
		&f->source.next_audio_source,
		&f->prev.next_audio_source,
		&f->next.next_audio_source,
		&f->filters[0],
		&f->filter_sentinels[0],
		&f->filter_sentinels[1],
		&f->filter_sentinels[2],
		&f->filter_sentinels[3],
		&f->parent_sentinel,
		&f->canvas_sentinel,
		&f->queue_sentinel,
		&f->audio_cb_sentinel,
		&f->caption_cb_sentinel,
	};
	for (size_t i = 0; i < sizeof(known) / sizeof(known[0]); i++) {
		if (pointer == known[i])
			return (void *)(uintptr_t)(0xa1 + i);
	}
	return (void *)(uintptr_t)pointer;
}

static void sdy_normalize_source(const struct sdy_fixture *f, struct obs_source *s)
{
	s->next_audio_source = sdy_normalize(f, s->next_audio_source);
	s->prev_next_audio_source = sdy_normalize(f, s->prev_next_audio_source);
	s->canvas = sdy_normalize(f, s->canvas);
	s->filter_parent = sdy_normalize(f, s->filter_parent);
	s->filters.array = sdy_normalize(f, s->filters.array);
	s->audio_cb_list.array = sdy_normalize(f, s->audio_cb_list.array);
	s->caption_cb_list.array = sdy_normalize(f, s->caption_cb_list.array);
}

typedef void (*sdy_destroy_fn)(struct obs_source *source);

size_t oracle_sdy_source_size(void);
size_t oracle_sdy_source_size(void)
{
	return sizeof(struct obs_source);
}

size_t oracle_sdy_data_size(void);
size_t oracle_sdy_data_size(void)
{
	return sizeof(struct obs_core_data);
}

size_t oracle_sdy_case_size(void);
size_t oracle_sdy_case_size(void)
{
	return sizeof(struct sdy_case);
}

/* Links the source into the fixture's audio list at `place` (see
 * struct sdy_case), as obs_source_init_finalize() links sources; off the
 * list its prev_next_audio_source is NULL. */
static void sdy_link(struct sdy_fixture *f, uint32_t place)
{
	struct obs_source **head = &f->core.data.first_audio_source;
	struct obs_source *order[3];
	size_t count = 0;
	f->source.prev_next_audio_source = NULL;
	f->prev.next_audio_source = NULL;
	f->prev.prev_next_audio_source = NULL;
	f->next.next_audio_source = NULL;
	f->next.prev_next_audio_source = NULL;
	switch (place) {
	case 1:
		order[count++] = &f->source;
		break;
	case 2:
		order[count++] = &f->source;
		order[count++] = &f->next;
		break;
	case 3:
		order[count++] = &f->prev;
		order[count++] = &f->source;
		order[count++] = &f->next;
		break;
	case 4:
		order[count++] = &f->prev;
		order[count++] = &f->source;
		break;
	default:
		/* Off the list: the list holds the other two. */
		order[count++] = &f->prev;
		order[count++] = &f->next;
		break;
	}
	*head = order[0];
	struct obs_source **link = head;
	for (size_t i = 0; i < count; i++) {
		order[i]->prev_next_audio_source = link;
		order[i]->next_audio_source = i + 1 < count ? order[i + 1] : NULL;
		link = &order[i]->next_audio_source;
	}
	if (place == 0 || place > 4)
		f->source.prev_next_audio_source = NULL;
}

/* One obs_source_destroy() on a noise-filled real-layout source in a
 * noise-filled stand-in core; `fn` NULL runs the original C. The source is
 * NULL when `null_source`. Writes the log and the normalized bytes of the
 * source, its two audio list neighbours (each `source_size`), the core
 * data (`data_size`) and the filter array (`SDY_FILTERS` pointers); false
 * when a size is wrong or a buffer overflowed. */
bool oracle_sdy_run(sdy_destroy_fn fn, const struct sdy_case *c, char *log, size_t log_size, uint8_t *source_bytes,
		    uint8_t *prev_bytes, uint8_t *next_bytes, size_t source_size, uint8_t *data_bytes, size_t data_size,
		    uint64_t *filter_values, size_t filter_count);
bool oracle_sdy_run(sdy_destroy_fn fn, const struct sdy_case *c, char *log, size_t log_size, uint8_t *source_bytes,
		    uint8_t *prev_bytes, uint8_t *next_bytes, size_t source_size, uint8_t *data_bytes, size_t data_size,
		    uint64_t *filter_values, size_t filter_count)
{
	struct sdy_fixture *f = malloc(sizeof(*f));
	if (!f || source_size != sizeof(f->source) || data_size != sizeof(f->core.data) ||
	    filter_count != SDY_FILTERS) {
		free(f);
		return false;
	}
	memset(f, c->noise, sizeof(*f));
	f->c = *c;
	f->source.destroying = (long)c->destroying;
	f->source.info.output_flags = c->output_flags;
	f->source.info.type = (enum obs_source_type)c->type;
	f->source.context.private = c->private_source;
	f->source.canvas = c->with_canvas ? (obs_weak_canvas_t *)&f->canvas_sentinel : NULL;
	f->source.filter_parent = c->with_parent ? (obs_source_t *)&f->parent_sentinel : NULL;
	for (size_t i = 0; i < SDY_FILTERS; i++)
		f->filters[i] = (obs_source_t *)&f->filter_sentinels[i];
	f->source.filters.array = f->filters;
	f->source.filters.num = c->filters > SDY_FILTERS ? SDY_FILTERS : c->filters;
	f->source.audio_cb_list.array = (struct audio_cb_info *)&f->audio_cb_sentinel;
	f->source.caption_cb_list.array = (struct caption_cb_info *)&f->caption_cb_sentinel;
	f->core.destruction_task_thread = (os_task_queue_t *)&f->queue_sentinel;
	sdy_link(f, c->list_place);
	f->calls = 0;
	f->log[0] = '\0';
	f->log_len = 0;
	f->overflow = false;
	sdy_current = f;
	sdy_obs = &f->core;
	static const struct oracle_audio_list_hooks hooks = {sdy_lock, sdy_unlock};
	oracle_audio_list_set(&f->core, &hooks);

	struct obs_source *source = c->null_source ? NULL : &f->source;
	if (fn)
		fn(source);
	else
		oracle_obs_source_destroy(source);

	sdy_current = NULL;
	sdy_obs = NULL;
	oracle_audio_list_set(NULL, NULL);
	sdy_normalize_source(f, &f->source);
	sdy_normalize_source(f, &f->prev);
	sdy_normalize_source(f, &f->next);
	f->core.data.first_audio_source = sdy_normalize(f, f->core.data.first_audio_source);
	memcpy(source_bytes, &f->source, sizeof(f->source));
	memcpy(prev_bytes, &f->prev, sizeof(f->prev));
	memcpy(next_bytes, &f->next, sizeof(f->next));
	memcpy(data_bytes, &f->core.data, sizeof(f->core.data));
	for (size_t i = 0; i < SDY_FILTERS; i++)
		filter_values[i] = (uint64_t)(uintptr_t)sdy_normalize(f, f->filters[i]);

	bool ok = !f->overflow && f->log_len < log_size;
	if (ok)
		memcpy(log, f->log, f->log_len + 1);
	free(f);
	return ok;
}
