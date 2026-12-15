/* #6486: obs_get_source_by_name(), obs_get_source_by_uuid() and
 * obs_get_encoder_by_name() find an object under its list's mutex and take a
 * reference with obs_*_get_ref(). That returns NULL once the object's last
 * reference is gone, but the lookups ignored the answer: between the last
 * release and the destroy unlinking the object, they handed the dying object
 * out without a reference. The caller's use of it is a use-after-free once
 * the destroy finishes, and its release drops a reference it never had.
 *
 * Each case looks the object up from inside its own destroy, at a point where
 * it is still listed at refcount 0:
 *  - a source: obs_source_destroy() removes the source's filters before it
 *    unlinks the source, and each removal sends the global
 *    "source_filter_remove" signal;
 *  - an encoder: obs_encoder_destroy() logs "encoder '%s' destroyed" before
 *    obs_context_data_free() unlinks it.
 * A dying object must read as not found. A wrong answer is only compared,
 * never used or released. Outputs and services leave their lists before
 * their "destroyed" line, so no hook reaches their window. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <util/base.h>
#include <util/bmem.h>

#define SOURCE_NAME "lookup dying input"
#define FILTER_NAME "lookup dying filter"
#define ENCODER_NAME "lookup dying encoder"

/* obs_encoder_destroy()'s LOG_DEBUG line, sent once the refcount is 0 and
 * before the encoder is unlinked. The encoder case relies on this literal. */
#define ENCODER_DESTROYED_FORMAT "encoder '%s' destroyed"

static const char *probe_get_name(void *type_data)
{
	(void)type_data;
	return "lookup dying context probe";
}

static void *probe_source_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void probe_source_destroy(void *data)
{
	(void)data;
}

static void *probe_encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return bmalloc(1);
}

static void probe_encoder_destroy(void *data)
{
	bfree(data);
}

static bool probe_encoder_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet,
				 bool *received_packet)
{
	(void)data;
	(void)frame;
	(void)packet;
	*received_packet = false;
	return true;
}

static const struct obs_source_info input_info = {
	.id = "lookup_dying_input",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_get_name,
	.create = probe_source_create,
	.destroy = probe_source_destroy,
};

static const struct obs_source_info filter_info = {
	.id = "lookup_dying_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_get_name,
	.create = probe_source_create,
	.destroy = probe_source_destroy,
};

static const struct obs_encoder_info encoder_info = {
	.id = "lookup_dying_encoder",
	.type = OBS_ENCODER_VIDEO,
	.codec = "h264",
	.get_name = probe_get_name,
	.create = probe_encoder_create,
	.destroy = probe_encoder_destroy,
	.encode = probe_encoder_encode,
};

/* ------------------------------------------------------------------------- */
/* a source */

struct source_probe {
	obs_source_t *source;
	char uuid[64];
	size_t calls;
	obs_source_t *by_name;
	obs_source_t *by_uuid;
};

/* "source_filter_remove" from inside obs_source_destroy(): the parent is
 * still in the UUID table and the public name table, at refcount 0. */
static void lookup_in_filter_remove(void *param, calldata_t *cd)
{
	struct source_probe *probe = param;
	if (calldata_ptr(cd, "source") != probe->source)
		return;

	probe->calls++;
	probe->by_name = obs_get_source_by_name(SOURCE_NAME);
	probe->by_uuid = obs_get_source_by_uuid(probe->uuid);
}

