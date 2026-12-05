/* Actual-library characterization of obs_encoder_shutdown_unstarted()
 * (#6193). It is hidden in libobs, so the cases reach it the one way libobs
 * calls it: an encoded output that stops before its data capture began (a
 * stream that failed to connect) shuts its encoders down on its end-capture
 * thread.
 *
 * test_output_failed_start_encoders covers the encoder that is shut down and
 * the encoder that another output, running or still connecting, still needs.
 * Pinned here, on a real encoder and a real output:
 * - an initialized encoder nothing needs is shut down: its instance is
 *   destroyed, it is marked not initialized and its last error is cleared;
 * - an encoder that is not initialized is left alone, last error included;
 * - while another thread holds the encoder's outputs_mutex, or its
 *   init_mutex, the try-lock fails and the encoder stays initialized with its
 *   last error, and the function leaves both mutexes free: the next failed
 *   stop shuts it down.
 *
 * obs_startup needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). Starting an encoded output reads the core video info
 * through obs_get_video_info(); this executable supplies it, which only works
 * on ELF platforms (see test_output_failed_start_encoders.c). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

#define FPS_NUM 30
#define FPS_DEN 1
#define WIDTH 64
#define HEIGHT 64

#define ENCODER_ID "test_shutdown_unstarted_encoder"
#define OUTPUT_ID "test_shutdown_unstarted_output"
#define PLAIN_OUTPUT_ID "test_shutdown_unstarted_plain_output"

static int obs_up;
static volatile long encoder_creates;
static volatile long encoder_destroys;

static long live_encoders(void)
{
	return os_atomic_load_long(&encoder_creates) - os_atomic_load_long(&encoder_destroys);
}

bool obs_get_video_info(struct obs_video_info *ovi)
{
	*ovi = (struct obs_video_info){
		.graphics_module = "libobs-opengl",
		.fps_num = FPS_NUM,
		.fps_den = FPS_DEN,
		.base_width = WIDTH,
		.base_height = HEIGHT,
		.output_width = WIDTH,
		.output_height = HEIGHT,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	return true;
}

static const char *enc_name(void *type_data)
{
	(void)type_data;
	return "shutdown unstarted encoder";
}

static void *enc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	os_atomic_inc_long(&encoder_creates);
	return encoder;
}

static void enc_destroy(void *data)
{
	(void)data;
	os_atomic_inc_long(&encoder_destroys);
}

static bool enc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received_packet)
{
	(void)data;
	(void)frame;
	(void)packet;
	*received_packet = false;
	return true;
}

static const char *out_name(void *type_data)
{
	(void)type_data;
	return "shutdown unstarted output";
}

static void *out_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void out_destroy(void *data)
{
	(void)data;
}

/* Connecting: start() initializes the encoders and returns, and the test
 * reports the failed connection with obs_output_signal_stop(). */
static bool out_start(void *data)
{
	obs_output_t *output = data;
	if (!obs_output_can_begin_data_capture(output, 0))
		return false;
	return obs_output_initialize_encoders(output, 0);
}

/* Connecting without initializing its encoders. */
static bool plain_start(void *data)
{
	return obs_output_can_begin_data_capture(data, 0);
}

static void out_stop(void *data, uint64_t ts)
{
	(void)ts;
	obs_output_signal_stop(data, OBS_OUTPUT_SUCCESS);
}

static void out_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

struct fixture {
	video_t *video;
	obs_encoder_t *encoder;
};

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up)
		return 0;
	struct obs_encoder_info enc = {
		.id = ENCODER_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = enc_name,
		.create = enc_create,
		.destroy = enc_destroy,
		.encode = enc_encode,
	};
	obs_register_encoder(&enc);
	struct obs_output_info out = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED,
		.get_name = out_name,
		.create = out_create,
		.destroy = out_destroy,
		.start = out_start,
		.stop = out_stop,
		.encoded_packet = out_packet,
	};
	obs_register_output(&out);
	out.id = PLAIN_OUTPUT_ID;
	out.start = plain_start;
	obs_register_output(&out);
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

static int fixture_setup(void **state)
{
	*state = NULL;
	if (!obs_up)
		return 0;
	struct fixture *fx = bzalloc(sizeof(*fx));
	struct video_output_info voi = {
		.name = "shutdown unstarted video",
		.format = VIDEO_FORMAT_I420,
		.fps_num = FPS_NUM,
		.fps_den = FPS_DEN,
		.width = WIDTH,
		.height = HEIGHT,
		.range = VIDEO_RANGE_PARTIAL,
		.colorspace = VIDEO_CS_709,
		.cache_size = 4,
	};
	if (video_output_open(&fx->video, &voi) != VIDEO_OUTPUT_SUCCESS)
		return -1;
	fx->encoder = obs_video_encoder_create(ENCODER_ID, "shutdown unstarted venc", NULL, NULL);
	if (!fx->encoder)
		return -1;
	obs_encoder_set_video(fx->encoder, fx->video);
	*state = fx;
	return 0;
}

static int fixture_teardown(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		return 0;
	obs_encoder_release(fx->encoder);
	video_output_close(fx->video);
	bfree(fx);
	return 0;
}

static bool skip_case(void **state)
{
#if defined(_WIN32) || defined(__APPLE__)
	(void)state;
	return true;
#else
	return !obs_up || !*state;
#endif
}

