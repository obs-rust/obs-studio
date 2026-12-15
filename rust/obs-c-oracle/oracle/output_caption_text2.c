/* Tier 3 (#6910): the unchanged obs_output_output_caption_text2() of
 * libobs/obs-output-caption-text2.c.h, renamed
 * oracle_obs_output_output_caption_text2(), against the Rust body
 * (obs_output::ffi::output_caption_text2).
 *
 * Both run over the same real-layout struct obs_output with real caption
 * tracks (real mutexes, real bzalloc'd nodes, some queued before the call)
 * and the real page cutter (obs_output_caption_text_page(), Rust, as in
 * hybrid libobs). The Rust body reaches them through the production adapter
 * (libobs/obs-output-caption-text2-fields.c.h, compiled here under its own
 * names, the one definition of each adapter in the oracle library).
 * Recording stand-ins take the place of obs_object_valid() (the NULL check
 * obs_output_valid() expands to), active(), blog(), the track mutexes and
 * bzalloc(), in the adapter and the original alike; each logs what it got.
 * Each run gives that log and a dump of every queue, head to tail, with a
 * check that the tail is the last node. Planted mutants of the original run
 * through the same fixture.
 *
 * _NO_CRT_STDIO_INLINE: nothing here formats, so the MSVC UCRT's inline
 * stdio stays declarations only and a COFF link never pulls this member
 * into an unrelated test. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define CT2_TLS __declspec(thread)
#else
#define CT2_TLS _Thread_local
#endif

#define CT2_LOG_MAX 256
#define CT2_TRACKS MAX_OUTPUT_VIDEO_ENCODERS

enum ct2_op {
	CT2_VALID = 1,
	CT2_ACTIVE,
	CT2_BLOG,
	CT2_LOCK,
	CT2_UNLOCK,
	CT2_ALLOC,
};

/* One call as the Rust test scripts it. The text itself is passed apart. */
struct ct2_input {
	double duration;
	uint16_t mask;
	uint8_t output;
	uint8_t active;
	uint8_t text_null;
	uint8_t seeded;
	uint8_t pad[2];
};

/* One logged step. `ok` is 1 when the step got the call's own records (the
 * output, the caller's text pointer, the exact diagnostic, a track of this
 * output); `arg` the track index or the allocation size. */
struct ct2_entry {
	uint32_t op;
	uint32_t ok;
	uint64_t arg;
};

struct ct2_run {
	uint32_t log_count;
	uint32_t pad;
	struct ct2_entry log[CT2_LOG_MAX];
};

struct ct2_fixture {
	struct obs_output output;
	struct caption_track_data tracks[CT2_TRACKS];
	const struct ct2_input *cfg;
	const char *text;
	struct ct2_run *run;
};
static CT2_TLS struct ct2_fixture *current;

static void ct2_record(uint32_t op, bool ok, uint64_t arg)
{
	struct ct2_run *run = current->run;
	if (run->log_count < CT2_LOG_MAX) {
		struct ct2_entry *e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1 : 0;
		e->arg = arg;
	}
	run->log_count++;
}

static uint64_t ct2_track_index(const pthread_mutex_t *mutex)
{
	for (size_t i = 0; i < CT2_TRACKS; i++)
		if (mutex == &current->tracks[i].caption_mutex)
			return i;
	return UINT64_MAX;
}

/* The stand-ins, defined before the macros below take their names. */
static bool ct2_object_valid(const void *obj, const char *f, const char *t)
{
	if (current) {
		bool ok = obj == (current->cfg->output ? &current->output : NULL) &&
			  strcmp(f, "obs_output_output_caption_text2") == 0 && strcmp(t, "output") == 0;
		ct2_record(CT2_VALID, ok, obj != NULL);
	}
	return obj != NULL;
}

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 3)))
#endif
static void ct2_blog(int level, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	const char *text = va_arg(args, const char *);
	va_end(args);
	bool ok = level == LOG_DEBUG && strcmp(format, "Caption text: %s") == 0 && text == current->text;
	ct2_record(CT2_BLOG, ok, 0);
}

static int ct2_lock(pthread_mutex_t *mutex)
{
	uint64_t idx = ct2_track_index(mutex);
	ct2_record(CT2_LOCK, idx != UINT64_MAX, idx);
	return pthread_mutex_lock(mutex);
}

static int ct2_unlock(pthread_mutex_t *mutex)
{
	uint64_t idx = ct2_track_index(mutex);
	ct2_record(CT2_UNLOCK, idx != UINT64_MAX, idx);
	return pthread_mutex_unlock(mutex);
}