static void a_source_being_destroyed_is_not_found(void **state)
{
	(void)state;

	obs_source_t *source = obs_source_create(input_info.id, SOURCE_NAME, NULL, NULL);
	assert_non_null(source);
	obs_source_t *filter = obs_source_create_private(filter_info.id, FILTER_NAME, NULL);
	assert_non_null(filter);
	obs_source_filter_add(source, filter);
	obs_source_release(filter);

	struct source_probe probe = {.source = source};
	const char *uuid = obs_source_get_uuid(source);
	assert_non_null(uuid);
	assert_true(strlen(uuid) < sizeof(probe.uuid));
	strcpy(probe.uuid, uuid);

	/* Alive, both lookups find it and take a reference. */
	obs_source_t *found = obs_get_source_by_name(SOURCE_NAME);
	assert_ptr_equal(found, source);
	obs_source_release(found);
	found = obs_get_source_by_uuid(probe.uuid);
	assert_ptr_equal(found, source);
	obs_source_release(found);

	signal_handler_t *signals = obs_get_signal_handler();
	signal_handler_connect(signals, "source_filter_remove", lookup_in_filter_remove, &probe);
	obs_source_release(source);
	signal_handler_disconnect(signals, "source_filter_remove", lookup_in_filter_remove, &probe);

	assert_int_equal(probe.calls, 1);
	if (probe.by_name == source) {
		fprintf(stderr,
			"obs_get_source_by_name(\"%s\") returned the dying source without a reference during its "
			"destroy\n",
			SOURCE_NAME);
		fail();
	}
	if (probe.by_uuid == source) {
		fprintf(stderr,
			"obs_get_source_by_uuid() returned the dying source without a reference during its destroy\n");
		fail();
	}
	assert_null(probe.by_name);
	assert_null(probe.by_uuid);

	/* Destroyed and unlinked, it stays not found. */
	obs_wait_for_destroy_queue();
	assert_null(obs_get_source_by_name(SOURCE_NAME));
	assert_null(obs_get_source_by_uuid(probe.uuid));
}

/* ------------------------------------------------------------------------- */
/* an encoder */

struct encoder_probe {
	bool armed;
	size_t calls;
	obs_encoder_t *by_name;
	log_handler_t prev_handler;
	void *prev_param;
};

/* The encoder's "destroyed" line: it is still in the encoder list at
 * refcount 0. Forwards to the handler it replaced. */
static void lookup_in_destroy_log(int level, const char *msg, va_list args, void *param)
{
	struct encoder_probe *probe = param;
	if (probe->armed && strcmp(msg, ENCODER_DESTROYED_FORMAT) == 0) {
		probe->armed = false;
		probe->calls++;
		probe->by_name = obs_get_encoder_by_name(ENCODER_NAME);
	}
	probe->prev_handler(level, msg, args, probe->prev_param);
}

static void an_encoder_being_destroyed_is_not_found(void **state)
{
	(void)state;

	obs_encoder_t *encoder = obs_video_encoder_create(encoder_info.id, ENCODER_NAME, NULL, NULL);
	assert_non_null(encoder);

	/* Alive, the lookup finds it and takes a reference. */
	obs_encoder_t *found = obs_get_encoder_by_name(ENCODER_NAME);
	assert_ptr_equal(found, encoder);
	obs_encoder_release(found);

	struct encoder_probe probe = {0};
	base_get_log_handler(&probe.prev_handler, &probe.prev_param);
	base_set_log_handler(lookup_in_destroy_log, &probe);
	probe.armed = true;
	obs_encoder_release(encoder);
	probe.armed = false;
	base_set_log_handler(probe.prev_handler, probe.prev_param);

	if (probe.calls != 1) {
		fprintf(stderr, "the encoder's destroy line was seen %zu times, expected 1 (log format changed?)\n",
			probe.calls);
		fail();
	}
	if (probe.by_name == encoder) {
		fprintf(stderr,
			"obs_get_encoder_by_name(\"%s\") returned the dying encoder without a reference during its "
			"destroy\n",
			ENCODER_NAME);
		fail();
	}
	assert_null(probe.by_name);

	assert_null(obs_get_encoder_by_name(ENCODER_NAME));
}

/* ------------------------------------------------------------------------- */

static int setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&input_info);
	obs_register_source(&filter_info);
	obs_register_encoder(&encoder_info);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_wait_for_destroy_queue();
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(a_source_being_destroyed_is_not_found, setup, teardown),
		cmocka_unit_test_setup_teardown(an_encoder_being_destroyed_is_not_found, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
