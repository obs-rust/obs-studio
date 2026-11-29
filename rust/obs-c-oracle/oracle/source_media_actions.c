/* Tier 3: the unchanged extracted process_media_actions() (#5902), compiled
 * as oracle_process_media_actions with the original C dispatch and signal
 * steps (oracle/source_media_admission.c), and the production adapters the
 * Rust shim goes through (obs-source-media-actions-fields.c.h, defined once,
 * here), over the real private layout with a real media_actions queue and a
 * real signal handler. Both sides' locks and unlocks and their
 * obs_source_dosignal() go through the same stand-ins; every callback and
 * every emitted signal is recorded
 * with what it was given. No intentional differences or excluded inputs. */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#define process_media_actions oracle_process_media_actions
#define obs_source_media_dispatch oracle_obs_source_media_dispatch
#define obs_source_media_signal_reads_pause oracle_obs_source_media_signal_reads_pause
#define obs_source_media_signal oracle_obs_source_media_signal
#include "libobs/build/libobs.pch.h"

#define MEDIA_ACTIONS_MAX 16
/* Two words per event. */
#define MEDIA_ACTIONS_EVENTS 160

struct media_actions_fixture {
	struct obs_source source;
	struct obs_source before;
	int token;
	size_t events;
	uint64_t trace[2 * MEDIA_ACTIONS_EVENTS];
	/* What the restart callback (react 1) or the media_restart signal
	 * (react 2) queues, once. */
	unsigned react;
	int react_type;
	int64_t react_value;
};

static _Thread_local struct media_actions_fixture *media_actions_current;

static void media_actions_record(uint64_t kind, uint64_t value)
{
	struct media_actions_fixture *f = media_actions_current;
	if (!f)
		return;
	if (f->events < MEDIA_ACTIONS_EVENTS) {
		f->trace[2 * f->events] = kind;
		f->trace[2 * f->events + 1] = value;
	}
	f->events++;
}

/* Lock and unlock: kind 1 or 2, 0x20 when it is the source's queue mutex;
 * the queue length at the time. */
static int media_actions_lock(pthread_mutex_t *mutex)
{
	struct media_actions_fixture *f = media_actions_current;
	if (f)
		media_actions_record(1 | (mutex == &f->source.media_actions_mutex ? 0x20u : 0u),
				     f->source.media_actions.num);
	return pthread_mutex_lock(mutex);
}

static int media_actions_unlock(pthread_mutex_t *mutex)
{
	struct media_actions_fixture *f = media_actions_current;
	if (f)
		media_actions_record(2 | (mutex == &f->source.media_actions_mutex ? 0x20u : 0u),
				     f->source.media_actions.num);
	return pthread_mutex_unlock(mutex);
}

/* obs_source_dosignal() (obs-internal.h) with the same fixed calldata and
 * the same dispatch on the source's own handler. The core's global handler
 * (obs->signals) cannot be linked here; both sides pass NULL for it, and a
 * non-NULL name is recorded (kind 0x200) so a difference would show. */
