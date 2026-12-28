/* Tier 3: the unchanged extracted obs_source_init() and its
 * allocate_audio_output_buffer() and allocate_audio_mix_buffer() steps
 * (libobs/obs-source-init.c.h, through its wrapper
 * obs_source_create_internal_init()) over the real private layout, and the
 * production field adapters the Rust shim calls (obs-source-init-fields.c.h,
 * defined once, here).
 *
 * Both sides reach the same recording stand-ins for the mutex init value,
 * the plain and recursive mutex inits (a chosen one fails), bzalloc(),
 * obs_transition_init() (it can fail), obs_context_init_control() and
 * obs_data_create(), so the log of calls compares exactly. A stand-in call
 * can rewrite the source's info.output_flags, info.audio_mix and info.type,
 * which the C reads after the mutexes and between the buffers. A
 * successful mutex init writes a pattern naming the mutex and its kind
 * instead of a real mutex, so the bytes compare on every host. The source's
 * bytes come back with every pointer into an allocation written as the
 * allocation's number and the offset, and the private settings as a fixed
 * value. The real calls run through the real core in test_source_init_state. */
#define _NO_CRT_STDIO_INLINE
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define SIN_LOG 4096
#define SIN_ALLOCS 8

struct sin_fixture {
	struct obs_source source;
	char data_sentinel;
	int fail_mutex;
	bool fail_transition;
	long clobber_at;
	uint32_t clobber_flags;
	bool clobber_mix;
	int clobber_type;
	long calls;
	int mutex_inits;
	void *allocs[SIN_ALLOCS];
	size_t alloc_sizes[SIN_ALLOCS];
	size_t alloc_count;
	char log[SIN_LOG];
	size_t log_len;
	bool overflow;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct sin_fixture *sin_current;

static void sin_put(const char *text)
{
	struct sin_fixture *f = sin_current;
	size_t len = strlen(text);
	if (f->log_len + len >= SIN_LOG) {
		f->overflow = true;
		return;
	}
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void sin_put_size(size_t value)
{
	char digits[24];
	size_t i = sizeof(digits) - 1;
	digits[i] = '\0';
	do {
		digits[--i] = (char)('0' + value % 10);
		value /= 10;
	} while (value && i > 0);
	sin_put(digits + i);
}

/* The mutex's letter and number (the value of obs-source's Mutex), or '?'
 * and -1 for a pointer that is none of the source's. */
static int sin_mutex_index(const pthread_mutex_t *mutex)
{
	struct obs_source *s = &sin_current->source;
	const pthread_mutex_t *mutexes[] = {&s->filter_mutex,     &s->async_mutex,         &s->audio_mutex,
					    &s->audio_buf_mutex,  &s->audio_actions_mutex, &s->audio_cb_mutex,
					    &s->caption_cb_mutex, &s->media_actions_mutex, &s->settings_mutex};
	for (int i = 0; i < 9; i++) {
		if (mutex == mutexes[i])
			return i;
	}
	return -1;
}

static void sin_put_mutex(const pthread_mutex_t *mutex)
{
	static const char *const names[] = {"filter",   "async",      "audio",         "audio_buf", "audio_actions",
					    "audio_cb", "caption_cb", "media_actions", "settings"};
	int index = sin_mutex_index(mutex);
	sin_put(index < 0 ? "?" : names[index]);
}

static bool sin_audio_mix(void *data, uint64_t *ts_out, struct audio_output_data *audio_output, size_t channels,
			  size_t sample_rate)
{
	(void)data;
	(void)ts_out;
	(void)audio_output;
	(void)channels;
	(void)sample_rate;
	return false;
}

/* Counts the call and rewrites the info after the chosen one. */
static void sin_after(void)
{
	struct sin_fixture *f = sin_current;
	if (f->calls++ == f->clobber_at) {
		f->source.info.output_flags = f->clobber_flags;
		f->source.info.audio_mix = f->clobber_mix ? sin_audio_mix : NULL;
		f->source.info.type = (enum obs_source_type)f->clobber_type;
		sin_put("!;");
	}
}

static void sin_init_value(pthread_mutex_t *mutex)
{
	sin_put("V(");
	sin_put_mutex(mutex);
	sin_put(");");
	pthread_mutex_init_value(mutex);
	sin_after();
}

/* A mutex init: fails for the chosen call, else writes `pattern` plus the
 * mutex's number over it. */
static int sin_init(pthread_mutex_t *mutex, const char *kind, int pattern)
{
	struct sin_fixture *f = sin_current;
	bool fail = f->mutex_inits++ == f->fail_mutex;
	sin_put(kind);
	sin_put("(");
	sin_put_mutex(mutex);
	sin_put(fail ? ")=fail;" : ");");
	if (!fail)
		memset(mutex, pattern + sin_mutex_index(mutex), sizeof(*mutex));
	sin_after();
	return fail ? 22 : 0;
}

static int sin_mutex_init(pthread_mutex_t *mutex, const pthread_mutexattr_t *attr)
{
	return sin_init(mutex, attr ? "I+attr" : "I", 0x40);
}

static int sin_mutex_init_recursive(pthread_mutex_t *mutex)
{
	return sin_init(mutex, "R", 0x60);
}

static void *sin_bzalloc(size_t size)
{
	struct sin_fixture *f = sin_current;
	void *ptr = bzalloc(size);
	sin_put("Z(");
	sin_put_size(size);
	sin_put(");");
	if (f->alloc_count < SIN_ALLOCS) {
		f->allocs[f->alloc_count] = ptr;
		f->alloc_sizes[f->alloc_count] = size;
	} else {
		f->overflow = true;
	}
	f->alloc_count++;
	sin_after();
	return ptr;
}

static bool sin_transition_init(obs_source_t *transition)
{
	struct sin_fixture *f = sin_current;
	sin_put(transition == &f->source ? "T(S)" : "T(?)");
	sin_put(f->fail_transition ? "=fail;" : ";");
	sin_after();
	return !f->fail_transition;
}

static void sin_source_destroy(struct obs_source *source)
{
	(void)source;
}

static void sin_init_control(struct obs_context_data *context, void *object, obs_destroy_cb destroy)
{
	struct sin_fixture *f = sin_current;
	sin_put("C(");
	sin_put(context == &f->source.context ? "context" : "?");
	sin_put(object == &f->source ? ",S" : ",?");
	sin_put(destroy == (obs_destroy_cb)sin_source_destroy ? ",destroy);" : ",?);");
	sin_after();
}

static obs_data_t *sin_data_create(void)
{
	sin_put("P;");
	sin_after();
	return (obs_data_t *)&sin_current->data_sentinel;
}

#pragma push_macro("pthread_mutex_init")
#undef pthread_mutex_init
#define pthread_mutex_init sin_mutex_init
#define pthread_mutex_init_recursive sin_mutex_init_recursive
#define pthread_mutex_init_value sin_init_value
#define bzalloc sin_bzalloc
#define obs_transition_init sin_transition_init
#define obs_context_init_control sin_init_control
#define obs_source_destroy sin_source_destroy
#define obs_data_create sin_data_create
#define obs_source_create_internal_init oracle_obs_source_create_internal_init
#include "source-init.inc"
#undef obs_source_create_internal_init
#include "source_init_fields.inc"
#undef pthread_mutex_init
#undef pthread_mutex_init_recursive
#undef pthread_mutex_init_value
#undef bzalloc
#undef obs_transition_init
#undef obs_context_init_control
#undef obs_source_destroy
#undef obs_data_create
#pragma pop_macro("pthread_mutex_init")

/* A pointer into allocation k at byte offset n as (k + 1) << 28 | n;
 * anything else unchanged. */
static uintptr_t sin_normalize(const struct sin_fixture *f, const void *pointer)
{
	uintptr_t p = (uintptr_t)pointer;
	for (size_t k = 0; k < f->alloc_count && k < SIN_ALLOCS; k++) {
		uintptr_t base = (uintptr_t)f->allocs[k];
		if (p >= base && p <= base + f->alloc_sizes[k])
			return ((uintptr_t)(k + 1) << 28) | (p - base);
	}
	return p;
}

typedef bool (*sin_init_fn)(struct obs_source *source);

size_t oracle_sin_source_size(void);
size_t oracle_sin_source_size(void)
{
	return sizeof(struct obs_source);
}

/* One obs_source_init() on a noise-filled real-layout source; NULL runs the
 * original C. `fail_mutex` is the mutex init (from 0) that fails, or -1;
 * after the stand-in call `clobber_at` (from 0) the info becomes
 * `clobber_flags`, with or without a mix (`clobber_mix`), and `clobber_type`. Writes the
 * log, the normalized bytes of the source (`bytes_size` must be the
 * source's size) and the result as 0 or 1; false when a buffer
 * overflowed. */
bool oracle_sin_run(sin_init_fn fn, uint8_t noise, uint32_t output_flags, bool audio_mix, int type, int fail_mutex,
		    bool fail_transition, long clobber_at, uint32_t clobber_flags, bool clobber_mix, int clobber_type,
		    char *log, size_t log_size, uint8_t *bytes, size_t bytes_size, int *result);
bool oracle_sin_run(sin_init_fn fn, uint8_t noise, uint32_t output_flags, bool audio_mix, int type, int fail_mutex,
		    bool fail_transition, long clobber_at, uint32_t clobber_flags, bool clobber_mix, int clobber_type,
		    char *log, size_t log_size, uint8_t *bytes, size_t bytes_size, int *result)
{
	struct sin_fixture *f = malloc(sizeof(*f));
	if (!f || bytes_size != sizeof(f->source)) {
		free(f);
		return false;
	}
	memset(f, noise, sizeof(*f));
	f->source.info.output_flags = output_flags;
	f->source.info.audio_mix = audio_mix ? sin_audio_mix : NULL;
	f->source.info.type = (enum obs_source_type)type;
	f->fail_mutex = fail_mutex;
	f->fail_transition = fail_transition;
	f->clobber_at = clobber_at;
	f->clobber_flags = clobber_flags;
	f->clobber_mix = clobber_mix;
	f->clobber_type = clobber_type;
	f->calls = 0;
	f->mutex_inits = 0;
	f->alloc_count = 0;
	f->log[0] = '\0';
	f->log_len = 0;
	f->overflow = false;
	sin_current = f;

	bool out = fn ? fn(&f->source) : oracle_obs_source_create_internal_init(&f->source);

	sin_current = NULL;
	struct obs_source *s = &f->source;
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++)
			s->audio_output_buf[mix][ch] = (float *)sin_normalize(f, s->audio_output_buf[mix][ch]);
	}
	for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++)
		s->audio_mix_buf[ch] = (float *)sin_normalize(f, s->audio_mix_buf[ch]);
	if (s->private_settings == (obs_data_t *)&f->data_sentinel)
		s->private_settings = (obs_data_t *)(uintptr_t)0x5e;
	memcpy(bytes, s, sizeof(*s));

	bool ok = !f->overflow && f->log_len < log_size;
	if (ok)
		memcpy(log, f->log, f->log_len + 1);
	*result = out ? 1 : 0;
	for (size_t k = 0; k < f->alloc_count && k < SIN_ALLOCS; k++)
		bfree(f->allocs[k]);
	free(f);
	return ok;
}
