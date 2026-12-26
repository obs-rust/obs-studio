/* obs_shutdown() frees the control block of every output, encoder and
 * service the host left alive (#8069).
 *
 * obs_free_data() destroyed them, but the object's own reference on its
 * control block is given back by obs_*_release() after the destroy, and the
 * host never released, so each leftover leaked its 56-byte block. It now
 * gives that reference back, as it does for the sources the host left
 * alive (#3364). A weak reference the host still holds keeps the block
 * until the host releases it, and releasing it then frees it: the block is
 * neither leaked nor released twice.
 *
 * The blocks are bmalloc allocations, so bnum_allocs() after obs_shutdown()
 * shows them. Public API only, so it runs against libobs, the hybrid libobs
 * and libobs-c-reference. obs_startup() needs a display on Linux; without
 * one the case skips. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs.h>
#include <util/bmem.h>

#define OUTPUT_ID "shutdown_left_alive_output"
#define ENCODER_ID "shutdown_left_alive_encoder"
#define SERVICE_ID "shutdown_left_alive_service"

static const char *get_name(void *type_data)
{
	(void)type_data;
	return "Shutdown left alive";
}

static void *create_output(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void *create_encoder(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	return encoder;
}

static void *create_service(obs_data_t *settings, obs_service_t *service)
{
	(void)settings;
	return service;
}

static void destroy(void *data)
{
	(void)data;
}

static bool output_start(void *data)
{
	(void)data;
	return false;
}

static void output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void output_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static bool encoder_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet,
			   bool *received_packet)
{
	(void)data;
	(void)frame;
	(void)packet;
	*received_packet = false;
	return true;
}

static const char *service_protocol(void *data)
{
	(void)data;
	return "RTMP";
}

static const struct obs_output_info output_info = {
	.id = OUTPUT_ID,
	.flags = OBS_OUTPUT_ENCODED,
	.get_name = get_name,
	.create = create_output,
	.destroy = destroy,
	.start = output_start,
	.stop = output_stop,
	.encoded_packet = output_packet,
};

static const struct obs_encoder_info encoder_info = {
	.id = ENCODER_ID,
	.type = OBS_ENCODER_VIDEO,
	.codec = "h264",
	.get_name = get_name,
	.create = create_encoder,
	.destroy = destroy,
	.encode = encoder_encode,
};

static const struct obs_service_info service_info = {
	.id = SERVICE_ID,
	.get_name = get_name,
	.create = create_service,
	.destroy = destroy,
	.get_protocol = service_protocol,
};

static long start(void)
{
	long before = bnum_allocs();
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		skip();
	}
	obs_register_output(&output_info);
	obs_register_encoder(&encoder_info);
	obs_register_service(&service_info);
	return before;
}

/* One of each, each held only by the host, which never releases it. */
static void test_each_left_alive_frees_its_control(void **state)
{
	(void)state;
	long before = start();

	assert_non_null(obs_output_create(OUTPUT_ID, "left alive", NULL, NULL));
	assert_non_null(obs_video_encoder_create(ENCODER_ID, "left alive", NULL, NULL));
	assert_non_null(obs_service_create(SERVICE_ID, "left alive", NULL, NULL));

	obs_shutdown();

	assert_int_equal(bnum_allocs() - before, 0);
}

/* An output left alive with its encoder and service: the output's destroy
 * releases its reference on the encoder before the encoder loop destroys
 * it, and clears the service's output before the service loop. */
static void test_output_left_alive_with_encoder_and_service(void **state)
{
	(void)state;
	long before = start();

	obs_output_t *output = obs_output_create(OUTPUT_ID, "left alive", NULL, NULL);
	obs_encoder_t *encoder = obs_video_encoder_create(ENCODER_ID, "left alive", NULL, NULL);
	obs_service_t *service = obs_service_create(SERVICE_ID, "left alive", NULL, NULL);
	assert_non_null(output);
	assert_non_null(encoder);
	assert_non_null(service);
	obs_output_set_video_encoder(output, encoder);
	obs_output_set_service(output, service);

	obs_shutdown();

	assert_int_equal(bnum_allocs() - before, 0);
}

/* The host keeps a weak reference to each across obs_shutdown(): each keeps
 * its block, and releasing it afterwards frees the block. A block released
 * twice would show under ASan as a use-after-free here. */
static void test_weak_refs_held_across_shutdown_free_on_release(void **state)
{
	(void)state;
	long before = start();

	obs_output_t *output = obs_output_create(OUTPUT_ID, "left alive", NULL, NULL);
	obs_encoder_t *encoder = obs_video_encoder_create(ENCODER_ID, "left alive", NULL, NULL);
	obs_service_t *service = obs_service_create(SERVICE_ID, "left alive", NULL, NULL);
	assert_non_null(output);
	assert_non_null(encoder);
	assert_non_null(service);
	obs_weak_output_t *weak_output = obs_output_get_weak_output(output);
	obs_weak_encoder_t *weak_encoder = obs_encoder_get_weak_encoder(encoder);
	obs_weak_service_t *weak_service = obs_service_get_weak_service(service);

	obs_shutdown();

	/* the three control blocks, for the weak references */
	assert_int_equal(bnum_allocs() - before, 3);
	obs_weak_output_release(weak_output);
	assert_int_equal(bnum_allocs() - before, 2);
	obs_weak_encoder_release(weak_encoder);
	assert_int_equal(bnum_allocs() - before, 1);
	obs_weak_service_release(weak_service);
	assert_int_equal(bnum_allocs() - before, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_each_left_alive_frees_its_control),
		cmocka_unit_test(test_output_left_alive_with_encoder_and_service),
		cmocka_unit_test(test_weak_refs_held_across_shutdown_free_on_release),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
