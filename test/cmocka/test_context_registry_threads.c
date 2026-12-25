/* Outputs, encoders and services on several threads at once (#7702): one
 * thread creates objects of a name and drops their last reference, while others
 * look that name up, enumerate, and rename an encoder that stays alive.
 *
 * What a lookup or an enumeration gives must be alive: it has an id
 * that can be read until the reference is given back. Before #6486 a lookup could
 * hand out an object that was being destroyed. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <string.h>

#include <obs.h>
#include <obs-encoder.h>
#include <obs-output.h>
#include <obs-service.h>
#include <util/base.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/threading.h>

#define ROUNDS 2000
#define LOOKERS 2
#define NAME "shared"

enum kind { KIND_OUTPUT, KIND_ENCODER, KIND_SERVICE };

static void quiet_log(int lvl, const char *msg, va_list args, void *p)
{
	(void)lvl;
	(void)msg;
	(void)args;
	(void)p;
}

static const char *test_get_name(void *type_data)
{
	(void)type_data;
	return "context registry test object";
}

static void *test_create_output(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	(void)output;
	return bmalloc(1);
}

static void *test_create_encoder(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return bmalloc(1);
}

static void *test_create_service(obs_data_t *settings, obs_service_t *service)
{
	(void)settings;
	(void)service;
	return bmalloc(1);
}

static void test_destroy(void *data)
{
	bfree(data);
}

static bool test_output_start(void *data)
{
	(void)data;
	return true;
}

static void test_output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void test_output_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static bool test_encoder_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet,
				bool *received_packet)
{
	(void)data;
	(void)frame;
	(void)packet;
	*received_packet = false;
	return true;
}

/* obs_service_create() refuses a service without a protocol. */
static const char *test_service_get_protocol(void *data)
{
	(void)data;
	return "RTMP";
}

static const struct obs_output_info test_output_info = {
	.id = "context_registry_test_output",
	.flags = OBS_OUTPUT_ENCODED,
	.get_name = test_get_name,
	.create = test_create_output,
	.destroy = test_destroy,
	.start = test_output_start,
	.stop = test_output_stop,
	.encoded_packet = test_output_packet,
};

static const struct obs_encoder_info test_encoder_info = {
	.id = "context_registry_test_encoder",
	.type = OBS_ENCODER_VIDEO,
	.codec = "h264",
	.get_name = test_get_name,
	.create = test_create_encoder,
	.destroy = test_destroy,
	.encode = test_encoder_encode,
};

static const struct obs_service_info test_service_info = {
	.id = "context_registry_test_service",
	.get_name = test_get_name,
	.create = test_create_service,
	.destroy = test_destroy,
	.get_protocol = test_service_get_protocol,
};

static void *create_object(enum kind kind, const char *name)
{
	switch (kind) {
	case KIND_OUTPUT:
		return obs_output_create(test_output_info.id, name, NULL, NULL);
	case KIND_ENCODER:
		return obs_video_encoder_create(test_encoder_info.id, name, NULL, NULL);
	case KIND_SERVICE:
		return obs_service_create(test_service_info.id, name, NULL, NULL);
	}
	return NULL;
}

static void release_object(enum kind kind, void *object)
{
	switch (kind) {
	case KIND_OUTPUT:
		obs_output_release(object);
		break;
	case KIND_ENCODER:
		obs_encoder_release(object);
		break;
	case KIND_SERVICE:
		obs_service_release(object);
		break;
	}
}

static void *lookup(enum kind kind, const char *name)
{
	switch (kind) {
	case KIND_OUTPUT:
		return obs_get_output_by_name(name);
	case KIND_ENCODER:
		return obs_get_encoder_by_name(name);
	case KIND_SERVICE:
		return obs_get_service_by_name(name);
	}
	return NULL;
}

/* The object is alive while its id can be read: the create copied it and
 * the destroy frees it. */
