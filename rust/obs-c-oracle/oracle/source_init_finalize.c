/* Tier 3: the unchanged extracted obs_source_init_finalize()
 * (libobs/obs-source-init-finalize.c.h, through its wrapper
 * obs_source_create_internal_finalize()) over the real private layouts, and
 * the production field adapters the Rust shim calls
 * (obs-source-init-finalize-fields.c.h, defined once, here).
 *
 * The core global is a per-thread stand-in core, so the audio source list
 * head, its mutex, the sources mutex and the name and UUID lists are the
 * fixture's. Both sides reach the same recording stand-ins for the mutex
 * lock and unlock, obs_canvas_insert_source(), obs_canvas_get_weak_canvas(),
 * obs_context_data_insert_name() and obs_context_data_insert_uuid(), so the
 * log of calls compares exactly. A stand-in call can rewrite the source's
 * info.output_flags and context.private and the list head, which the C
 * reads after the lock and between the calls. The new source's, the old
 * head's and the core data's bytes come back with every pointer to one of
 * the fixture's objects written as a fixed number. The real calls run
 * through the real core in test_source_init_finalize_state. */
#define _NO_CRT_STDIO_INLINE
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"
#include "source_audio_list.h"

#define SIF_LOG 1024

struct sif_fixture {
	struct obs_core core;
	struct obs_source source;
	struct obs_source head;
	char canvas_sentinel;
	char weak_sentinel;
	long clobber_at;
	uint32_t clobber_flags;
	bool clobber_private;
	bool clobber_head;
	long calls;
	char log[SIF_LOG];
	size_t log_len;
	bool overflow;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct sif_fixture *sif_current;
static _Thread_local struct obs_core *sif_obs;

static void sif_put(const char *text)
{
	struct sif_fixture *f = sif_current;
	size_t len = strlen(text);
	if (f->log_len + len >= SIF_LOG) {
		f->overflow = true;
		return;
	}
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

/* The name of one of the fixture's objects, or "?". */
static const char *sif_name(const void *pointer)
{
	struct sif_fixture *f = sif_current;
	if (pointer == NULL)
		return "null";
	/* The context is the source's first member: one address. */
	if (pointer == &f->source || pointer == &f->source.context)
		return "source";
	if (pointer == &f->canvas_sentinel)
		return "canvas";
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

/* Counts the call and rewrites the flags, the privacy and the list head
 * after the chosen one. */
static void sif_after(void)
{
	struct sif_fixture *f = sif_current;
	if (f->calls++ == f->clobber_at) {
		f->source.info.output_flags = f->clobber_flags;
		f->source.context.private = f->clobber_private;
		f->core.data.first_audio_source = f->clobber_head ? &f->head : NULL;
		sif_put("!;");
	}
}

static void sif_call(const char *name, const void *a, const void *b, const void *c)
{
	sif_put(name);
	sif_put("(");
	sif_put(sif_name(a));
	if (b) {
		sif_put(",");
		sif_put(sif_name(b));
	}
	if (c) {
		sif_put(",");
		sif_put(sif_name(c));
	}
	sif_put(");");
}

static int sif_lock(pthread_mutex_t *mutex)
{
	sif_call("L", mutex, NULL, NULL);
	sif_after();
	return 0;
}

static int sif_unlock(pthread_mutex_t *mutex)
{
	sif_call("U", mutex, NULL, NULL);
	sif_after();
	return 0;
}

static void sif_canvas_insert_source(obs_canvas_t *canvas, obs_source_t *source)
{
	sif_call("N", canvas, source, NULL);
	sif_after();
}

static obs_weak_canvas_t *sif_get_weak_canvas(obs_canvas_t *canvas)
{
	sif_call("W", canvas, NULL, NULL);
	sif_after();
	/* As the real one: NULL for no canvas. */
	return canvas ? (obs_weak_canvas_t *)&sif_current->weak_sentinel : NULL;
}

static void sif_insert_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *first)
{
	sif_call("Hn", context, mutex, first);
	sif_after();
}

static void sif_insert_uuid(struct obs_context_data *context, pthread_mutex_t *mutex, void *first_uuid)
{
	sif_call("Hu", context, mutex, first_uuid);
	sif_after();
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock sif_lock
#define pthread_mutex_unlock sif_unlock
#define obs sif_obs
#define obs_canvas_insert_source sif_canvas_insert_source
#define obs_canvas_get_weak_canvas sif_get_weak_canvas
#define obs_context_data_insert_name sif_insert_name
#define obs_context_data_insert_uuid sif_insert_uuid
#define obs_source_create_internal_finalize oracle_obs_source_create_internal_finalize
#include "source-init-finalize.inc"
#undef obs_source_create_internal_finalize
#include "source_init_finalize_fields.inc"
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef obs
#undef obs_canvas_insert_source
#undef obs_canvas_get_weak_canvas
#undef obs_context_data_insert_name
#undef obs_context_data_insert_uuid
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* A pointer to one of the fixture's objects as a fixed number; anything
 * else unchanged. */
static void *sif_normalize(const struct sif_fixture *f, const void *pointer)
{
	const void *known[] = {
		&f->core.data.first_audio_source,
		&f->source,
		&f->head,
		&f->source.next_audio_source,
		&f->head.next_audio_source,
		&f->weak_sentinel,
		&f->canvas_sentinel,
	};
	for (size_t i = 0; i < sizeof(known) / sizeof(known[0]); i++) {
		if (pointer == known[i])
			return (void *)(uintptr_t)(0xa1 + i);
	}
	return (void *)(uintptr_t)pointer;
}

static void sif_normalize_source(const struct sif_fixture *f, struct obs_source *s)
{
	s->next_audio_source = sif_normalize(f, s->next_audio_source);
	s->prev_next_audio_source = sif_normalize(f, s->prev_next_audio_source);
	s->canvas = sif_normalize(f, s->canvas);
}

typedef void (*sif_finalize_fn)(struct obs_source *source, obs_canvas_t *canvas);

size_t oracle_sif_source_size(void);
size_t oracle_sif_source_size(void)
{
	return sizeof(struct obs_source);
}

size_t oracle_sif_data_size(void);
size_t oracle_sif_data_size(void)
{
	return sizeof(struct obs_core_data);
}

/* One obs_source_init_finalize() on a noise-filled real-layout source in a
 * noise-filled stand-in core; NULL runs the original C. The source has
 * `output_flags` and `private`; the list holds the old head when
 * `with_head` (else it is empty); the canvas is a sentinel when
 * `with_canvas` (else NULL). After the stand-in call `clobber_at` (from 0)
 * the flags become `clobber_flags`, the privacy `clobber_private` and the
 * list head the old head or NULL (`clobber_head`). Writes the log and the
 * normalized bytes of the source, the old head (both `source_size`, the
 * source's size) and the core data (`data_size`); false when a buffer
 * overflowed. */
bool oracle_sif_run(sif_finalize_fn fn, uint8_t noise, uint32_t output_flags, bool private, bool with_head,
		    bool with_canvas, long clobber_at, uint32_t clobber_flags, bool clobber_private, bool clobber_head,
		    char *log, size_t log_size, uint8_t *source_bytes, uint8_t *head_bytes, size_t source_size,
		    uint8_t *data_bytes, size_t data_size);
bool oracle_sif_run(sif_finalize_fn fn, uint8_t noise, uint32_t output_flags, bool private, bool with_head,
		    bool with_canvas, long clobber_at, uint32_t clobber_flags, bool clobber_private, bool clobber_head,
		    char *log, size_t log_size, uint8_t *source_bytes, uint8_t *head_bytes, size_t source_size,
		    uint8_t *data_bytes, size_t data_size)
{
	struct sif_fixture *f = malloc(sizeof(*f));
	if (!f || source_size != sizeof(f->source) || data_size != sizeof(f->core.data)) {
		free(f);
		return false;
	}
	memset(f, noise, sizeof(*f));
	f->source.info.output_flags = output_flags;
	f->source.context.private = private;
	/* The old head, linked as the C links one. */
	f->head.next_audio_source = NULL;
	f->head.prev_next_audio_source = &f->core.data.first_audio_source;
	f->core.data.first_audio_source = with_head ? &f->head : NULL;
	f->clobber_at = clobber_at;
	f->clobber_flags = clobber_flags;
	f->clobber_private = clobber_private;
	f->clobber_head = clobber_head;
	f->calls = 0;
	f->log[0] = '\0';
	f->log_len = 0;
	f->overflow = false;
	sif_current = f;
	sif_obs = &f->core;
	static const struct oracle_audio_list_hooks hooks = {sif_lock, sif_unlock};
	oracle_audio_list_set(&f->core, &hooks);

	obs_canvas_t *canvas = with_canvas ? (obs_canvas_t *)&f->canvas_sentinel : NULL;
	if (fn)
		fn(&f->source, canvas);
	else
		oracle_obs_source_create_internal_finalize(&f->source, canvas);

	sif_current = NULL;
	sif_obs = NULL;
	oracle_audio_list_set(NULL, NULL);
	sif_normalize_source(f, &f->source);
	sif_normalize_source(f, &f->head);
	f->core.data.first_audio_source = sif_normalize(f, f->core.data.first_audio_source);
	memcpy(source_bytes, &f->source, sizeof(f->source));
	memcpy(head_bytes, &f->head, sizeof(f->head));
	memcpy(data_bytes, &f->core.data, sizeof(f->core.data));

	bool ok = !f->overflow && f->log_len < log_size;
	if (ok)
		memcpy(log, f->log, f->log_len + 1);
	free(f);
	return ok;
}
