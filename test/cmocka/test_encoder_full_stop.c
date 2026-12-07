/* Direct actual-library characterization of full_stop() before its
 * extraction and Rust port (Refs #6293). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * full_stop() is not exported. An encode error reaches it: when a plugin's
 * encode() returns false, send_off_encoder_packet() logs the error and calls
 * full_stop() on the thread that delivered the frame. The case arms an audio
 * encoder on obs_get_audio() (no video, every platform) to fail its next
 * encode, with two started outputs and one output that has the encoder but
 * was never started. Each started output gets one NULL packet; the idle one
 * gets none and can still start afterwards (its stopping event was left
 * alone). The encoder's callbacks are freed and it is disconnected,
 * uninitialized and inactive, but not shut down: the plugin's data stays
 * until the next start, whose initialize shuts it down first.
 *
 * The outputs record the NULL packet and do nothing else on it, so the
 * encoder's state after full_stop() is not raced by the output's own end of
 * data capture; the test ends the output's capture afterwards, the way an
 * output that handles the error would (obs_output_signal_stop()).
 *
 * The texture-encoder path (gpu_encode_failed, the early return) needs a GPU
 * encode path; test_encoder_error_stop covers it on Linux.
 *
 * obs_startup() needs a display on Linux, so there the cases skip without one
 * (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"
#include "util/platform.h"
#include "util/threading.h"

#define OUTPUT_ID "test_encoder_full_stop_output"
#define ENCODER_ID "test_encoder_full_stop_audio"
#define WAIT_MS 10000
#define POLL_MS 2

static bool obs_up;

static volatile long create_calls;
static volatile long destroy_calls;
static volatile long encode_calls;
static volatile long failed_encodes;
static volatile bool fail_next;

struct test_output {
	obs_output_t *output;
	volatile long null_packets;
	volatile long packets;
};

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	if (lvl > LOG_WARNING)
		return;
	char text[512];
	vsnprintf(text, sizeof(text), msg, args);
	fprintf(stderr, "%s\n", text);
}

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "encoder full stop test";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	os_atomic_inc_long(&create_calls);
	return bzalloc(1);
}

static void encoder_destroy(void *data)
{
	os_atomic_inc_long(&destroy_calls);
	bfree(data);
}

static bool encode(void *data, struct encoder_frame *frame, struct encoder_packet *pkt, bool *received)
{
	(void)data;
	(void)frame;
	(void)pkt;
	*received = false;
	os_atomic_inc_long(&encode_calls);
	if (os_atomic_exchange_bool(&fail_next, false)) {
		os_atomic_inc_long(&failed_encodes);
		return false;
	}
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
	struct test_output *out = bzalloc(sizeof(*out));
	out->output = output;
	return out;
}

static void output_destroy(void *data)
{
	bfree(data);
}

static bool output_start(void *data)
{
	struct test_output *out = data;
	if (!obs_output_can_begin_data_capture(out->output, 0))
		return false;
	if (!obs_output_initialize_encoders(out->output, 0))
		return false;
	return obs_output_begin_data_capture(out->output, 0);
}

/* A forced stop (ts 0) is full_stop()'s obs_output_force_stop(): the test
 * ends the capture itself afterwards. */
static void output_stop(void *data, uint64_t ts)
{
	struct test_output *out = data;
	if (ts)
		obs_output_end_data_capture(out->output);
}

static void output_packet(void *data, struct encoder_packet *pkt)
{
	struct test_output *out = data;
	if (pkt)
		os_atomic_inc_long(&out->packets);
	else
		os_atomic_inc_long(&out->null_packets);
}

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(log_handler, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): cases skip\n");
		return 0;
	}
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed: cases skip\n");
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

	struct obs_encoder_info audio = {
		.id = ENCODER_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encode,
		.get_frame_size = frame_size,
	};
	obs_register_encoder(&audio);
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

static void reset_record(void)
{
	os_atomic_set_long(&create_calls, 0);
	os_atomic_set_long(&destroy_calls, 0);
	os_atomic_set_long(&encode_calls, 0);
	os_atomic_set_long(&failed_encodes, 0);
	os_atomic_set_bool(&fail_next, false);
}

static size_t num_callbacks(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->callbacks_mutex);
	size_t num = encoder->callbacks.num;
	pthread_mutex_unlock(&encoder->callbacks_mutex);
	return num;
}

static size_t num_outputs(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->outputs_mutex);
	size_t num = encoder->outputs.num;
	pthread_mutex_unlock(&encoder->outputs_mutex);
	return num;
}

static struct test_output *data_of(obs_output_t *output)
{
	return output->context.data;
}

