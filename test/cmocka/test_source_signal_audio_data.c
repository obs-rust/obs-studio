/* Characterize source_signal_audio_data() (#5880), the last step of a
 * source's audio output path, through the real libobs (hybrid and the C
 * reference): every packet obs_source_output_audio() takes reaches the
 * source's audio capture callbacks (obs_source_add_audio_capture_callback())
 * through it.
 *
 * - The callbacks are called from the newest to the oldest entry of the
 *   list, once per entry: a {callback, param} pair added twice is called
 *   twice, and removing a pair erases its oldest entry, so the order of the
 *   rest holds.
 * - Each call gets the entry's param, the source, the same audio_data
 *   pointer for the whole packet (its planes, frames and timestamp are the
 *   packet's) and the muted flag of source_muted() (here the user's mute,
 *   obs_source_set_muted()).
 * - audio_cb_mutex is held for every call and released after the last.
 *
 * The source is public and removed, so it never joins the mix, and its
 * format is the output format, so no resampler runs. obs_startup() needs a
 * display on Linux, so the test runs under xvfb-run and skips without one. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs-internal.h>
#include <util/platform.h>
#include <util/threading.h>

#define SOURCE_ID "test_source_signal_audio_data_source"

#define RATE 48000
#define FRAMES 64
#define SEC 1000000000ULL
#define MAX_CALLS 16

static bool obs_up;
static int source_count;

static void quiet_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (level > LOG_WARNING)
		return;
	vfprintf(stderr, format, args);
	fputc('\n', stderr);
}

static const char *source_name(void *unused)
{
	(void)unused;
	return "signal audio data";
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
/* what each call saw */

struct call {
	int callback; /* 1 or 2: which of the two callbacks */
	int param;    /* the param's tag */
	obs_source_t *source;
	const struct audio_data *audio;
	const uint8_t *planes[2];
	uint32_t frames;
	uint64_t timestamp;
	float first[2];
	float last[2];
	bool muted;
	bool cb_mutex_held;
};

struct log {
	size_t count;
	struct call calls[MAX_CALLS];
};

static struct log calls;

struct param {
	int tag;
};

static struct param param_a = {'A'};
static struct param param_b = {'B'};
static struct param param_c = {'C'};
static struct param param_d = {'D'};

static void record(int callback, void *param, obs_source_t *source, const struct audio_data *audio, bool muted)
{
	if (calls.count >= MAX_CALLS) {
		calls.count++;
		return;
	}
	struct call *c = &calls.calls[calls.count++];
	c->callback = callback;
	c->param = ((struct param *)param)->tag;
	c->source = source;
	c->audio = audio;
	c->planes[0] = audio->data[0];
	c->planes[1] = audio->data[1];
	c->frames = audio->frames;
	c->timestamp = audio->timestamp;
	c->first[0] = ((const float *)audio->data[0])[0];
	c->first[1] = ((const float *)audio->data[1])[0];
	c->last[0] = ((const float *)audio->data[0])[audio->frames - 1];
	c->last[1] = ((const float *)audio->data[1])[audio->frames - 1];
	c->muted = muted;
	/* the walk holds the list's mutex (not recursive): a trylock fails */
	if (pthread_mutex_trylock(&source->audio_cb_mutex) == 0) {
		pthread_mutex_unlock(&source->audio_cb_mutex);
		c->cb_mutex_held = false;
	} else {
		c->cb_mutex_held = true;
	}
}

static void callback_1(void *param, obs_source_t *source, const struct audio_data *audio, bool muted)
{
	record(1, param, source, audio, muted);
}

static void callback_2(void *param, obs_source_t *source, const struct audio_data *audio, bool muted)
{
	record(2, param, source, audio, muted);
}

/* ------------------------------------------------------------------------ */

static float left[FRAMES];
static float right[FRAMES];

