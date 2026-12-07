/* Direct actual-library characterization of obs_encoder_initialize() before
 * its extraction and Rust port (Refs #6285). Preserve these assertions
 * unchanged through the later Rust swap.
 *
 * obs_encoder_initialize() is not exported. The cases reach it through
 * obs_output_initialize_encoders(), on every platform:
 * - an encoder with no media fails with a log line and no create;
 * - an active encoder, and one already initialized, succeed with no create;
 * - the plugin's create runs under the encoder's init_mutex, with the audio
 *   buffers not yet set up, and a create that returns NULL fails without a
 *   destroy and leaves the encoder uninitialized;
 * - reroute is allowed only inside the plugin's create, on its own thread:
 *   a reroute there switches info and keeps the rerouted data, and a later
 *   initialize destroys that data through the rerouted destroy and calls the
 *   original create again with info restored from orig_info;
 * - an audio encoder gets its audio buffers set up from the mix and the
 *   plugin's frame size; a video encoder does not;
 * - a texture-only video encoder on a raw video_t (no GPU textures) is
 *   refused with a log line and a last error naming the video format.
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

#define AUDIO_OUTPUT_ID "test_encoder_initialize_audio_output"
#define VIDEO_OUTPUT_ID "test_encoder_initialize_video_output"
#define AUDIO_ID "test_encoder_initialize_audio"
#define REROUTE_ID "test_encoder_initialize_reroute"
#define VIDEO_ID "test_encoder_initialize_video"
#define TEXTURE_ID "test_encoder_initialize_texture"

#define NO_MEDIA_LOG "obs_encoder_initialize_internal: encoder 'encoder initialize no media' has no media set"
#define TEXTURE_LOG                                                                                  \
	"Encoder 'encoder initialize texture' (" TEXTURE_ID ") can only encode GPU textures, which are " \
	"not available for video format I420"
#define TEXTURE_ERROR                                                                    \
	"The selected encoder can only encode GPU textures, which are not available for " \
	"the I420 color format. Use the NV12 or P010 color format, or a different encoder."

static bool obs_up;

/* Set by a case. */
static bool create_returns_null;
static bool create_reroutes;

/* Seen by the original create. */
static int create_calls;
static void *created_data;
static char info_id_at_create[128];
static uint32_t samplerate_at_create;
static int init_mutex_trylock_at_create;
static void *reroute_result;
static void *reroute_other_thread_result;
static char info_id_after_reroute[128];

/* Seen by the reroute target. */
static int reroute_create_calls;
static void *reroute_created_data;
static int reroute_destroy_calls;
static void *reroute_destroyed_data;

static int destroy_calls;

/* The last log lines at LOG_ERROR. */
static char error_log[4][512];
static int error_logs;

struct plugin {
	obs_encoder_t *encoder;
};

static void reset_record(void)
{
	create_returns_null = false;
	create_reroutes = false;
	create_calls = 0;
	created_data = NULL;
	info_id_at_create[0] = '\0';
	samplerate_at_create = UINT32_MAX;
	init_mutex_trylock_at_create = -1;
	reroute_result = NULL;
	reroute_other_thread_result = (void *)1;
	info_id_after_reroute[0] = '\0';
	reroute_create_calls = 0;
	reroute_created_data = NULL;
	reroute_destroy_calls = 0;
	reroute_destroyed_data = NULL;
	destroy_calls = 0;
	error_logs = 0;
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
	if (lvl == LOG_ERROR && error_logs < 4)
		snprintf(error_log[error_logs++], sizeof(error_log[0]), "%s", text);
}

static bool error_logged(const char *line)
{
	for (int i = 0; i < error_logs; i++) {
		if (strcmp(error_log[i], line) == 0)
			return true;
	}
	return false;
}

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "encoder initialize test";
}

struct trylock_probe {
	obs_encoder_t *encoder;
	int trylock;
	void *reroute;
};

/* Another thread, while the create runs: is init_mutex held, and may that
 * thread reroute? */