/* The fixture's own unlock, under whatever name the build gives the real
 * one (windows-gnu renames the pthread calls on the command line). */
static int ct2_real_unlock(pthread_mutex_t *mutex)
{
	return pthread_mutex_unlock(mutex);
}

static void *ct2_bzalloc(size_t size)
{
	ct2_record(CT2_ALLOC, true, size);
	return bzalloc(size);
}

/* active() of obs-output.c.h, which the adapter and the original declare
 * and call. */
static inline bool active(const struct obs_output *output)
{
	ct2_record(CT2_ACTIVE, output == &current->output, 0);
	return os_atomic_load_bool(&output->active);
}

#define obs_object_valid ct2_object_valid
#define blog ct2_blog
#undef pthread_mutex_lock
#define pthread_mutex_lock ct2_lock
#undef pthread_mutex_unlock
#define pthread_mutex_unlock ct2_unlock
#define bzalloc ct2_bzalloc

/* The production adapter the Rust body calls, under its real names. */
#include "libobs/obs-output-caption-text2-fields.c.h"

/* The original. */
#define obs_output_output_caption_text2 oracle_obs_output_output_caption_text2
void oracle_obs_output_output_caption_text2(obs_output_t *output, const char *text, double display_duration);
#include "libobs/obs-output-caption-text2.c.h"
#undef obs_output_output_caption_text2

/* Planted mutants of the original, each one change. */
struct ct2_shape {
	bool queue_every_empty; /* drop `|| !queued`: every empty page */
	bool first_page_only;   /* stop after the first page */
	bool shared_cursor;     /* cut once, not from the start per track */
	bool fixed_duration;    /* 2.0 instead of the caller's */
	bool no_lock;           /* append without the mutex */
	bool tail_as_head;      /* treat a set tail as the head test */
	bool first_track_only;  /* stop after the first set track */
	bool log_before_active; /* log before the active check */
	bool prepend;           /* new node becomes the head */
};

static CT2_TLS const struct ct2_shape *current_shape;

static void ct2_mutant(obs_output_t *output, const char *text, double display_duration)
{
	const struct ct2_shape *m = current_shape;

	if (!obs_output_valid(output, "obs_output_output_caption_text2"))
		return;
	if (m->log_before_active)
		blog(LOG_DEBUG, "Caption text: %s", text);
	if (!active(output))
		return;
	if (!m->log_before_active)
		blog(LOG_DEBUG, "Caption text: %s", text);

	const char *shared = text;
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		struct caption_track_data *ctrack = output->caption_tracks[i];
		const char *cursor = m->shared_cursor ? shared : text;
		bool queued = false;

		if (!ctrack)
			continue;
		if (!m->no_lock)
			pthread_mutex_lock(&ctrack->caption_mutex);

		do {
			char page[CAPTION_PAGE_BYTES + 1];
			size_t bytes = obs_output_caption_text_page(&cursor, page);

			if (bytes || !queued || m->queue_every_empty) {
				struct caption_text *next = bzalloc(sizeof(*next) + bytes + 1);
				memcpy(next->text, page, bytes);
				next->display_duration = m->fixed_duration ? 2.0 : display_duration;
				if (m->prepend) {
					next->next = ctrack->caption_head;
					ctrack->caption_head = next;
					if (!ctrack->caption_tail)
						ctrack->caption_tail = next;
				} else {
					bool empty = m->tail_as_head
							     ? !ctrack->caption_tail || !ctrack->caption_head->next
							     : !ctrack->caption_head;
					if (empty)
						ctrack->caption_head = next;
					else
						ctrack->caption_tail->next = next;
					ctrack->caption_tail = next;
				}
				queued = true;
			}
		} while (*cursor && !m->first_page_only);

		shared = cursor;
		if (!m->no_lock)
			pthread_mutex_unlock(&ctrack->caption_mutex);
		if (m->first_track_only)
			break;
	}
}

#undef obs_object_valid
#undef blog
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef bzalloc

static const struct ct2_shape shapes[] = {
	{.queue_every_empty = true}, {.first_page_only = true},   {.shared_cursor = true},
	{.fixed_duration = true},    {.no_lock = true},           {.tail_as_head = true},
	{.first_track_only = true},  {.log_before_active = true}, {.prepend = true},
};

#define CT2_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*ct2_fn)(obs_output_t *output, const char *text, double display_duration);