static obs_source_t *new_source(void)
{
	char name[64];
	snprintf(name, sizeof(name), "signal audio data %d", source_count++);
	obs_source_t *source = obs_source_create(SOURCE_ID, name, NULL, NULL);
	assert_non_null(source);
	obs_source_remove(source);
	return source;
}

static uint64_t packet_ts;

/* Sends one packet with the calls log cleared. */
static void send_packet(obs_source_t *source)
{
	memset(&calls, 0, sizeof(calls));
	packet_ts += SEC;
	struct obs_source_audio audio = {
		.data = {(uint8_t *)left, (uint8_t *)right},
		.frames = FRAMES,
		.speakers = SPEAKERS_STEREO,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.samples_per_sec = RATE,
		.timestamp = packet_ts,
	};
	obs_source_output_audio(source, &audio);
	/* released after the last call */
	assert_int_equal(pthread_mutex_trylock(&source->audio_cb_mutex), 0);
	pthread_mutex_unlock(&source->audio_cb_mutex);
}

struct expect {
	int callback;
	int param;
};

/* The calls of the last packet were exactly `want`, in order, each with the
 * same packet and the muted flag. */
static void check_calls(obs_source_t *source, const struct expect *want, size_t n, bool muted)
{
	assert_int_equal(calls.count, n);
	for (size_t i = 0; i < n; i++) {
		const struct call *c = &calls.calls[i];
		if (c->callback != want[i].callback || c->param != want[i].param) {
			fprintf(stderr, "call %zu: callback %d param %c, want callback %d param %c\n", i, c->callback,
				c->param, want[i].callback, want[i].param);
			fail();
		}
		assert_ptr_equal(c->source, source);
		assert_ptr_equal(c->audio, calls.calls[0].audio);
		assert_ptr_equal(c->planes[0], calls.calls[0].planes[0]);
		assert_ptr_equal(c->planes[1], calls.calls[0].planes[1]);
		assert_non_null(c->planes[0]);
		assert_non_null(c->planes[1]);
		assert_int_equal(c->frames, FRAMES);
		assert_int_equal(c->timestamp, packet_ts);
		assert_true(c->first[0] == left[0]);
		assert_true(c->first[1] == right[0]);
		assert_true(c->last[0] == left[FRAMES - 1]);
		assert_true(c->last[1] == right[FRAMES - 1]);
		assert_int_equal(c->muted, muted);
		assert_true(c->cb_mutex_held);
	}
}

/* ------------------------------------------------------------------------ */

static void no_callbacks(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = new_source();
	send_packet(source);
	assert_int_equal(calls.count, 0);
	obs_source_release(source);
}

/* Newest first, once per entry, the user's mute in the flag. */
static void newest_first_with_mute(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = new_source();
	obs_source_add_audio_capture_callback(source, callback_1, &param_a);
	obs_source_add_audio_capture_callback(source, callback_2, &param_b);
	obs_source_add_audio_capture_callback(source, callback_1, &param_c);

	const struct expect want[] = {{1, 'C'}, {2, 'B'}, {1, 'A'}};
	send_packet(source);
	check_calls(source, want, 3, false);

	obs_source_set_muted(source, true);
	send_packet(source);
	check_calls(source, want, 3, true);

	obs_source_set_muted(source, false);
	send_packet(source);
	check_calls(source, want, 3, false);

	obs_source_remove_audio_capture_callback(source, callback_1, &param_a);
	obs_source_remove_audio_capture_callback(source, callback_2, &param_b);
	obs_source_remove_audio_capture_callback(source, callback_1, &param_c);
	send_packet(source);
	assert_int_equal(calls.count, 0);
	obs_source_release(source);
}

/* A pair added twice is called twice; the same param with another callback
 * is its own entry. */
