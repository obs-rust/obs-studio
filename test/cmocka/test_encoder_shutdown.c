/* Direct actual-library characterization of obs_encoder_shutdown() before its
 * extraction and Rust port (Refs #6274). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * obs_encoder_shutdown() is not exported. The cases reach it through
 * obs_output_initialize_encoders(), on every platform, the two ways the
 * initializer calls it:
 * - an encoder initialized for the first time has no plugin data yet; the
 *   initializer shuts it down before the plugin's create. That shutdown only
 *   clears the last error: the timing state and the paired encoders stay.
 * - a texture-only video encoder on a raw video_t (no core video mix, so no
 *   GPU textures) is created, then shut down again and refused. That shutdown
 *   calls the plugin's destroy with its data first, with every timing field,
 *   the paired encoders and the last error still as they were, and afterwards
 *   the data is gone, each timing field is reset and each paired weak encoder
 *   is released and the list freed.
 *
 * The encoder-only GPU rescale mix release needs a core video and is covered
 * by the GPU rescale tests; with no core video mix it finds nothing here.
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
#include "util/threading.h"

#define AUDIO_OUTPUT_ID "test_encoder_shutdown_audio_output"
#define VIDEO_OUTPUT_ID "test_encoder_shutdown_video_output"
#define AUDIO_ID "test_encoder_shutdown_audio"
#define TEXTURE_ID "test_encoder_shutdown_texture"
#define GPU_ERROR_PREFIX "The selected encoder can only encode GPU textures"

static bool obs_up;

/* The paired weak encoder a case puts on the encoder, and whose weak
 * references the plugin's callbacks read. */
static obs_encoder_t *partner;

/* The timing state of an encoder, as one record. */
struct timing {
	bool first_received;
	int64_t offset_usec;
	bool start_ts_set;
	uint64_t start_ts;
	uint32_t frame_rate_divisor_counter;
	bool gpu_encode_failed;
};

static const struct timing stale = {
	.first_received = true,
	.offset_usec = 7,
	.start_ts_set = true,
	.start_ts = 9,
	.frame_rate_divisor_counter = 3,
	.gpu_encode_failed = true,
};

static const struct timing reset = {0};

/* Seen by the plugin's create. */
static int create_calls;
static void *created_data;
static char error_at_create[256];
static bool error_null_at_create;
static struct timing timing_at_create;
static size_t paired_at_create;

/* Set by a case: what the plugin's create stores. */
static bool create_sets_state;
static const char *create_error;

/* Seen by the plugin's destroy. */
static int destroy_calls;
static void *destroyed_data;
static void *context_data_at_destroy;
static char error_at_destroy[256];
static bool error_null_at_destroy;
static struct timing timing_at_destroy;
static size_t paired_at_destroy;
static long partner_weak_at_destroy;

struct plugin {
	obs_encoder_t *encoder;
};

static void reset_record(void)
{
	create_calls = 0;
	created_data = NULL;
	error_at_create[0] = '\0';
	error_null_at_create = false;
	timing_at_create = reset;
	paired_at_create = SIZE_MAX;
	create_sets_state = false;
	create_error = NULL;
	destroy_calls = 0;
	destroyed_data = NULL;
	context_data_at_destroy = NULL;
	error_at_destroy[0] = '\0';
	error_null_at_destroy = false;
	timing_at_destroy = reset;
	paired_at_destroy = SIZE_MAX;
	partner_weak_at_destroy = -1;
	partner = NULL;
}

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

static struct timing read_timing(const obs_encoder_t *encoder)
{
	return (struct timing){
		.first_received = encoder->first_received,
		.offset_usec = encoder->offset_usec,
		.start_ts_set = encoder->start_ts_set,
		.start_ts = encoder->start_ts,
		.frame_rate_divisor_counter = encoder->frame_rate_divisor_counter,
		.gpu_encode_failed = encoder->gpu_encode_failed,
	};
}

static void write_timing(obs_encoder_t *encoder, const struct timing *timing)
{
	encoder->first_received = timing->first_received;
	encoder->offset_usec = timing->offset_usec;
	encoder->start_ts_set = timing->start_ts_set;
	encoder->start_ts = timing->start_ts;
	encoder->frame_rate_divisor_counter = timing->frame_rate_divisor_counter;
	encoder->gpu_encode_failed = timing->gpu_encode_failed;
}

