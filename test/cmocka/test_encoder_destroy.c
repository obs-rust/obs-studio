/* Direct actual-library characterization of obs_encoder_destroy() before its
 * extraction and Rust port (Refs #6271). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * obs_encoder_destroy() is not exported; the last obs_encoder_release() of an
 * encoder runs it. It pins: every output still listed by the encoder loses
 * it (each slot cleared) and the encoder's output list is empty before the
 * plugin's destroy; the "destroyed" debug line comes before the plugin's
 * destroy; the encoder has left its group by then; the encoder is still on
 * the core encoder list during the plugin's destroy and is taken off it
 * afterwards without disturbing its neighbours; an encoder that was never
 * initialized, or whose type is not registered, is destroyed without a
 * plugin call.
 *
 * Outputs and groups hold a reference to the encoder, so an encoder can only
 * reach its destroy while one of them still lists it when that reference is
 * dropped behind their backs; two cases do that on purpose to pin the
 * clean-up order.
 *
 * Encoders are initialized (their plugin's create run) through an encoded
 * audio output on real core audio. obs_startup() needs a display on Linux,
 * so there the cases skip without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"
#include "util/threading.h"

#define OUTPUT_ID "test_encoder_destroy_output"
#define VIDEO_ID "test_encoder_destroy_video"
#define AUDIO_ID "test_encoder_destroy_audio"

static bool obs_up;

/* What happened, in order, one letter each: L (the "destroyed" log line),
 * D (the plugin's destroy). */
static char order[16];
static size_t order_len;

/* The name the "destroyed" line must carry, under select_mutex: the test
 * thread sets it, the thread that logs reads it. */
static pthread_mutex_t select_mutex = PTHREAD_MUTEX_INITIALIZER;
static const char *destroyed_name;
static int destroyed_lines;

/* Seen by the plugin's destroy. */
static int destroy_calls;
static void *destroyed_data;
static bool listed_at_destroy;
static size_t outputs_at_destroy;
static obs_encoder_group_t *group_at_destroy;
static size_t group_size_at_destroy;
static obs_encoder_t *slot0_at_destroy;
static obs_encoder_t *slot_last_at_destroy;

/* Watched by the plugin's destroy, set by a case. */
static obs_encoder_group_t *watched_group;
static obs_output_t *watched_output;

struct plugin {
	obs_encoder_t *encoder;
};

static void record(char letter)
{
	if (order_len < sizeof(order) - 1)
		order[order_len++] = letter;
	order[order_len] = '\0';
}

static void reset_record(void)
{
	order_len = 0;
	order[0] = '\0';
	pthread_mutex_lock(&select_mutex);
	destroyed_name = NULL;
	pthread_mutex_unlock(&select_mutex);
	destroyed_lines = 0;
	destroy_calls = 0;
	destroyed_data = NULL;
	listed_at_destroy = false;
	outputs_at_destroy = SIZE_MAX;
	group_at_destroy = NULL;
	group_size_at_destroy = SIZE_MAX;
	slot0_at_destroy = NULL;
	slot_last_at_destroy = NULL;
	watched_group = NULL;
	watched_output = NULL;
}

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	char text[512];
	vsnprintf(text, sizeof(text), msg, args);
	pthread_mutex_lock(&select_mutex);
	if (destroyed_name) {
		char expected[256];
		snprintf(expected, sizeof(expected), "encoder '%s' destroyed", destroyed_name);
		if (lvl == LOG_DEBUG && strcmp(text, expected) == 0) {
			destroyed_lines++;
			record('L');
		}
	}
	pthread_mutex_unlock(&select_mutex);
	if (lvl > LOG_WARNING)
		return;
	fprintf(stderr, "%s\n", text);
}

static size_t group_size(obs_encoder_group_t *group)
{
	pthread_mutex_lock(&group->mutex);
	size_t num = group->encoders.num;
	pthread_mutex_unlock(&group->mutex);
	return num;
}

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "encoder destroy test";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	struct plugin *plugin = bzalloc(sizeof(*plugin));
	plugin->encoder = encoder;
	return plugin;
}

static void encoder_destroy(void *data)
{
	struct plugin *plugin = data;
	obs_encoder_t *encoder = plugin->encoder;
	record('D');
	destroy_calls++;
	destroyed_data = data;
	/* obs_context_data_free() takes the encoder off the core list; it runs
	 * after the plugin's destroy. */
	listed_at_destroy = encoder->context.prev_next != NULL;
	outputs_at_destroy = encoder->outputs.num;
	group_at_destroy = encoder->encoder_group;
	if (watched_group)
		group_size_at_destroy = group_size(watched_group);
	if (watched_output) {
		slot0_at_destroy = watched_output->audio_encoders[0];
		slot_last_at_destroy = watched_output->audio_encoders[MAX_OUTPUT_AUDIO_ENCODERS - 1];
	}
	bfree(plugin);
}