static void *probe_thread(void *data)
{
	struct trylock_probe *probe = data;
	probe->trylock = pthread_mutex_trylock(&probe->encoder->init_mutex);
	if (probe->trylock == 0)
		pthread_mutex_unlock(&probe->encoder->init_mutex);
	probe->reroute = obs_encoder_create_rerouted(probe->encoder, REROUTE_ID);
	return NULL;
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	create_calls++;
	snprintf(info_id_at_create, sizeof(info_id_at_create), "%s", encoder->info.id);
	samplerate_at_create = encoder->samplerate;

	struct trylock_probe probe = {.encoder = encoder, .trylock = -1, .reroute = (void *)1};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, probe_thread, &probe), 0);
	pthread_join(thread, NULL);
	init_mutex_trylock_at_create = probe.trylock;
	reroute_other_thread_result = probe.reroute;

	if (create_reroutes) {
		reroute_result = obs_encoder_create_rerouted(encoder, REROUTE_ID);
		snprintf(info_id_after_reroute, sizeof(info_id_after_reroute), "%s", encoder->info.id);
		return reroute_result;
	}
	if (create_returns_null)
		return NULL;

	struct plugin *plugin = bzalloc(sizeof(*plugin));
	plugin->encoder = encoder;
	created_data = plugin;
	return plugin;
}

static void encoder_destroy(void *data)
{
	destroy_calls++;
	bfree(data);
}

static void *reroute_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	struct plugin *plugin = bzalloc(sizeof(*plugin));
	plugin->encoder = encoder;
	reroute_create_calls++;
	reroute_created_data = plugin;
	return plugin;
}