static void ct2_put(uint8_t *dump, size_t cap, size_t *len, const void *src, size_t n)
{
	if (*len <= cap && n <= cap - *len)
		memcpy(dump + *len, src, n);
	*len += n;
}

static void ct2_run(ct2_fn fn, const struct ct2_input *cfg, const char *text, struct ct2_run *run, uint8_t *dump,
		    size_t cap, size_t *dump_len)
{
	struct ct2_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->cfg = cfg;
	f->text = cfg->text_null ? NULL : text;
	f->run = run;
	f->output.context.name = "caption output";
	os_atomic_set_bool(&f->output.active, cfg->active != 0);
	for (size_t i = 0; i < CT2_TRACKS; i++) {
		if (!(cfg->mask & (1u << i)))
			continue;
		struct caption_track_data *t = &f->tracks[i];
		if (pthread_mutex_init(&t->caption_mutex, NULL) != 0)
			abort();
		for (uint8_t k = 0; k < cfg->seeded; k++) {
			struct caption_text *n = bzalloc(sizeof(*n) + 8);
			n->text[0] = (char)('a' + k);
			n->display_duration = 1.0;
			if (t->caption_tail)
				t->caption_tail->next = n;
			else
				t->caption_head = n;
			t->caption_tail = n;
		}
		f->output.caption_tracks[i] = t;
	}

	current = f;
	fn(cfg->output ? &f->output : NULL, f->text, cfg->duration);
	current = NULL;

	*dump_len = 0;
	for (size_t i = 0; i < CT2_TRACKS; i++) {
		struct caption_track_data *t = f->output.caption_tracks[i];
		uint32_t marker = t ? 1 : 0;
		ct2_put(dump, cap, dump_len, &marker, sizeof(marker));
		if (!t)
			continue;
		struct caption_text *last = NULL;
		for (struct caption_text *n = t->caption_head; n; n = n->next) {
			uint32_t bytes = (uint32_t)strlen(n->text);
			ct2_put(dump, cap, dump_len, &n->display_duration, sizeof(n->display_duration));
			ct2_put(dump, cap, dump_len, &bytes, sizeof(bytes));
			ct2_put(dump, cap, dump_len, n->text, bytes);
			last = n;
		}
		uint32_t tail_ok = t->caption_tail == last ? 1 : 0;
		/* The mutex is free again: a trylock succeeds. */
		uint32_t unlocked = pthread_mutex_trylock(&t->caption_mutex) == 0 ? 1 : 0;
		if (unlocked)
			ct2_real_unlock(&t->caption_mutex);
		ct2_put(dump, cap, dump_len, &tail_ok, sizeof(tail_ok));
		ct2_put(dump, cap, dump_len, &unlocked, sizeof(unlocked));

		struct caption_text *n = t->caption_head;
		while (n) {
			struct caption_text *next = n->next;
			bfree(n);
			n = next;
		}
		pthread_mutex_destroy(&t->caption_mutex);
	}

	free(f);
}

void oracle_output_caption_text2_layout(size_t *out);
void oracle_output_caption_text2_run(ct2_fn fn, const struct ct2_input *cfg, const char *text, struct ct2_run *run,
				     uint8_t *dump, size_t cap, size_t *dump_len);
unsigned oracle_output_caption_text2_mutants(void);
void oracle_output_caption_text2_mutant_run(unsigned index, const struct ct2_input *cfg, const char *text,
					    struct ct2_run *run, uint8_t *dump, size_t cap, size_t *dump_len);

/* The sizes the Rust mirrors. */
void oracle_output_caption_text2_layout(size_t *out)
{
	out[0] = sizeof(struct ct2_input);
	out[1] = sizeof(struct ct2_run);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_caption_text2_run(ct2_fn fn, const struct ct2_input *cfg, const char *text, struct ct2_run *run,
				     uint8_t *dump, size_t cap, size_t *dump_len)
{
	ct2_run(fn ? fn : oracle_obs_output_output_caption_text2, cfg, text, run, dump, cap, dump_len);
}

unsigned oracle_output_caption_text2_mutants(void)
{
	return (unsigned)CT2_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_caption_text2_mutant_run(unsigned index, const struct ct2_input *cfg, const char *text,
					    struct ct2_run *run, uint8_t *dump, size_t cap, size_t *dump_len)
{
	if (index >= CT2_MUTANTS)
		abort();
	current_shape = &shapes[index];
	ct2_run(ct2_mutant, cfg, text, run, dump, cap, dump_len);
	current_shape = NULL;
}