static obs_output_t *create_output(obs_encoder_t *encoder, const char *name)
{
	obs_output_t *output = obs_output_create(OUTPUT_ID, name, NULL, NULL);
	assert_non_null(output);
	obs_output_set_audio_encoder(output, encoder, 0);
	return output;
}

static void start_output(obs_output_t *output)
{
	if (!obs_output_start(output)) {
		fprintf(stderr, "the test output did not start: %s\n", obs_output_get_last_error(output));
		fail();
	}
	assert_true(obs_output_active(output));
}

static void wait_inactive(obs_output_t *output)
{
	for (int ms = 0; ms < WAIT_MS && obs_output_active(output); ms += POLL_MS)
		os_sleep_ms(POLL_MS);
	assert_false(obs_output_active(output));
}

/* The output handles the encode error: its capture ends on a thread. */
static void end_after_error(obs_output_t *output)
{
	obs_output_signal_stop(output, OBS_OUTPUT_ENCODE_ERROR);
	wait_inactive(output);
}

static void stop_output(obs_output_t *output)
{
	obs_output_stop(output);
	wait_inactive(output);
}

/* Waits for the encoder to encode at least once more, then arms the failure
 * and waits for full_stop() to finish: set_encoder_active(false) is the last
 * thing remove_connection() does. */
static void fail_one_encode(obs_encoder_t *encoder)
{
	long before = os_atomic_load_long(&encode_calls);
	for (int ms = 0; ms < WAIT_MS && os_atomic_load_long(&encode_calls) == before; ms += POLL_MS)
		os_sleep_ms(POLL_MS);
	assert_true(os_atomic_load_long(&encode_calls) > before);

	os_atomic_set_bool(&fail_next, true);
	for (int ms = 0; ms < WAIT_MS && obs_encoder_active(encoder); ms += POLL_MS)
		os_sleep_ms(POLL_MS);
	assert_false(obs_encoder_active(encoder));
	assert_int_equal(os_atomic_load_long(&failed_encodes), 1);
}

/* An audio encoder with two started outputs and one idle output fails once. */
static void test_audio_error_stops_started_outputs_only(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = obs_audio_encoder_create(ENCODER_ID, "full stop audio", NULL, 0, NULL);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());

	obs_output_t *a = create_output(encoder, "full stop a");
	obs_output_t *b = create_output(encoder, "full stop b");
	obs_output_t *idle = create_output(encoder, "full stop idle");
	start_output(a);
	start_output(b);
	assert_false(obs_output_active(idle));
	assert_int_equal(num_outputs(encoder), 3);
	assert_int_equal(num_callbacks(encoder), 2);
	assert_true(encoder->initialized);
	assert_int_equal(os_atomic_load_long(&create_calls), 1);
	void *data = encoder->context.data;
	assert_non_null(data);

	fail_one_encode(encoder);

	/* Each started output got one NULL packet; the idle one none. */
	assert_int_equal(os_atomic_load_long(&data_of(a)->null_packets), 1);
	assert_int_equal(os_atomic_load_long(&data_of(b)->null_packets), 1);
	assert_int_equal(os_atomic_load_long(&data_of(idle)->null_packets), 0);
	assert_false(obs_output_active(idle));

	/* Callbacks freed, disconnected, uninitialized, not shut down. */
	assert_int_equal(num_callbacks(encoder), 0);
	assert_null(encoder->callbacks.array);
	assert_false(encoder->initialized);
	assert_ptr_equal(encoder->context.data, data);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 0);
	assert_int_equal(num_outputs(encoder), 3);

	/* No more encodes reach the disconnected encoder. */
	long encodes = os_atomic_load_long(&encode_calls);
	os_sleep_ms(100);
	assert_int_equal(os_atomic_load_long(&encode_calls), encodes);

	/* The started outputs end their capture: the encoder has no callback
	 * left, so their stops change nothing. */
	end_after_error(a);
	end_after_error(b);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 0);
	assert_ptr_equal(encoder->context.data, data);

	/* The idle output still starts: initialize shuts the old plugin data
	 * down first and creates it again. */
	start_output(idle);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 1);
	assert_int_equal(os_atomic_load_long(&create_calls), 2);
	assert_true(obs_encoder_active(encoder));
	assert_int_equal(num_callbacks(encoder), 1);
	stop_output(idle);
	assert_false(obs_encoder_active(encoder));
	assert_int_equal(os_atomic_load_long(&destroy_calls), 2);
	assert_int_equal(os_atomic_load_long(&data_of(idle)->null_packets), 0);

	obs_output_release(a);
	obs_output_release(b);
	obs_output_release(idle);
	obs_encoder_release(encoder);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 2);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_audio_error_stops_started_outputs_only),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