static void assert_timing(const struct timing *seen, const struct timing *expected)
{
	assert_int_equal(seen->first_received, expected->first_received);
	assert_int_equal(seen->offset_usec, expected->offset_usec);
	assert_int_equal(seen->start_ts_set, expected->start_ts_set);
	assert_int_equal(seen->start_ts, expected->start_ts);
	assert_int_equal(seen->frame_rate_divisor_counter, expected->frame_rate_divisor_counter);
	assert_int_equal(seen->gpu_encode_failed, expected->gpu_encode_failed);
}

static void copy_error(obs_encoder_t *encoder, char *out, size_t size, bool *was_null)
{
	const char *error = obs_encoder_get_last_error(encoder);
	*was_null = error == NULL;
	snprintf(out, size, "%s", error ? error : "");
}

static long weak_refs(obs_encoder_t *encoder)
{
	return os_atomic_load_long(&encoder->context.control->ref.weak_refs);
}

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "encoder shutdown test";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	struct plugin *plugin = bzalloc(sizeof(*plugin));
	plugin->encoder = encoder;
	create_calls++;
	created_data = plugin;
	copy_error(encoder, error_at_create, sizeof(error_at_create), &error_null_at_create);
	timing_at_create = read_timing(encoder);
	paired_at_create = encoder->paired_encoders.num;
	if (create_sets_state)
		write_timing(encoder, &stale);
	if (create_error)
		obs_encoder_set_last_error(encoder, create_error);
	return plugin;
}

static void encoder_destroy(void *data)
{
	struct plugin *plugin = data;
	obs_encoder_t *encoder = plugin->encoder;
	destroy_calls++;
	destroyed_data = data;
	context_data_at_destroy = encoder->context.data;
	copy_error(encoder, error_at_destroy, sizeof(error_at_destroy), &error_null_at_destroy);
	timing_at_destroy = read_timing(encoder);
	paired_at_destroy = encoder->paired_encoders.num;
	if (partner)
		partner_weak_at_destroy = weak_refs(partner);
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

static bool encode_texture2(void *data, struct encoder_texture *texture, int64_t pts, uint64_t lock_key,
			    uint64_t *next_key, struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)texture;
	(void)pts;
	(void)lock_key;
	(void)next_key;
	(void)packet;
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
		.id = AUDIO_OUTPUT_ID,
		.flags = OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED,
		.get_name = type_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&output);
	output.id = VIDEO_OUTPUT_ID;
	output.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED;
	obs_register_output(&output);

	struct obs_encoder_info audio = {
		.id = AUDIO_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encode,
		.get_frame_size = frame_size,
	};
	obs_register_encoder(&audio);
	struct obs_encoder_info texture = {
		.id = TEXTURE_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode_texture2 = encode_texture2,
		.caps = OBS_ENCODER_CAP_PASS_TEXTURE,
	};
	obs_register_encoder(&texture);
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

/* Puts a weak reference to a new encoder on the encoder's paired list, as an
 * output's begin does for an audio and a video encoder. */
static obs_encoder_t *pair_partner(obs_encoder_t *encoder, const char *name)
{
	obs_encoder_t *other = obs_audio_encoder_create(AUDIO_ID, name, NULL, 0, NULL);
	assert_non_null(other);
	obs_weak_encoder_t *weak = obs_encoder_get_weak_encoder(other);
	assert_non_null(weak);
	da_push_back(encoder->paired_encoders, &weak);
	return other;
}

/* Releases what the encoder's paired list still holds: obs_encoder_destroy()
 * does not. */
static void drop_pairs(obs_encoder_t *encoder)
{
	for (size_t i = 0; i < encoder->paired_encoders.num; i++)
		obs_weak_encoder_release(encoder->paired_encoders.array[i]);
	da_free(encoder->paired_encoders);
}

/* The first initialize of an encoder: no plugin data yet, so the shutdown
 * before the plugin's create clears only the last error. The timing state and
 * the paired encoders reach the plugin's create untouched, and no destroy
 * runs. */