static void duplicates_called_per_entry(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = new_source();
	obs_source_add_audio_capture_callback(source, callback_1, &param_a);
	obs_source_add_audio_capture_callback(source, callback_2, &param_a);
	obs_source_add_audio_capture_callback(source, callback_1, &param_a);
	obs_source_add_audio_capture_callback(source, callback_1, &param_b);

	const struct expect four[] = {{1, 'B'}, {1, 'A'}, {2, 'A'}, {1, 'A'}};
	send_packet(source);
	check_calls(source, four, 4, false);

	/* the oldest {callback_1, A} goes: the newer one keeps its place */
	obs_source_remove_audio_capture_callback(source, callback_1, &param_a);
	const struct expect three[] = {{1, 'B'}, {1, 'A'}, {2, 'A'}};
	send_packet(source);
	check_calls(source, three, 3, false);

	obs_source_remove_audio_capture_callback(source, callback_1, &param_a);
	const struct expect two[] = {{1, 'B'}, {2, 'A'}};
	obs_source_set_muted(source, true);
	send_packet(source);
	check_calls(source, two, 2, true);

	obs_source_remove_audio_capture_callback(source, callback_1, &param_b);
	obs_source_remove_audio_capture_callback(source, callback_2, &param_a);
	obs_source_release(source);
}

/* Entries removed between packets, from the middle, the newest and the
 * oldest end, and added again at the newest end. */
static void removal_mid_sequence(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = new_source();
	obs_source_add_audio_capture_callback(source, callback_1, &param_a);
	obs_source_add_audio_capture_callback(source, callback_1, &param_b);
	obs_source_add_audio_capture_callback(source, callback_1, &param_c);
	obs_source_add_audio_capture_callback(source, callback_1, &param_d);

	const struct expect all[] = {{1, 'D'}, {1, 'C'}, {1, 'B'}, {1, 'A'}};
	send_packet(source);
	check_calls(source, all, 4, false);

	obs_source_remove_audio_capture_callback(source, callback_1, &param_b);
	const struct expect no_b[] = {{1, 'D'}, {1, 'C'}, {1, 'A'}};
	send_packet(source);
	check_calls(source, no_b, 3, false);

	/* a pair that is not in the list changes nothing */
	obs_source_remove_audio_capture_callback(source, callback_2, &param_c);
	send_packet(source);
	check_calls(source, no_b, 3, false);

	obs_source_remove_audio_capture_callback(source, callback_1, &param_d);
	obs_source_remove_audio_capture_callback(source, callback_1, &param_a);
	const struct expect only_c[] = {{1, 'C'}};
	send_packet(source);
	check_calls(source, only_c, 1, false);

	obs_source_add_audio_capture_callback(source, callback_2, &param_b);
	obs_source_add_audio_capture_callback(source, callback_1, &param_a);
	const struct expect again[] = {{1, 'A'}, {2, 'B'}, {1, 'C'}};
	obs_source_set_muted(source, true);
	send_packet(source);
	check_calls(source, again, 3, true);

	obs_source_remove_audio_capture_callback(source, callback_1, &param_a);
	obs_source_remove_audio_capture_callback(source, callback_2, &param_b);
	obs_source_remove_audio_capture_callback(source, callback_1, &param_c);
	send_packet(source);
	assert_int_equal(calls.count, 0);
	obs_source_release(source);
}

/* ------------------------------------------------------------------------ */

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);

	for (size_t i = 0; i < FRAMES; i++) {
		left[i] = 0.001f * (float)(i + 1);
		right[i] = -0.002f * (float)(i + 1);
	}
	/* far from os_gettime_ns(), as a media file's timeline is */
	packet_ts = os_gettime_ns() + 3600 * SEC;

	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	struct obs_audio_info oai = {.samples_per_sec = RATE, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed\n");
		obs_shutdown();
		return -1;
	}
	obs_register_source(&source_info);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_shutdown();
		obs_up = false;
	}
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(no_callbacks),
		cmocka_unit_test(newest_first_with_mute),
		cmocka_unit_test(duplicates_called_per_entry),
		cmocka_unit_test(removal_mid_sequence),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
