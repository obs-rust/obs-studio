/* An output starts on an encoder that another output runs, and the other one
 * stops before the first begins its data capture (#8375). A stream does this
 * when a recording on the same encoder stops while the stream still connects:
 * it initializes its encoders, connects on a thread of its own and begins data
 * capture once the server has answered.
 *
 * The other output was the last one on the encoder, so its stop shuts the
 * encoder down. The first output must get packets all the same. When the
 * encoder cannot be created again, the output gets none, and stops as usual.
 *
 * Here the other output's stop runs inside the first one's start callback,
 * between the two calls, so nothing depends on timing.
 *
 * The original C leaves the first output without packets, so the cases skip on
 * libobs-c-reference. An audio encoder on obs_get_audio() needs no video.
 * obs_startup() needs a display on Linux, so there the cases skip without one
 * (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"
#include "util/platform.h"
#include "util/threading.h"

#define OUTPUT_ID "test_encoder_start_after_shutdown_output"
#define ENCODER_ID "test_encoder_start_after_shutdown_audio"
#define WAIT_MS 10000
#define POLL_MS 1
/* Long enough for several packets, which are 21 ms apart. */
#define NO_PACKET_MS 200

static bool obs_up;
static volatile bool create_fails;
static volatile long create_calls;

struct side {
	obs_output_t *output;
	volatile long packets;
	/* Stopped inside this output's next start, before data capture. */
	struct side *stops_first;
};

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

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "encoder start after shutdown test";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	if (os_atomic_load_bool(&create_fails))
		return NULL;
	os_atomic_inc_long(&create_calls);
	return bzalloc(1);
}

static void encoder_destroy(void *data)
{
	bfree(data);
}

static bool encode(void *data, struct encoder_frame *frame, struct encoder_packet *pkt, bool *received)
{
	(void)data;
	static uint8_t payload[4] = {1, 2, 3, 4};
	pkt->data = payload;
	pkt->size = sizeof(payload);
	pkt->pts = frame->pts;
	pkt->dts = frame->pts;
	pkt->type = OBS_ENCODER_AUDIO;
	*received = true;
	return true;
}

static size_t frame_size(void *data)
{
	(void)data;
	return 1024;
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	(void)output;
	return bzalloc(sizeof(struct side *));
}

static void output_destroy(void *data)
{
	bfree(data);
}

static bool wait_for_stop(struct side *side);

static void output_packet(void *data, struct encoder_packet *pkt)
{
	struct side *side = *(struct side **)data;
	if (pkt)
		os_atomic_inc_long(&side->packets);
}

static bool output_start(void *data)
{
	struct side *side = *(struct side **)data;
	if (!obs_output_can_begin_data_capture(side->output, 0))
		return false;
	if (!obs_output_initialize_encoders(side->output, 0))
		return false;
	if (side->stops_first) {
		obs_output_stop(side->stops_first->output);
		if (!wait_for_stop(side->stops_first))
			return false;
	}
	return obs_output_begin_data_capture(side->output, 0);
}

static void output_stop(void *data, uint64_t ts)
{
	(void)ts;
	obs_output_end_data_capture((*(struct side **)data)->output);
}

static bool wait_for_packets(struct side *side, long more)
{
	long want = os_atomic_load_long(&side->packets) + more;
	for (int ms = 0; ms < WAIT_MS; ms += POLL_MS) {
		if (os_atomic_load_long(&side->packets) >= want)
			return true;
		os_sleep_ms(POLL_MS);
	}
	return false;
}

static bool wait_for_stop(struct side *side)
{
	for (int ms = 0; ms < WAIT_MS; ms += POLL_MS) {
		if (!obs_output_active(side->output))
			return true;
		os_sleep_ms(POLL_MS);
	}
	return false;
}

static int group_setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): the cases skip\n");
		return 0;
	}
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed: the cases skip\n");
		obs_shutdown();
		return 0;
	}
	struct obs_output_info output = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED,
		.get_name = type_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&output);
	struct obs_encoder_info encoder = {
		.id = ENCODER_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encode,
		.get_frame_size = frame_size,
	};
	obs_register_encoder(&encoder);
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

static size_t num_callbacks(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->callbacks_mutex);
	size_t num = encoder->callbacks.num;
	pthread_mutex_unlock(&encoder->callbacks_mutex);
	return num;
}

/* `recording` runs on the encoder; `stream` will start on it and stop the
 * recording on the way. */
static obs_encoder_t *make_outputs(struct side *stream, struct side *recording)
{
	os_atomic_set_bool(&create_fails, false);
	os_atomic_set_long(&create_calls, 0);
	obs_encoder_t *encoder = obs_audio_encoder_create(ENCODER_ID, "start after shutdown", NULL, 0, NULL);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());

	struct side *sides[] = {stream, recording};
	for (int i = 0; i < 2; i++) {
		sides[i]->output = obs_output_create(OUTPUT_ID, i ? "recording" : "stream", NULL, NULL);
		assert_non_null(sides[i]->output);
		*(struct side **)sides[i]->output->context.data = sides[i];
		obs_output_set_audio_encoder(sides[i]->output, encoder, 0);
	}
	assert_true(obs_output_start(recording->output));
	assert_true(wait_for_packets(recording, 1));
	assert_int_equal(os_atomic_load_long(&create_calls), 1);
	stream->stops_first = recording;
	return encoder;
}

static void free_outputs(obs_encoder_t *encoder, struct side *stream, struct side *recording)
{
	obs_output_stop(stream->output);
	assert_true(wait_for_stop(stream));
	assert_int_equal(num_callbacks(encoder), 0);
	assert_false(obs_encoder_active(encoder));
	assert_null(encoder->context.data);
	obs_output_release(stream->output);
	obs_output_release(recording->output);
	obs_encoder_release(encoder);
}

static void test_the_output_gets_packets(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	struct side stream = {0}, recording = {0};
	obs_encoder_t *encoder = make_outputs(&stream, &recording);

	assert_true(obs_output_start(stream.output));
	assert_true(obs_output_active(stream.output));
	assert_false(obs_output_active(recording.output));
	assert_int_equal(num_callbacks(encoder), 1);
	assert_true(obs_encoder_active(encoder));
	assert_int_equal(os_atomic_load_long(&create_calls), 2);
	assert_true(wait_for_packets(&stream, 3));

	free_outputs(encoder, &stream, &recording);
}

static void test_an_encoder_that_cannot_be_created_again(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	struct side stream = {0}, recording = {0};
	obs_encoder_t *encoder = make_outputs(&stream, &recording);

	os_atomic_set_bool(&create_fails, true);
	obs_output_start(stream.output);
	assert_int_equal(num_callbacks(encoder), 0);
	assert_false(obs_encoder_active(encoder));
	os_sleep_ms(NO_PACKET_MS);
	assert_int_equal(os_atomic_load_long(&stream.packets), 0);

	free_outputs(encoder, &stream, &recording);
}

int main(void)
{
	if (running_c_reference()) {
		fprintf(stderr, "skipped: libobs-c-reference leaves the output without packets\n");
		return 0;
	}
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_the_output_gets_packets),
		cmocka_unit_test(test_an_encoder_that_cannot_be_created_again),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
