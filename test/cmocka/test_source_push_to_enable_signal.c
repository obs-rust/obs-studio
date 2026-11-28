/* Characterize obs_source_push_to_enable_signal_changed() (#5899), the signal
 * step of the push-to-mute and push-to-talk enable setters, through the real
 * libobs (hybrid and the C reference): obs_source_enable_push_to_mute() and
 * obs_source_enable_push_to_talk() reach it on every change.
 *
 * - One emission per change, of push_to_mute_changed or push_to_talk_changed
 *   only (a global callback sees every signal of the handler), none when the
 *   value does not change.
 * - The calldata is a fixed 128-byte stack holding exactly "source" (a
 *   pointer, the source) and then "enabled" (a bool, the new value), in that
 *   order and nothing else.
 * - It runs synchronously on the caller's thread, with audio_mutex held and
 *   the new value already stored.
 *
 * Needs no OBS startup: the source is a zeroed private struct with its own
 * signal handler and audio mutex, as in test_source_push_to_enable. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include "obs-internal.h"

#define MAX_SEEN 8

struct seen {
	char signal[32];
	void *source;
	bool enabled;
	bool fixed;
	size_t capacity;
	size_t size;
	size_t params;
	char names[2][16];
	size_t sizes[2];
	bool mutex_held;
	bool same_thread;
	bool stored;
};

struct observer {
	obs_source_t *source;
	pthread_t caller;
	size_t global_count;
	size_t count;
	struct seen seen[MAX_SEEN];
};

static size_t read_size(const uint8_t *at)
{
	size_t value;
	memcpy(&value, at, sizeof(value));
	return value;
}

/* Walks the calldata stack: [name size][name][data size][data]..., ending
 * with a zero name size. */
static void read_params(struct seen *s, const calldata_t *data)
{
	size_t offset = 0;
	s->params = 0;
	for (;;) {
		assert_true(offset + sizeof(size_t) <= data->size);
		size_t name_size = read_size(data->stack + offset);
		offset += sizeof(size_t);
		if (!name_size)
			break;
		const char *name = (const char *)data->stack + offset;
		offset += name_size;
		size_t value_size = read_size(data->stack + offset);
		offset += sizeof(size_t) + value_size;
		if (s->params < 2) {
			snprintf(s->names[s->params], sizeof(s->names[0]), "%s", name);
			s->sizes[s->params] = value_size;
		}
		s->params++;
	}
	assert_int_equal(offset, data->size);
}

static void record(struct observer *o, const char *signal, calldata_t *data)
{
	assert_true(o->count < MAX_SEEN);
	struct seen *s = &o->seen[o->count++];
	snprintf(s->signal, sizeof(s->signal), "%s", signal);
	s->source = calldata_ptr(data, "source");
	s->enabled = calldata_bool(data, "enabled");
	s->fixed = data->fixed;
	s->capacity = data->capacity;
	s->size = data->size;
	read_params(s, data);
	/* audio_mutex is a plain mutex here: a trylock while it is held fails */
	int locked = pthread_mutex_trylock(&o->source->audio_mutex);
	if (locked == 0)
		pthread_mutex_unlock(&o->source->audio_mutex);
	s->mutex_held = locked != 0;
	s->same_thread = pthread_equal(pthread_self(), o->caller) != 0;
	bool talk = strcmp(signal, "push_to_talk_changed") == 0;
	s->stored = (talk ? o->source->push_to_talk_enabled : o->source->push_to_mute_enabled) == s->enabled;
}

static void on_mute(void *param, calldata_t *data)
{
	record(param, "push_to_mute_changed", data);
}

static void on_talk(void *param, calldata_t *data)
{
	record(param, "push_to_talk_changed", data);
}

static void on_any(void *param, const char *signal, calldata_t *data)
{
	(void)data;
	struct observer *o = param;
	o->global_count++;
	/* every signal of the handler: only the two setter signals are emitted */
	assert_true(strcmp(signal, "push_to_mute_changed") == 0 || strcmp(signal, "push_to_talk_changed") == 0);
}