static bool alive(enum kind kind, void *object)
{
	const char *id = NULL;

	switch (kind) {
	case KIND_OUTPUT:
		id = obs_output_get_id(object);
		break;
	case KIND_ENCODER:
		id = obs_encoder_get_id(object);
		break;
	case KIND_SERVICE:
		id = obs_service_get_id(object);
		break;
	}
	return id && *id;
}

struct race {
	enum kind kind;
	volatile bool done;
	volatile long bad;
	volatile long found;
};

static void check(struct race *race, void *object)
{
	if (!alive(race->kind, object))
		os_atomic_inc_long(&race->bad);
}

static bool visit_output(void *param, obs_output_t *output)
{
	check(param, output);
	return true;
}

static bool visit_encoder(void *param, obs_encoder_t *encoder)
{
	check(param, encoder);
	return true;
}

static bool visit_service(void *param, obs_service_t *service)
{
	check(param, service);
	return true;
}

static void *look(void *param)
{
	struct race *race = param;

	while (!os_atomic_load_bool(&race->done)) {
		void *object = lookup(race->kind, NAME);
		if (!object)
			continue;
		os_atomic_inc_long(&race->found);
		check(race, object);
		release_object(race->kind, object);
	}
	return NULL;
}

static void *enumerate(void *param)
{
	struct race *race = param;

	while (!os_atomic_load_bool(&race->done)) {
		switch (race->kind) {
		case KIND_OUTPUT:
			obs_enum_outputs(visit_output, race);
			break;
		case KIND_ENCODER:
			obs_enum_encoders(visit_encoder, race);
			break;
		case KIND_SERVICE:
			obs_enum_services(visit_service, race);
			break;
		}
	}
	return NULL;
}

static void race_lookups(enum kind kind)
{
	struct race race = {.kind = kind};
	pthread_t threads[LOOKERS + 1];
	void *renamed = kind == KIND_ENCODER ? create_object(kind, "first name") : NULL;

	for (size_t i = 0; i < LOOKERS; i++)
		assert_int_equal(pthread_create(&threads[i], NULL, look, &race), 0);
	assert_int_equal(pthread_create(&threads[LOOKERS], NULL, enumerate, &race), 0);

	for (int round = 0; round < ROUNDS; round++) {
		void *object = create_object(kind, NAME);
		if (!object) {
			os_atomic_inc_long(&race.bad);
			break;
		}
		if (renamed)
			obs_encoder_set_name(renamed, round % 2 ? "first name" : "second name");
		release_object(kind, object);
	}

	/* At least one hit, whatever the scheduler did above. */
	void *last = create_object(kind, NAME);
	while (last && !os_atomic_load_long(&race.found))
		os_sleep_ms(1);
	os_atomic_set_bool(&race.done, true);
	for (size_t i = 0; i < LOOKERS + 1; i++)
		pthread_join(threads[i], NULL);

	assert_non_null(last);
	assert_int_equal(race.bad, 0);
	release_object(kind, last);
	assert_null(lookup(kind, NAME));
	if (renamed) {
		assert_null(lookup(kind, "second name"));
		void *again = lookup(kind, "first name");
		assert_ptr_equal(again, renamed);
		release_object(kind, again);
		release_object(kind, renamed);
		assert_null(lookup(kind, "first name"));
	}
}

static void outputs_are_alive_when_found(void **state)
{
	(void)state;
	race_lookups(KIND_OUTPUT);
}

static void encoders_are_alive_when_found(void **state)
{
	(void)state;
	race_lookups(KIND_ENCODER);
}

static void services_are_alive_when_found(void **state)
{
	(void)state;
	race_lookups(KIND_SERVICE);
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_output(&test_output_info);
	obs_register_encoder(&test_encoder_info);
	obs_register_service(&test_service_info);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(outputs_are_alive_when_found),
		cmocka_unit_test(encoders_are_alive_when_found),
		cmocka_unit_test(services_are_alive_when_found),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