static void test_first_initialize_clears_only_error(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = obs_audio_encoder_create(AUDIO_ID, "encoder shutdown first", NULL, 0, NULL);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());
	obs_output_t *output = obs_output_create(AUDIO_OUTPUT_ID, "encoder shutdown first", NULL, NULL);
	assert_non_null(output);
	obs_output_set_audio_encoder(output, encoder, 0);
	assert_null(encoder->context.data);
	obs_encoder_set_last_error(encoder, "stale error");
	write_timing(encoder, &stale);
	partner = pair_partner(encoder, "encoder shutdown first partner");
	long partner_weak = weak_refs(partner);

	assert_true(obs_output_initialize_encoders(output, 0));

	assert_int_equal(create_calls, 1);
	assert_true(error_null_at_create);
	assert_timing(&timing_at_create, &stale);
	assert_int_equal(paired_at_create, 1);
	assert_int_equal(weak_refs(partner), partner_weak);
	assert_int_equal(destroy_calls, 0);
	assert_ptr_equal(encoder->context.data, created_data);
	assert_true(encoder->initialized);

	obs_output_set_audio_encoder(output, NULL, 0);
	obs_output_release(output);
	drop_pairs(encoder);
	obs_encoder_t *other = partner;
	partner = NULL;
	obs_encoder_release(other);
	obs_encoder_release(encoder);
	assert_int_equal(destroy_calls, 1);
}

/* A texture-only encoder on a raw video_t: the initializer creates it, then
 * shuts it down and refuses. The plugin's destroy runs once with its data,
 * still set on the encoder, before any reset: the timing state the create
 * stored, the paired encoder and the create's last error are all still there.
 * Afterwards the data is gone, every timing field is reset, the paired weak
 * encoder is released and the list freed, and the encoder is not
 * initialized; the initializer's own error replaces the cleared one. */
static void test_texture_refusal_shuts_down_instance(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	struct video_output_info voi = {
		.name = "encoder shutdown video",
		.format = VIDEO_FORMAT_I420,
		.fps_num = 30,
		.fps_den = 1,
		.width = 64,
		.height = 64,
		.range = VIDEO_RANGE_PARTIAL,
		.colorspace = VIDEO_CS_709,
		.cache_size = 4,
	};
	video_t *video = NULL;
	assert_int_equal(video_output_open(&video, &voi), VIDEO_OUTPUT_SUCCESS);
	obs_encoder_t *encoder = obs_video_encoder_create(TEXTURE_ID, "encoder shutdown texture", NULL, NULL);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, video);
	obs_output_t *output = obs_output_create(VIDEO_OUTPUT_ID, "encoder shutdown texture", NULL, NULL);
	assert_non_null(output);
	obs_output_set_video_encoder(output, encoder);
	partner = pair_partner(encoder, "encoder shutdown texture partner");
	long partner_weak = weak_refs(partner);
	create_sets_state = true;
	create_error = "create error";

	assert_false(obs_output_initialize_encoders(output, 0));

	assert_int_equal(create_calls, 1);
	assert_int_equal(destroy_calls, 1);
	assert_ptr_equal(destroyed_data, created_data);
	assert_ptr_equal(context_data_at_destroy, created_data);
	assert_false(error_null_at_destroy);
	assert_string_equal(error_at_destroy, "create error");
	assert_timing(&timing_at_destroy, &stale);
	assert_int_equal(paired_at_destroy, 1);
	assert_int_equal(partner_weak_at_destroy, partner_weak);

	assert_null(encoder->context.data);
	struct timing after = read_timing(encoder);
	assert_timing(&after, &reset);
	assert_int_equal(encoder->paired_encoders.num, 0);
	assert_null(encoder->paired_encoders.array);
	assert_int_equal(weak_refs(partner), partner_weak - 1);
	assert_false(encoder->initialized);
	const char *error = obs_encoder_get_last_error(encoder);
	assert_non_null(error);
	assert_int_equal(strncmp(error, GPU_ERROR_PREFIX, strlen(GPU_ERROR_PREFIX)), 0);

	obs_output_set_video_encoder(output, NULL);
	obs_output_release(output);
	obs_encoder_t *other = partner;
	partner = NULL;
	obs_encoder_release(other);
	obs_encoder_release(encoder);
	assert_int_equal(destroy_calls, 1);
	video_output_close(video);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_first_initialize_clears_only_error),
		cmocka_unit_test(test_texture_refusal_shuts_down_instance),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
