/* An audio capture callback that adds or removes capture callbacks of the
 * source it is called for (#7708), through the real libobs.
 *
 * audio_cb_mutex is not recursive and is held for every call, so in the
 * original C such a callback waits for itself for ever. In the hybrid:
 *
 * - A callback can remove itself, one whose turn is still to come (it is not
 *   called any more) and one that was called already. Every other callback is
 *   called once.
 * - A callback added during a packet is called from the next packet on.
 * - A removal on another thread still waits until the running callback is
 *   done: its owner frees what the callback uses right after it.
 *
 * The source is public and removed, so it never joins the mix, and its format
 * is the output format, so no resampler runs.
 *
 * The C reference keeps the deadlock, so the cases are skipped there. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define SOURCE_ID "test_source_capture_callback_reentry_source"
#define RATE 48000
#define FRAMES 64
#define SEC 1000000000ULL
#define MAX_CALLS 32
/* longer than any case, so only a callback that waits for itself gets there */
#define DEADLOCK_SECONDS 20

static bool obs_up;

static const char *source_name(void *unused)
{
	(void)unused;
	return "capture callback reentry";
}

static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void source_destroy(void *data)
{
	(void)data;
}

static struct obs_source_info source_info = {
	.id = SOURCE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = source_name,
	.create = source_create,
	.destroy = source_destroy,
};

/* ------------------------------------------------------------------------ */

/* A callback, and what it does to the list when it is called. */
struct entry {
	char tag;
	struct entry *remove[3];
	struct entry *add;
};

static char calls[MAX_CALLS + 1];
static size_t num_calls;

static void on_audio(void *param, obs_source_t *source, const struct audio_data *audio, bool muted)
{
	struct entry *entry = param;
	(void)audio;
	(void)muted;

	if (num_calls < MAX_CALLS)
		calls[num_calls++] = entry->tag;
	for (size_t i = 0; i < 3; i++) {
		if (entry->remove[i])
			obs_source_remove_audio_capture_callback(source, on_audio, entry->remove[i]);
	}
	if (entry->add)
		obs_source_add_audio_capture_callback(source, on_audio, entry->add);
}

static float samples[FRAMES];

static void send_packet(obs_source_t *source)
{
	static uint64_t timestamp;
	timestamp += SEC;
	struct obs_source_audio audio = {
		.data = {(uint8_t *)samples, (uint8_t *)samples},
		.frames = FRAMES,
		.speakers = SPEAKERS_STEREO,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.samples_per_sec = RATE,
		.timestamp = timestamp,
	};
	obs_source_output_audio(source, &audio);
}

/* The tags called for one packet, in order. */
static const char *packet(obs_source_t *source)
{
	memset(calls, 0, sizeof(calls));
	num_calls = 0;
	send_packet(source);
	return calls;
}

/* A source with the callbacks a, b, c and d, called as "dcba". */
static struct entry a, b, c, d, e;

static obs_source_t *new_source(void)
{
	a = (struct entry){.tag = 'a'};
	b = (struct entry){.tag = 'b'};
	c = (struct entry){.tag = 'c'};
	d = (struct entry){.tag = 'd'};
	e = (struct entry){.tag = 'e'};

	obs_source_t *source = obs_source_create(SOURCE_ID, "reentry", NULL, NULL);
	assert_non_null(source);
	obs_source_remove(source);
	obs_source_add_audio_capture_callback(source, on_audio, &a);
	obs_source_add_audio_capture_callback(source, on_audio, &b);
	obs_source_add_audio_capture_callback(source, on_audio, &c);
	obs_source_add_audio_capture_callback(source, on_audio, &d);
	return source;
}

static void a_callback_removes_itself(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = new_source();
	c.remove[0] = &c;
	assert_string_equal(packet(source), "dcba");
	assert_string_equal(packet(source), "dba");

	/* the newest and the oldest */
	d.remove[0] = &d;
	a.remove[0] = &a;
	assert_string_equal(packet(source), "dba");
	assert_string_equal(packet(source), "b");

	/* the only one */
	b.remove[0] = &b;
	assert_string_equal(packet(source), "b");
	assert_string_equal(packet(source), "");
	obs_source_release(source);
}

static void a_callback_removes_one_that_is_still_to_come(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = new_source();
	c.remove[0] = &b;
	assert_string_equal(packet(source), "dca");
	assert_string_equal(packet(source), "dca");
	obs_source_release(source);

	source = new_source();
	d.remove[0] = &a;
	d.remove[1] = &c;
	d.remove[2] = &b;
	assert_string_equal(packet(source), "d");
	assert_string_equal(packet(source), "d");
	obs_source_release(source);
}