static void check_seen(const struct seen *s, obs_source_t *source, const char *signal, bool enabled)
{
	assert_string_equal(s->signal, signal);
	assert_ptr_equal(s->source, source);
	assert_int_equal(s->enabled, enabled);
	assert_true(s->fixed);
	assert_int_equal(s->capacity, 128);
	assert_int_equal(s->params, 2);
	assert_string_equal(s->names[0], "source");
	assert_int_equal(s->sizes[0], sizeof(void *));
	assert_string_equal(s->names[1], "enabled");
	assert_int_equal(s->sizes[1], sizeof(bool));
	assert_int_equal(s->size,
			 5 * sizeof(size_t) + sizeof("source") + sizeof(void *) + sizeof("enabled") + sizeof(bool));
	assert_true(s->mutex_held);
	assert_true(s->same_thread);
	assert_true(s->stored);
}

struct fixture {
	struct obs_source source;
	struct observer observer;
};

static struct fixture *fixture_new(void)
{
	struct fixture *f = bzalloc(sizeof(*f));
	assert_int_equal(pthread_mutex_init(&f->source.audio_mutex, NULL), 0);
	f->source.context.signals = signal_handler_create();
	assert_non_null(f->source.context.signals);
	assert_true(
		signal_handler_add(f->source.context.signals, "void push_to_mute_changed(ptr source, bool enabled)"));
	assert_true(
		signal_handler_add(f->source.context.signals, "void push_to_talk_changed(ptr source, bool enabled)"));
	f->observer.source = &f->source;
	f->observer.caller = pthread_self();
	signal_handler_connect(f->source.context.signals, "push_to_mute_changed", on_mute, &f->observer);
	signal_handler_connect(f->source.context.signals, "push_to_talk_changed", on_talk, &f->observer);
	signal_handler_connect_global(f->source.context.signals, on_any, &f->observer);
	return f;
}

static void fixture_free(struct fixture *f)
{
	signal_handler_destroy(f->source.context.signals);
	assert_int_equal(pthread_mutex_destroy(&f->source.audio_mutex), 0);
	bfree(f);
}

/* Each setter emits its own signal once per change, with the source and the
 * new value in a fixed calldata, under audio_mutex on the caller's thread. */
static void signal_per_change(void **state)
{
	(void)state;
	struct fixture *f = fixture_new();
	struct observer *o = &f->observer;
	obs_source_t *source = &f->source;

	obs_source_enable_push_to_mute(source, true);
	assert_int_equal(o->count, 1);
	check_seen(&o->seen[0], source, "push_to_mute_changed", true);

	obs_source_enable_push_to_talk(source, true);
	assert_int_equal(o->count, 2);
	check_seen(&o->seen[1], source, "push_to_talk_changed", true);

	/* no change, no signal */
	obs_source_enable_push_to_mute(source, true);
	obs_source_enable_push_to_talk(source, true);
	assert_int_equal(o->count, 2);

	obs_source_enable_push_to_talk(source, false);
	assert_int_equal(o->count, 3);
	check_seen(&o->seen[2], source, "push_to_talk_changed", false);

	obs_source_enable_push_to_mute(source, false);
	assert_int_equal(o->count, 4);
	check_seen(&o->seen[3], source, "push_to_mute_changed", false);

	obs_source_enable_push_to_mute(source, false);
	obs_source_enable_push_to_talk(source, false);
	assert_int_equal(o->count, 4);

	/* the global callback saw exactly the emitted signals */
	assert_int_equal(o->global_count, 4);
	fixture_free(f);
}

/* Two sources keep their own handlers: a change on one signals only it. */
static void signal_on_own_source(void **state)
{
	(void)state;
	struct fixture *a = fixture_new();
	struct fixture *b = fixture_new();

	obs_source_enable_push_to_talk(&b->source, true);
	assert_int_equal(a->observer.count, 0);
	assert_int_equal(b->observer.count, 1);
	check_seen(&b->observer.seen[0], &b->source, "push_to_talk_changed", true);

	obs_source_enable_push_to_mute(&a->source, true);
	assert_int_equal(a->observer.count, 1);
	assert_int_equal(b->observer.count, 1);
	check_seen(&a->observer.seen[0], &a->source, "push_to_mute_changed", true);

	assert_int_equal(a->observer.global_count, 1);
	assert_int_equal(b->observer.global_count, 1);
	fixture_free(a);
	fixture_free(b);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(signal_per_change),
		cmocka_unit_test(signal_on_own_source),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