static obs_output_t *start_output(struct fixture *fx, const char *id)
{
	obs_output_t *out = obs_output_create(id, "shutdown unstarted", NULL, NULL);
	assert_non_null(out);
	obs_output_set_video_encoder(out, fx->encoder);
	if (!obs_output_start(out)) {
		fprintf(stderr, "output did not get past start(): %s\n", obs_output_get_last_error(out));
		obs_output_release(out);
		fail();
	}
	return out;
}

/* Reports the failed connection and waits for the end-capture thread that
 * runs obs_encoder_shutdown_unstarted() to finish; false if it did not
 * within five seconds (it waited on a mutex instead of trying it). */
static bool fail_connection_finished(obs_output_t *out)
{
	obs_output_signal_stop(out, OBS_OUTPUT_CONNECT_FAILED);
	for (int i = 0; i < 500 && os_atomic_load_bool(&out->end_data_capture_thread_active); i++)
		os_sleep_ms(10);
	return !os_atomic_load_bool(&out->end_data_capture_thread_active);
}

static void fail_connection(obs_output_t *out)
{
	if (!fail_connection_finished(out)) {
		fprintf(stderr, "the end-capture thread never finished\n");
		fail();
	}
}

static void expect_encoder(obs_encoder_t *encoder, bool initialized, long live, const char *error, const char *what)
{
	const char *last = obs_encoder_get_last_error(encoder);
	if (encoder->initialized != initialized || live_encoders() != live ||
	    (error ? !last || strcmp(last, error) != 0 : last != NULL)) {
		fprintf(stderr, "%s: initialized=%d instances=%ld last error=%s, expected %d, %ld, %s\n", what,
			encoder->initialized, live_encoders(), last ? last : "(null)", initialized, live,
			error ? error : "(null)");
		fail();
	}
}

static void initialized_unneeded_is_shut_down(void **state)
{
	if (skip_case(state))
		skip();
	struct fixture *fx = *state;
	long before = live_encoders();

	obs_output_t *out = start_output(fx, OUTPUT_ID);
	expect_encoder(fx->encoder, true, before + 1, NULL, "after start()");
	obs_encoder_set_last_error(fx->encoder, "session lost");

	fail_connection(out);
	expect_encoder(fx->encoder, false, before, NULL, "after the failed connection");
	assert_null(fx->encoder->context.data);
	obs_output_release(out);
}

static void not_initialized_is_left_alone(void **state)
{
	if (skip_case(state))
		skip();
	struct fixture *fx = *state;
	long before = live_encoders();

	obs_output_t *out = start_output(fx, PLAIN_OUTPUT_ID);
	expect_encoder(fx->encoder, false, before, NULL, "after start()");
	obs_encoder_set_last_error(fx->encoder, "never started");

	fail_connection(out);
	expect_encoder(fx->encoder, false, before, "never started", "after the failed connection");
	obs_encoder_set_last_error(fx->encoder, NULL);
	obs_output_release(out);
}

/* Holds one of the encoder's mutexes on this thread while the end-capture
 * thread tries it, then fails the next start with the mutex free. */
static void busy_mutex_leaves_it_initialized(struct fixture *fx, pthread_mutex_t *mutex, const char *name)
{
	long before = live_encoders();

	obs_output_t *out = start_output(fx, OUTPUT_ID);
	obs_encoder_set_last_error(fx->encoder, name);

	pthread_mutex_lock(mutex);
	bool finished = fail_connection_finished(out);
	/* Released before any check, so a thread blocked on it can finish. */
	pthread_mutex_unlock(mutex);
	if (!finished) {
		fprintf(stderr, "with %s, the end-capture thread never finished\n", name);
		fail();
	}
	expect_encoder(fx->encoder, true, before + 1, name, "after the failed connection with the mutex held");

	/* Neither mutex was left locked by the end-capture thread. */
	assert_int_equal(pthread_mutex_trylock(&fx->encoder->outputs_mutex), 0);
	pthread_mutex_unlock(&fx->encoder->outputs_mutex);
	assert_int_equal(pthread_mutex_trylock(&fx->encoder->init_mutex), 0);
	pthread_mutex_unlock(&fx->encoder->init_mutex);

	/* The next start finds it initialized, keeps it, and its failed
	 * connection, with nothing held, shuts it down. */
	if (!obs_output_start(out)) {
		fprintf(stderr, "output did not start again: %s\n", obs_output_get_last_error(out));
		obs_output_release(out);
		fail();
	}
	expect_encoder(fx->encoder, true, before + 1, name, "after the second start()");
	fail_connection(out);
	expect_encoder(fx->encoder, false, before, NULL, "after the second failed connection");
	obs_output_release(out);
}

static void busy_outputs_mutex_leaves_it_initialized(void **state)
{
	if (skip_case(state))
		skip();
	struct fixture *fx = *state;
	busy_mutex_leaves_it_initialized(fx, &fx->encoder->outputs_mutex, "outputs_mutex held");
}

static void busy_init_mutex_leaves_it_initialized(void **state)
{
	if (skip_case(state))
		skip();
	struct fixture *fx = *state;
	busy_mutex_leaves_it_initialized(fx, &fx->encoder->init_mutex, "init_mutex held");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(initialized_unneeded_is_shut_down, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(not_initialized_is_left_alone, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(busy_outputs_mutex_leaves_it_initialized, fixture_setup,
						fixture_teardown),
		cmocka_unit_test_setup_teardown(busy_init_mutex_leaves_it_initialized, fixture_setup, fixture_teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