static void a_callback_removes_one_that_was_called(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = new_source();
	b.remove[0] = &d;
	assert_string_equal(packet(source), "dcba");
	assert_string_equal(packet(source), "cba");
	obs_source_release(source);
}

static void an_added_callback_waits_for_the_next_packet(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = new_source();
	c.add = &e;
	assert_string_equal(packet(source), "dcba");
	c.add = NULL;
	assert_string_equal(packet(source), "edcba");

	/* removed and added again: at the newest end, not called twice */
	b.remove[0] = &b;
	b.add = &b;
	assert_string_equal(packet(source), "edcba");
	b.remove[0] = NULL;
	b.add = NULL;
	assert_string_equal(packet(source), "bedca");
	obs_source_release(source);
}

/* ------------------------------------------------------------------------ */

static os_event_t *entered;
static os_event_t *leave;
static volatile bool inside;
static volatile bool removed;
static volatile bool inside_after_remove;

static void slow_callback(void *param, obs_source_t *source, const struct audio_data *audio, bool muted)
{
	(void)audio;
	(void)muted;
	os_atomic_set_bool(&inside, true);
	/* a change from here does not let another thread in */
	obs_source_add_audio_capture_callback(source, on_audio, param);
	obs_source_remove_audio_capture_callback(source, on_audio, param);
	os_event_signal(entered);
	os_event_wait(leave);
	os_atomic_set_bool(&inside, false);
}

static void *remove_thread(void *param)
{
	obs_source_remove_audio_capture_callback(param, slow_callback, &e);
	os_atomic_set_bool(&inside_after_remove, os_atomic_load_bool(&inside));
	os_atomic_set_bool(&removed, true);
	return NULL;
}

static void *packet_thread(void *param)
{
	send_packet(param);
	return NULL;
}

static void another_thread_waits_for_the_running_callback(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	pthread_t sender, remover;
	assert_int_equal(os_event_init(&entered, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&leave, OS_EVENT_TYPE_MANUAL), 0);
	obs_source_t *source = new_source();
	obs_source_add_audio_capture_callback(source, slow_callback, &e);

	assert_int_equal(pthread_create(&sender, NULL, packet_thread, source), 0);
	assert_int_equal(os_event_wait(entered), 0);
	assert_int_equal(pthread_create(&remover, NULL, remove_thread, source), 0);
	os_sleep_ms(100);
	bool early = os_atomic_load_bool(&removed);
	os_event_signal(leave);
	pthread_join(sender, NULL);
	pthread_join(remover, NULL);

	assert_false(early);
	assert_true(os_atomic_load_bool(&removed));
	assert_false(os_atomic_load_bool(&inside_after_remove));
	assert_string_equal(packet(source), "dcba");
	obs_source_release(source);
	os_event_destroy(entered);
	os_event_destroy(leave);
}

/* ------------------------------------------------------------------------ */

/* CMake builds the C reference in libobs-c-reference, the Cargo pass of Tier 2
 * in cargo-native-core/obs-c-reference (#7949): match the part they share. */
static bool env_has_c_reference(const char *name)
{
	const char *val = getenv(name);
	return val && strstr(val, "obs-c-reference") != NULL;
}

static bool running_c_reference(void)
{
	return env_has_c_reference("LD_LIBRARY_PATH") || env_has_c_reference("DYLD_FRAMEWORK_PATH") ||
	       env_has_c_reference("PATH");
}

static int group_setup(void **state)
{
	(void)state;
	if (running_c_reference()) {
		fprintf(stderr, "skipped: in libobs-c-reference such a callback waits for itself for ever\n");
		return 0;
	}
	alarm(DEADLOCK_SECONDS);
	if (!obs_startup("en-US", NULL, NULL))
		return 0;
	struct obs_audio_info info = {.samples_per_sec = RATE, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&info))
		return -1;
	obs_register_source(&source_info);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_callback_removes_itself),
		cmocka_unit_test(a_callback_removes_one_that_is_still_to_come),
		cmocka_unit_test(a_callback_removes_one_that_was_called),
		cmocka_unit_test(an_added_callback_waits_for_the_next_packet),
		cmocka_unit_test(another_thread_waits_for_the_running_callback),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