static void media_actions_dosignal(struct obs_source *source, const char *signal_obs, const char *signal_source)
{
	struct calldata data;
	uint8_t stack[128];

	calldata_init_fixed(&data, stack, sizeof(stack));
	calldata_set_ptr(&data, "source", source);
	if (signal_obs)
		media_actions_record(0x200, 0);
	if (signal_source)
		signal_handler_signal(source->context.signals, signal_source, &data);
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock media_actions_lock
#define pthread_mutex_unlock media_actions_unlock
#define obs_source_dosignal media_actions_dosignal
#include "source-media-actions.inc"
#undef process_media_actions
#include "source_media_actions_fields.inc"
#undef obs_source_dosignal
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

static void media_actions_push(struct media_actions_fixture *f, int type, int64_t value)
{
	struct media_action action;
	memset(&action, 0, sizeof(action));
	action.type = (enum media_action_type)type;
	if (type == MEDIA_ACTION_PLAY_PAUSE)
		action.pause = (value & 1) != 0;
	else
		action.ms = value;
	media_actions_lock(&f->source.media_actions_mutex);
	da_push_back(f->source.media_actions, &action);
	media_actions_unlock(&f->source.media_actions_mutex);
}

static struct media_actions_fixture *media_actions_of(void *data)
{
	return (struct media_actions_fixture *)((char *)data - offsetof(struct media_actions_fixture, token));
}

/* Callbacks: kind 0x40 + the call (0 play/pause ... 5 set-time), 0x100 when
 * context.data was the fixture's token; the pause or the ms. */
static void media_actions_callback(void *data, uint64_t call, uint64_t value)
{
	struct media_actions_fixture *f = media_actions_of(data);
	media_actions_record(0x40 | call | (data == &f->token ? 0x100u : 0u), value);
}
static void media_actions_play_pause_cb(void *data, bool pause)
{
	media_actions_callback(data, 0, pause);
}
static void media_actions_restart_cb(void *data)
{
	media_actions_callback(data, 1, 0);
	struct media_actions_fixture *f = media_actions_of(data);
	if (f->react == 1) {
		f->react = 0;
		media_actions_push(f, f->react_type, f->react_value);
	}
}
static void media_actions_stop_cb(void *data)
{
	media_actions_callback(data, 2, 0);
}
static void media_actions_next_cb(void *data)
{
	media_actions_callback(data, 3, 0);
}
static void media_actions_previous_cb(void *data)
{
	media_actions_callback(data, 4, 0);
}
static void media_actions_set_time_cb(void *data, int64_t ms)
{
	media_actions_callback(data, 5, (uint64_t)ms);
}

static const char *const media_actions_signals[] = {"media_play", "media_pause",    "media_restart", "media_stopped",
						    "media_next", "media_previous", "media_started", "media_ended"};
#define MEDIA_ACTIONS_SIGNALS (sizeof(media_actions_signals) / sizeof(media_actions_signals[0]))

/* Signals: kind 0x80, 0x100 when the calldata is the fixed 128-byte stack
 * holding only "source", the fixture's source; the signal's index. */
static void media_actions_on_signal(void *param, const char *signal, calldata_t *data)
{
	struct media_actions_fixture *f = param;
	uint64_t index = MEDIA_ACTIONS_SIGNALS;
	for (size_t i = 0; i < MEDIA_ACTIONS_SIGNALS; i++)
		if (strcmp(signal, media_actions_signals[i]) == 0)
			index = i;
	void *source = NULL;
	const bool shape = data->fixed && data->capacity == 128 &&
			   data->size == 3 * sizeof(size_t) + sizeof("source") + sizeof(void *) &&
			   calldata_get_ptr(data, "source", &source) && source == &f->source;
	media_actions_record(0x80 | (shape ? 0x100u : 0u), index);
	if (index == 2 && f->react == 2) {
		f->react = 0;
		media_actions_push(f, f->react_type, f->react_value);
	}
}

typedef void (*media_actions_fn)(obs_source_t *);

/* One run of `fn` on a fixture filled with `noise`, its queue holding
 * types[i] with values[i] (pause = values[i] & 1 for a play/pause, ms
 * otherwise). Writes the event count, the trace, the queue left behind
 * (type and value per entry) and whether any other byte changed. */
struct media_actions_result {
	size_t events;
	uint64_t trace[2 * MEDIA_ACTIONS_EVENTS];
	size_t left;
	int64_t queue[2 * (MEDIA_ACTIONS_MAX + 1)];
	bool others;
};

static bool media_actions_run(media_actions_fn fn, uint8_t noise, const int32_t *types, const int64_t *values,
			      size_t count, unsigned react, int32_t react_type, int64_t react_value,
			      struct media_actions_result *r)
{
	struct media_actions_fixture *f = malloc(sizeof(*f));
	if (!f)
		return false;
	memset(f, noise, sizeof(*f));
	f->events = 0;
	f->react = react;
	f->react_type = react_type;
	f->react_value = react_value;
	struct obs_source *s = &f->source;
	s->context.data = &f->token;
	s->info.media_play_pause = media_actions_play_pause_cb;
	s->info.media_restart = media_actions_restart_cb;
	s->info.media_stop = media_actions_stop_cb;
	s->info.media_next = media_actions_next_cb;
	s->info.media_previous = media_actions_previous_cb;
	s->info.media_set_time = media_actions_set_time_cb;
	da_init(s->media_actions);
	if (pthread_mutex_init(&s->media_actions_mutex, NULL) != 0) {
		free(f);
		return false;
	}
	s->context.signals = signal_handler_create();
	bool ok = s->context.signals != NULL;
	for (size_t i = 0; ok && i < MEDIA_ACTIONS_SIGNALS; i++) {
		char decl[64];
		snprintf(decl, sizeof(decl), "void %s(ptr source)", media_actions_signals[i]);
		ok = signal_handler_add(s->context.signals, decl);
	}
	if (ok)
		signal_handler_connect_global(s->context.signals, media_actions_on_signal, f);
	for (size_t i = 0; ok && i < count; i++)
		media_actions_push(f, types[i], values[i]);
	memcpy(&f->before, s, sizeof(*s));
	f->events = 0;
	memset(f->trace, 0, sizeof(f->trace));
	if (ok) {
		media_actions_current = f;
		fn(s);
		media_actions_current = NULL;
	}
	r->events = f->events;
	memcpy(r->trace, f->trace, sizeof(r->trace));
	r->left = s->media_actions.num;
	memset(r->queue, 0, sizeof(r->queue));
	for (size_t i = 0; i < s->media_actions.num && i <= MEDIA_ACTIONS_MAX; i++) {
		const struct media_action *a = &s->media_actions.array[i];
		r->queue[2 * i] = a->type;
		r->queue[2 * i + 1] = a->type == MEDIA_ACTION_PLAY_PAUSE ? (int64_t)a->pause : a->ms;
	}
	/* Only the queue and its mutex may change. */
	memcpy(&f->before.media_actions, &s->media_actions, sizeof(s->media_actions));
	memcpy(&f->before.media_actions_mutex, &s->media_actions_mutex, sizeof(s->media_actions_mutex));
	r->others = memcmp(&f->before, s, sizeof(*s)) == 0;
	if (s->context.signals)
		signal_handler_destroy(s->context.signals);
	da_free(s->media_actions);
	pthread_mutex_destroy(&s->media_actions_mutex);
	free(f);
	return ok;
}

/* Runs the original and `rust` on the same input. True when both built,
 * changed no other byte, and gave the same events, in order, and the same
 * queue left behind. *events and *left get the original's counts. */
bool oracle_source_media_actions_compare(media_actions_fn rust, uint8_t noise, const int32_t *types,
					 const int64_t *values, size_t count, unsigned react, int32_t react_type,
					 int64_t react_value, size_t *events, size_t *left);
bool oracle_source_media_actions_compare(media_actions_fn rust, uint8_t noise, const int32_t *types,
					 const int64_t *values, size_t count, unsigned react, int32_t react_type,
					 int64_t react_value, size_t *events, size_t *left)
{
	if (count > MEDIA_ACTIONS_MAX)
		return false;
	struct media_actions_result *c = calloc(2, sizeof(*c));
	if (!c)
		return false;
	struct media_actions_result *r = &c[1];
	bool ok = media_actions_run(oracle_process_media_actions, noise, types, values, count, react, react_type,
				    react_value, c) &&
		  media_actions_run(rust, noise, types, values, count, react, react_type, react_value, r);
	ok = ok && c->others && r->others && c->events <= MEDIA_ACTIONS_EVENTS && c->events == r->events &&
	     memcmp(c->trace, r->trace, sizeof(c->trace)) == 0 && c->left == r->left &&
	     memcmp(c->queue, r->queue, sizeof(c->queue)) == 0;
	*events = c->events;
	*left = c->left;
	free(c);
	return ok;
}