static void reroute_destroy(void *data)
{
	reroute_destroy_calls++;
	reroute_destroyed_data = data;
	bfree(data);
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
	struct obs_encoder_info reroute = {
		.id = REROUTE_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = type_name,
		.create = reroute_create,
		.destroy = reroute_destroy,
		.encode = encode,
		.get_frame_size = frame_size,
		.caps = OBS_ENCODER_CAP_INTERNAL,
	};
	obs_register_encoder(&reroute);
	struct obs_encoder_info video = {
		.id = VIDEO_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encode,
	};
	obs_register_encoder(&video);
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

/* An audio encoder on an output, with or without the core audio as media. */
static obs_encoder_t *audio_encoder(const char *id, const char *name, bool media, obs_output_t **output)
{
	obs_encoder_t *encoder = obs_audio_encoder_create(id, name, NULL, 0, NULL);
	assert_non_null(encoder);
	if (media)
		obs_encoder_set_audio(encoder, obs_get_audio());
	*output = obs_output_create(AUDIO_OUTPUT_ID, name, NULL, NULL);
	assert_non_null(*output);
	obs_output_set_audio_encoder(*output, encoder, 0);
	return encoder;
}

static void drop_audio(obs_output_t *output, obs_encoder_t *encoder)
{
	obs_output_set_audio_encoder(output, NULL, 0);
	obs_output_release(output);
	obs_encoder_release(encoder);
}

static video_t *open_video(void)
{
	struct video_output_info voi = {
		.name = "encoder initialize video",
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
	return video;
}

/* No media: a log line naming the encoder, no create, not initialized. */
static void test_no_media_fails(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_output_t *output;
	obs_encoder_t *encoder = audio_encoder(AUDIO_ID, "encoder initialize no media", false, &output);

	assert_false(obs_output_initialize_encoders(output, 0));

	assert_int_equal(create_calls, 0);
	assert_true(error_logged(NO_MEDIA_LOG));
	assert_null(encoder->context.data);
	assert_false(encoder->initialized);
	drop_audio(output, encoder);
	assert_int_equal(destroy_calls, 0);
}

/* An initialized encoder initializes again with no shutdown and no create. */
static void test_initialized_encoder_short_cuts(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_output_t *output;
	obs_encoder_t *encoder = audio_encoder(AUDIO_ID, "encoder initialize twice", true, &output);

	assert_true(obs_output_initialize_encoders(output, 0));
	assert_int_equal(create_calls, 1);
	assert_true(encoder->initialized);
	obs_encoder_set_last_error(encoder, "kept error");

	assert_true(obs_output_initialize_encoders(output, 0));

	assert_int_equal(create_calls, 1);
	assert_int_equal(destroy_calls, 0);
	assert_ptr_equal(encoder->context.data, created_data);
	assert_string_equal(obs_encoder_get_last_error(encoder), "kept error");
	drop_audio(output, encoder);
	assert_int_equal(destroy_calls, 1);
}

/* An active encoder that is not initialized still succeeds with no create:
 * the active test comes before the initialized one. */
static void test_active_encoder_short_cuts(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_output_t *output;
	obs_encoder_t *encoder = audio_encoder(AUDIO_ID, "encoder initialize active", true, &output);
	obs_encoder_set_last_error(encoder, "kept error");
	os_atomic_set_bool(&encoder->active, true);

	bool ok = obs_output_initialize_encoders(output, 0);

	os_atomic_set_bool(&encoder->active, false);
	assert_true(ok);
	assert_int_equal(create_calls, 0);
	assert_null(encoder->context.data);
	assert_false(encoder->initialized);
	assert_string_equal(obs_encoder_get_last_error(encoder), "kept error");
	drop_audio(output, encoder);
	assert_int_equal(destroy_calls, 0);
}

/* The create runs under init_mutex with the audio buffers not yet set up,
 * and reroute is refused to any other thread. A NULL result fails, with no
 * destroy, and leaves the encoder uninitialized; reroute is refused again
 * after the create. */
static void test_null_create_fails(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_output_t *output;
	obs_encoder_t *encoder = audio_encoder(AUDIO_ID, "encoder initialize null", true, &output);
	create_returns_null = true;

	assert_false(obs_output_initialize_encoders(output, 0));

	assert_int_equal(create_calls, 1);
	assert_int_not_equal(init_mutex_trylock_at_create, 0);
	assert_null(reroute_other_thread_result);
	assert_int_equal(samplerate_at_create, 0);
	assert_int_equal(destroy_calls, 0);
	assert_null(encoder->context.data);
	assert_false(encoder->initialized);
	assert_int_equal(encoder->samplerate, 0);
	assert_null(obs_encoder_create_rerouted(encoder, REROUTE_ID));
	assert_string_equal(encoder->info.id, AUDIO_ID);
	assert_int_equal(reroute_create_calls, 0);
	drop_audio(output, encoder);
}

/* A reroute inside the create switches info and keeps the rerouted data.
 * Reroute is refused after the create. A later initialize destroys that data
 * through the rerouted destroy, then restores info from orig_info before the
 * original create runs again. */
static void test_reroute_only_inside_create(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_output_t *output;
	obs_encoder_t *encoder = audio_encoder(AUDIO_ID, "encoder initialize reroute", true, &output);
	create_reroutes = true;

	assert_true(obs_output_initialize_encoders(output, 0));

	assert_int_equal(create_calls, 1);
	assert_string_equal(info_id_at_create, AUDIO_ID);
	assert_null(reroute_other_thread_result);
	assert_int_equal(reroute_create_calls, 1);
	assert_non_null(reroute_result);
	assert_ptr_equal(reroute_result, reroute_created_data);
	assert_string_equal(info_id_after_reroute, REROUTE_ID);
	assert_ptr_equal(encoder->context.data, reroute_created_data);
	assert_string_equal(encoder->info.id, REROUTE_ID);
	assert_string_equal(encoder->orig_info.id, AUDIO_ID);
	assert_true(encoder->initialized);

	assert_null(obs_encoder_create_rerouted(encoder, REROUTE_ID));
	assert_int_equal(reroute_create_calls, 1);

	void *rerouted = reroute_created_data;
	create_reroutes = false;
	encoder->initialized = false;

	assert_true(obs_output_initialize_encoders(output, 0));

	assert_int_equal(reroute_destroy_calls, 1);
	assert_ptr_equal(reroute_destroyed_data, rerouted);
	assert_int_equal(create_calls, 2);
	assert_string_equal(info_id_at_create, AUDIO_ID);
	assert_string_equal(encoder->info.id, AUDIO_ID);
	assert_ptr_equal(encoder->context.data, created_data);
	assert_int_equal(destroy_calls, 0);
	drop_audio(output, encoder);
	assert_int_equal(destroy_calls, 1);
	assert_int_equal(reroute_destroy_calls, 1);
}

/* An audio encoder gets its audio buffers from the mix (48 kHz planar float
 * stereo) and the plugin's frame size, after the create. */
static void test_audio_buffers_set_up(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_output_t *output;
	obs_encoder_t *encoder = audio_encoder(AUDIO_ID, "encoder initialize audio", true, &output);

	assert_true(obs_output_initialize_encoders(output, 0));

	assert_int_equal(samplerate_at_create, 0);
	assert_int_equal(encoder->samplerate, 48000);
	assert_int_equal(encoder->planes, 2);
	assert_int_equal(encoder->blocksize, 4);
	assert_int_equal(encoder->framesize, 1024);
	assert_int_equal(encoder->framesize_bytes, 4096);
	assert_true(encoder->initialized);
	drop_audio(output, encoder);
}

/* A video encoder with a CPU encode on a raw video_t initializes, with no
 * audio buffers. */
static void test_video_encoder_initializes(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	video_t *video = open_video();
	obs_encoder_t *encoder = obs_video_encoder_create(VIDEO_ID, "encoder initialize cpu video", NULL, NULL);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, video);
	obs_output_t *output = obs_output_create(VIDEO_OUTPUT_ID, "encoder initialize cpu video", NULL, NULL);
	assert_non_null(output);
	obs_output_set_video_encoder(output, encoder);

	assert_true(obs_output_initialize_encoders(output, 0));

	assert_int_equal(create_calls, 1);
	assert_string_equal(info_id_at_create, VIDEO_ID);
	assert_int_not_equal(init_mutex_trylock_at_create, 0);
	assert_ptr_equal(encoder->context.data, created_data);
	assert_true(encoder->initialized);
	assert_int_equal(encoder->samplerate, 0);
	assert_int_equal(encoder->framesize, 0);

	obs_output_set_video_encoder(output, NULL);
	obs_output_release(output);
	obs_encoder_release(encoder);
	assert_int_equal(destroy_calls, 1);
	video_output_close(video);
}

/* A texture-only encoder on a raw video_t: created, then shut down and
 * refused, with a log line and the last error naming the video format. */
static void test_texture_only_refused(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	video_t *video = open_video();
	obs_encoder_t *encoder = obs_video_encoder_create(TEXTURE_ID, "encoder initialize texture", NULL, NULL);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, video);
	obs_output_t *output = obs_output_create(VIDEO_OUTPUT_ID, "encoder initialize texture", NULL, NULL);
	assert_non_null(output);
	obs_output_set_video_encoder(output, encoder);

	assert_false(obs_output_initialize_encoders(output, 0));

	assert_int_equal(create_calls, 1);
	assert_int_equal(destroy_calls, 1);
	assert_null(encoder->context.data);
	assert_false(encoder->initialized);
	assert_true(error_logged(TEXTURE_LOG));
	assert_string_equal(obs_encoder_get_last_error(encoder), TEXTURE_ERROR);
	assert_string_equal(obs_output_get_last_error(output), TEXTURE_ERROR);

	obs_output_set_video_encoder(output, NULL);
	obs_output_release(output);
	obs_encoder_release(encoder);
	assert_int_equal(destroy_calls, 1);
	video_output_close(video);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_no_media_fails),
		cmocka_unit_test(test_initialized_encoder_short_cuts),
		cmocka_unit_test(test_active_encoder_short_cuts),
		cmocka_unit_test(test_null_create_fails),
		cmocka_unit_test(test_reroute_only_inside_create),
		cmocka_unit_test(test_audio_buffers_set_up),
		cmocka_unit_test(test_video_encoder_initializes),
		cmocka_unit_test(test_texture_only_refused),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