static bool encode(void *data, struct encoder_frame *frame, struct encoder_packet *pkt, bool *received)
{
	(void)data;
	(void)frame;
	(void)pkt;
	*received = false;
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
	return bzalloc(1);
}

static void output_destroy(void *data)
{
	bfree(data);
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

static void output_packet(void *data, struct encoder_packet *pkt)
{
	(void)data;
	(void)pkt;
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
		.flags = OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK_AUDIO,
		.get_name = type_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&output);
	struct obs_encoder_info encoder = {
		.id = VIDEO_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encode,
	};
	obs_register_encoder(&encoder);
	encoder.id = AUDIO_ID;
	encoder.type = OBS_ENCODER_AUDIO;
	encoder.codec = "aac";
	encoder.get_frame_size = frame_size;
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

static long references(obs_encoder_t *encoder)
{
	return os_atomic_load_long(&encoder->context.control->ref.refs);
}

/* Drops one strong reference without running a destroy: stands in for a
 * holder that let go of the encoder while it still lists it. */
static void drop_reference(obs_encoder_t *encoder)
{
	os_atomic_dec_long(&encoder->context.control->ref.refs);
}

/* A new audio encoder on core audio, its plugin's create run through an
 * encoded output that holds it in its first and last slots. The caller
 * owns the returned output. */
static obs_encoder_t *initialized_audio(const char *name, obs_output_t **output_out)
{
	obs_encoder_t *encoder = obs_audio_encoder_create(AUDIO_ID, name, NULL, 0, NULL);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());
	obs_output_t *output = obs_output_create(OUTPUT_ID, name, NULL, NULL);
	assert_non_null(output);
	obs_output_set_audio_encoder(output, encoder, 0);
	obs_output_set_audio_encoder(output, encoder, MAX_OUTPUT_AUDIO_ENCODERS - 1);
	assert_true(obs_output_initialize_encoders(output, 0));
	assert_non_null(encoder->context.data);
	*output_out = output;
	return encoder;
}

/* An initialized encoder no output holds: the "destroyed" line, then the
 * plugin's destroy with its own data while the encoder is still listed. */
static void test_initialized_encoder(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_output_t *output;
	obs_encoder_t *encoder = initialized_audio("encoder destroy initialized", &output);
	obs_output_set_audio_encoder(output, NULL, 0);
	obs_output_set_audio_encoder(output, NULL, MAX_OUTPUT_AUDIO_ENCODERS - 1);
	obs_output_release(output);
	assert_int_equal(encoder->outputs.num, 0);
	void *data = encoder->context.data;
	assert_non_null(encoder->context.prev_next);
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "encoder destroy initialized";
	pthread_mutex_unlock(&select_mutex);

	obs_encoder_release(encoder);

	assert_string_equal(order, "LD");
	assert_int_equal(destroyed_lines, 1);
	assert_int_equal(destroy_calls, 1);
	assert_ptr_equal(destroyed_data, data);
	assert_true(listed_at_destroy);
	assert_int_equal(outputs_at_destroy, 0);
	assert_null(group_at_destroy);
}

/* The encoder that is destroyed is taken off the core list without
 * disturbing the encoders around it. */
static void test_neighbours_stay_listed(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *older = obs_video_encoder_create(VIDEO_ID, "encoder destroy older", NULL, NULL);
	obs_encoder_t *encoder = obs_video_encoder_create(VIDEO_ID, "encoder destroy middle", NULL, NULL);
	obs_encoder_t *newer = obs_video_encoder_create(VIDEO_ID, "encoder destroy newer", NULL, NULL);
	assert_non_null(older);
	assert_non_null(encoder);
	assert_non_null(newer);
	/* New encoders go to the head: newer -> middle -> older. */
	assert_ptr_equal(newer->context.next, &encoder->context);
	assert_ptr_equal(encoder->context.next, &older->context);
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "encoder destroy middle";
	pthread_mutex_unlock(&select_mutex);

	obs_encoder_release(encoder);

	assert_string_equal(order, "L");
	assert_ptr_equal(newer->context.next, &older->context);
	assert_ptr_equal(older->context.prev_next, &newer->context.next);

	obs_encoder_release(newer);
	obs_encoder_release(older);
}

