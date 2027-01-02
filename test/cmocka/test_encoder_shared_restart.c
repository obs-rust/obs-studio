/* Outputs share one encoder, and two of them start and stop on threads of their
 * own, over and over (#7706). Each start adds the output to the encoder's
 * callback list and each stop removes it, while the encoder walks the same list
 * for every packet.
 *
 * After each start the output must get packets, whatever the others do, and at
 * the end nobody is left on the list.
 *
 * A third output runs all the time. It takes a while for each packet, and the
 * list must stay as it is meanwhile: a start or a stop that does not take
 * callbacks_mutex changes it under the encoder's walk. The third output also
 * keeps the encoder from being shut down in between: a start that meets the
 * shutdown is a bug of its own (#8375).
 *
 * An audio encoder on obs_get_audio() needs no video. obs_startup() needs a
 * display on Linux, so there the case skips without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <cmocka.h>
#include "obs-internal.h"
#include "util/platform.h"
#include "util/threading.h"

#define OUTPUT_ID "test_encoder_shared_restart_output"
#define ENCODER_ID "test_encoder_shared_restart_audio"
#define RESTARTS 25
/* The two that restart, then the one that keeps the encoder running. */
#define RESTARTING 2
#define SIDES 3
#define WAIT_MS 10000
#define POLL_MS 1
/* An output can leave and be back before the last look, so one is not enough. */
#define WATCH_LOOKS 5

static bool obs_up;

/* One output, and the thread that restarts it. */
struct side {
	obs_output_t *output;
	volatile long packets;
	/* Set for the output that watches the list, with what it saw. */
	obs_encoder_t *watched;
	volatile long changes;
	const char *failure;
	int at;
};

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "encoder shared restart test";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return bzalloc(sizeof(int64_t));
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

static bool output_start(void *data);
static void output_stop(void *data, uint64_t ts);

static void output_packet(void *data, struct encoder_packet *pkt)
{
	struct side *side = *(struct side **)data;
	if (!pkt)
		return;
	if (side->watched) {
		/* The encoder's thread holds callbacks_mutex here. */
		size_t before = side->watched->callbacks.num;
		bool changed = false;
		for (int look = 0; look < WATCH_LOOKS; look++) {
			os_sleep_ms(1);
			changed |= side->watched->callbacks.num != before;
		}
		if (changed)
			os_atomic_inc_long(&side->changes);
	}
	os_atomic_inc_long(&side->packets);
}

static bool output_start(void *data)
{
	obs_output_t *output = (*(struct side **)data)->output;
	if (!obs_output_can_begin_data_capture(output, 0))
		return false;
	if (!obs_output_initialize_encoders(output, 0))
		return false;
	return obs_output_begin_data_capture(output, 0);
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

/* cmocka's asserts work on the main thread only: this one reports. */
static void *restart_thread(void *param)
{
	struct side *side = param;
	for (side->at = 0; side->at < RESTARTS; side->at++) {
		if (!obs_output_start(side->output)) {
			side->failure = "the output did not start";
			break;
		}
		if (!wait_for_packets(side, 1)) {
			side->failure = "no packet after a start";
			break;
		}
		obs_output_stop(side->output);
		if (!wait_for_stop(side)) {
			side->failure = "the output did not stop";
			break;
		}
	}
	return NULL;
}

static int group_setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): the case skips\n");
		return 0;
	}
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed: the case skips\n");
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

static void test_each_output_gets_packets_while_the_other_restarts(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_encoder_t *encoder = obs_audio_encoder_create(ENCODER_ID, "shared restart", NULL, 0, NULL);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());

	struct side sides[SIDES] = {0};
	static const char *names[SIDES] = {"restart a", "restart b", "keeps running"};
	pthread_t threads[RESTARTING];
	for (int i = 0; i < SIDES; i++) {
		sides[i].output = obs_output_create(OUTPUT_ID, names[i], NULL, NULL);
		assert_non_null(sides[i].output);
		*(struct side **)sides[i].output->context.data = &sides[i];
		obs_output_set_audio_encoder(sides[i].output, encoder, 0);
	}
	struct side *keeper = &sides[RESTARTING];
	keeper->watched = encoder;
	assert_true(obs_output_start(keeper->output));
	assert_true(wait_for_packets(keeper, 1));

	for (int i = 0; i < RESTARTING; i++)
		assert_int_equal(pthread_create(&threads[i], NULL, restart_thread, &sides[i]), 0);
	for (int i = 0; i < RESTARTING; i++)
		pthread_join(threads[i], NULL);

	for (int i = 0; i < RESTARTING; i++) {
		if (sides[i].failure)
			fprintf(stderr, "%s, restart %d: %s\n", names[i], sides[i].at, sides[i].failure);
	}
	assert_null(sides[0].failure);
	assert_null(sides[1].failure);
	assert_int_equal(os_atomic_load_long(&keeper->changes), 0);

	/* Only the third one is left, and still gets packets. */
	pthread_mutex_lock(&encoder->callbacks_mutex);
	size_t left = encoder->callbacks.num;
	pthread_mutex_unlock(&encoder->callbacks_mutex);
	assert_int_equal(left, 1);
	assert_true(wait_for_packets(keeper, 1));

	obs_output_stop(keeper->output);
	assert_true(wait_for_stop(keeper));
	assert_int_equal(encoder->callbacks.num, 0);
	assert_false(obs_encoder_active(encoder));

	for (int i = 0; i < SIDES; i++)
		obs_output_release(sides[i].output);
	obs_encoder_release(encoder);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_each_output_gets_packets_while_the_other_restarts),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