/* An encoder that was never initialized has no plugin data: destroyed
 * without a plugin call. */
static void test_uninitialized_encoder(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = obs_audio_encoder_create(AUDIO_ID, "encoder destroy idle", NULL, 0, NULL);
	assert_non_null(encoder);
	assert_null(encoder->context.data);
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "encoder destroy idle";
	pthread_mutex_unlock(&select_mutex);

	obs_encoder_release(encoder);

	assert_string_equal(order, "L");
	assert_int_equal(destroyed_lines, 1);
	assert_int_equal(destroy_calls, 0);
}

/* An encoder whose type is not registered owns its id and has no plugin
 * data: destroyed without a plugin call. */
static void test_unregistered_type(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder =
		obs_audio_encoder_create("test_encoder_destroy_missing", "encoder destroy missing", NULL, 0, NULL);
	assert_non_null(encoder);
	assert_true(encoder->owns_info_id);
	assert_null(encoder->context.data);
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "encoder destroy missing";
	pthread_mutex_unlock(&select_mutex);

	obs_encoder_release(encoder);

	assert_string_equal(order, "L");
	assert_int_equal(destroy_calls, 0);
}

/* An output still holding the encoder loses it from every slot, and the
 * encoder's output list is empty, before the plugin's destroy; the output
 * itself lives on. */
static void test_outputs_lose_encoder(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_output_t *output;
	obs_encoder_t *encoder = initialized_audio("encoder destroy held", &output);
	assert_int_equal(encoder->outputs.num, 2);
	assert_ptr_equal(output->audio_encoders[0], encoder);
	assert_ptr_equal(output->audio_encoders[MAX_OUTPUT_AUDIO_ENCODERS - 1], encoder);
	/* The test's own reference plus one per slot. */
	assert_int_equal(references(encoder), 2);
	drop_reference(encoder);
	drop_reference(encoder);
	watched_output = output;
	slot0_at_destroy = encoder;
	slot_last_at_destroy = encoder;
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "encoder destroy held";
	pthread_mutex_unlock(&select_mutex);

	obs_encoder_release(encoder);

	assert_string_equal(order, "LD");
	assert_int_equal(destroy_calls, 1);
	assert_int_equal(outputs_at_destroy, 0);
	assert_null(slot0_at_destroy);
	assert_null(slot_last_at_destroy);
	assert_null(output->audio_encoders[0]);
	assert_null(output->audio_encoders[MAX_OUTPUT_AUDIO_ENCODERS - 1]);

	obs_output_release(output);
}

/* An encoder still listed by its group has left it before the plugin's
 * destroy; the group and its other encoder stay. */
static void test_group_left(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_output_t *output;
	obs_encoder_t *encoder = initialized_audio("encoder destroy grouped", &output);
	obs_output_set_audio_encoder(output, NULL, 0);
	obs_output_set_audio_encoder(output, NULL, MAX_OUTPUT_AUDIO_ENCODERS - 1);
	obs_output_release(output);
	obs_encoder_t *other = obs_audio_encoder_create(AUDIO_ID, "encoder destroy grouped other", NULL, 0, NULL);
	assert_non_null(other);
	obs_encoder_group_t *group = obs_encoder_group_create();
	assert_non_null(group);
	assert_true(obs_encoder_set_group(other, group));
	assert_true(obs_encoder_set_group(encoder, group));
	assert_int_equal(group_size(group), 2);
	/* The test's own reference plus the group's. */
	assert_int_equal(references(encoder), 1);
	drop_reference(encoder);
	watched_group = group;
	group_at_destroy = group;
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "encoder destroy grouped";
	pthread_mutex_unlock(&select_mutex);

	obs_encoder_release(encoder);

	assert_string_equal(order, "LD");
	assert_null(group_at_destroy);
	assert_int_equal(group_size_at_destroy, 1);
	assert_int_equal(group_size(group), 1);
	pthread_mutex_lock(&group->mutex);
	obs_encoder_t *left = group->encoders.array[0];
	pthread_mutex_unlock(&group->mutex);
	assert_ptr_equal(left, other);
	assert_ptr_equal(other->encoder_group, group);

	assert_true(obs_encoder_set_group(other, NULL));
	obs_encoder_group_destroy(group);
	obs_encoder_release(other);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_initialized_encoder),   cmocka_unit_test(test_neighbours_stay_listed),
		cmocka_unit_test(test_uninitialized_encoder), cmocka_unit_test(test_unregistered_type),
		cmocka_unit_test(test_outputs_lose_encoder),  cmocka_unit_test(test_group_left),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
