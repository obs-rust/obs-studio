/* Direct actual-library characterization of obs_output_destroy() before its
 * extraction and Rust port (Refs #6265). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * obs_output_destroy() is not exported; the last obs_output_release() of an
 * output runs it. It pins: the output is off the core output list before
 * anything else happens; the "destroyed" debug line comes before the stop
 * and the plugin's destroy; a valid active output is force-stopped with
 * ts 0, and its stop finishes (the end-capture thread signalled "stop" and
 * was joined) before the plugin's destroy runs; an output that is not valid
 * is never stopped; a service no longer points at the output when the
 * plugin's destroy runs; the encoders still hold the output during the
 * plugin's destroy and afterwards each lost the output and one reference
 * per slot; an output whose type is not registered is destroyed without a
 * plugin call.
 *
 * The raw output is a raw audio output on real core audio, so that it can
 * begin a capture with no encoders or core video. Its plugin stop ends the
 * capture. obs_startup() needs a display on Linux, so there the cases skip
 * without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"
#include "util/threading.h"

#define RAW_ID "test_destroy_raw_output"
#define ENCODED_ID "test_destroy_encoded_output"
#define VIDEO_ID "test_destroy_video_encoder"
#define AUDIO_ID "test_destroy_audio_encoder"
#define SERVICE_ID "test_destroy_service"

static bool obs_up;

/* What happened, in order, one letter each: L (the "destroyed" log line),
 * S (the plugin's stop), x (the "stop" signal), D (the plugin's destroy). */
static char order[16];
static size_t order_len;

/* The name the "destroyed" line must carry, under select_mutex: the test
 * thread sets it, the thread that logs reads it. */
static pthread_mutex_t select_mutex = PTHREAD_MUTEX_INITIALIZER;
static const char *destroyed_name;
static int destroyed_lines;

/* Seen by the plugin's stop. */
static uint64_t stop_ts;
static bool listed_at_stop;

/* Seen by the plugin's destroy. */
static int destroy_calls;
static void *destroyed_data;
static bool listed_at_destroy;
static bool active_at_destroy;
static bool data_active_at_destroy;
static bool joinable_at_destroy;
static obs_output_t *service_output_at_destroy;
static size_t video_outputs_at_destroy;
static size_t audio_outputs_at_destroy;

/* Watched by the plugin's destroy, set by a case. */
static obs_service_t *watched_service;
static obs_encoder_t *watched_video;
static obs_encoder_t *watched_audio;

struct plugin {
	obs_output_t *output;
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
	stop_ts = UINT64_MAX;
	listed_at_stop = true;
	destroy_calls = 0;
	destroyed_data = NULL;
	listed_at_destroy = true;
	active_at_destroy = false;
	data_active_at_destroy = false;
	joinable_at_destroy = false;
	service_output_at_destroy = NULL;
	video_outputs_at_destroy = 0;
	audio_outputs_at_destroy = 0;
	watched_service = NULL;
	watched_video = NULL;
	watched_audio = NULL;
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
		snprintf(expected, sizeof(expected), "output '%s' destroyed", destroyed_name);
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

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "destroy test";
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	struct plugin *plugin = bzalloc(sizeof(*plugin));
	plugin->output = output;
	return plugin;
}

static void output_destroy(void *data)
{
	struct plugin *plugin = data;
	obs_output_t *output = plugin->output;
	record('D');
	destroy_calls++;
	destroyed_data = data;
	/* obs_context_data_remove() clears prev_next; obs_context_data_free()
	 * would only run later. */
	listed_at_destroy = output->context.prev_next != NULL;
	active_at_destroy = os_atomic_load_bool(&output->active);
	data_active_at_destroy = os_atomic_load_bool(&output->data_active);
	joinable_at_destroy = os_atomic_load_bool(&output->end_data_capture_thread_joinable);
	if (watched_service)
		service_output_at_destroy = watched_service->output;
	if (watched_video)
		video_outputs_at_destroy = watched_video->outputs.num;
	if (watched_audio)
		audio_outputs_at_destroy = watched_audio->outputs.num;
	bfree(plugin);
}

static bool output_start(void *data)
{
	(void)data;
	return true;
}

static void output_stop(void *data, uint64_t ts)
{
	struct plugin *plugin = data;
	record('S');
	stop_ts = ts;
	listed_at_stop = plugin->output->context.prev_next != NULL;
	obs_output_end_data_capture(plugin->output);
}

static void output_raw_audio(void *data, struct audio_data *frames)
{
	(void)data;
	(void)frames;
}

static void output_packet(void *data, struct encoder_packet *pkt)
{
	(void)data;
	(void)pkt;
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return bzalloc(1);
}

static void *service_create(obs_data_t *settings, obs_service_t *service)
{
	(void)settings;
	(void)service;
	return bzalloc(1);
}

static const char *service_protocol(void *data)
{
	(void)data;
	return "TESTDESTROY";
}

static void plain_destroy(void *data)
{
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

static size_t frame_size(void *data)
{
	(void)data;
	return 1024;
}

static void on_stop(void *param, calldata_t *cd)
{
	(void)param;
	(void)cd;
	record('x');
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
	struct obs_output_info raw = {
		.id = RAW_ID,
		.flags = OBS_OUTPUT_AUDIO,
		.get_name = type_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.raw_audio = output_raw_audio,
	};
	obs_register_output(&raw);
	struct obs_output_info encoded = {
		.id = ENCODED_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK_AV | OBS_OUTPUT_SERVICE,
		.get_name = type_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
		.protocols = "TESTDESTROY",
	};
	obs_register_output(&encoded);
	struct obs_encoder_info encoder = {
		.id = VIDEO_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = plain_destroy,
		.encode = encode,
	};
	obs_register_encoder(&encoder);
	encoder.id = AUDIO_ID;
	encoder.type = OBS_ENCODER_AUDIO;
	encoder.codec = "aac";
	encoder.get_frame_size = frame_size;
	obs_register_encoder(&encoder);
	struct obs_service_info service = {
		.id = SERVICE_ID,
		.get_name = type_name,
		.create = service_create,
		.destroy = plain_destroy,
		.get_protocol = service_protocol,
	};
	obs_register_service(&service);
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

static obs_output_t *new_output(const char *id, const char *name)
{
	reset_record();
	obs_output_t *output = obs_output_create(id, name, NULL, NULL);
	assert_non_null(output);
	signal_handler_connect(obs_output_get_signal_handler(output), "stop", on_stop, output);
	return output;
}

/* The last release of an idle output: off the list, the "destroyed" line,
 * then the plugin's destroy with its own data; no stop. */
static void test_idle_output(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output(RAW_ID, "destroy idle");
	void *data = output->context.data;
	assert_non_null(output->context.prev_next);
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "destroy idle";
	pthread_mutex_unlock(&select_mutex);

	obs_output_release(output);

	assert_string_equal(order, "LD");
	assert_int_equal(destroyed_lines, 1);
	assert_int_equal(destroy_calls, 1);
	assert_ptr_equal(destroyed_data, data);
	assert_false(listed_at_destroy);
}

/* The output that is destroyed is taken off the list without disturbing
 * the outputs around it. */
static void test_neighbours_stay_listed(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *older = new_output(RAW_ID, "destroy older");
	obs_output_t *output = new_output(RAW_ID, "destroy middle");
	obs_output_t *newer = new_output(RAW_ID, "destroy newer");
	/* New outputs go to the head: newer -> middle -> older. */
	assert_ptr_equal(newer->context.next, &output->context);
	assert_ptr_equal(output->context.next, &older->context);
	reset_record();
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "destroy middle";
	pthread_mutex_unlock(&select_mutex);

	obs_output_release(output);

	assert_string_equal(order, "LD");
	assert_false(listed_at_destroy);
	assert_ptr_equal(newer->context.next, &older->context);
	assert_ptr_equal(older->context.prev_next, &newer->context.next);

	obs_output_release(newer);
	obs_output_release(older);
}

/* An active output is force-stopped with ts 0 after the "destroyed" line,
 * already off the list; its stop finishes (the "stop" signal, the end
 * thread joined) before the plugin's destroy. */
static void test_active_output_stopped(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output(RAW_ID, "destroy active");
	assert_true(obs_output_begin_data_capture(output, 0));
	assert_true(os_atomic_load_bool(&output->active));
	order_len = 0;
	order[0] = '\0';
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "destroy active";
	pthread_mutex_unlock(&select_mutex);

	obs_output_release(output);

	assert_string_equal(order, "LSxD");
	assert_int_equal(stop_ts, 0);
	assert_false(listed_at_stop);
	assert_false(active_at_destroy);
	assert_false(data_active_at_destroy);
	assert_false(joinable_at_destroy);
	assert_int_equal(destroy_calls, 1);
}

/* An output that is not valid (a failed create) is never stopped, even
 * when it reads as active. */
static void test_invalid_output_not_stopped(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output(RAW_ID, "destroy invalid");
	output->valid = false;
	os_atomic_set_bool(&output->active, true);
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "destroy invalid";
	pthread_mutex_unlock(&select_mutex);

	obs_output_release(output);

	assert_string_equal(order, "LD");
	assert_true(active_at_destroy);
	assert_int_equal(destroy_calls, 1);
}

/* The service no longer points at the output by the time the plugin's
 * destroy runs, and stays alive with the caller's reference. */
static void test_service_unlinked(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output(ENCODED_ID, "destroy service");
	obs_service_t *service = obs_service_create(SERVICE_ID, "destroy service svc", NULL, NULL);
	assert_non_null(service);
	obs_output_set_service(output, service);
	assert_ptr_equal(service->output, output);
	assert_ptr_equal(output->service, service);
	watched_service = service;
	service_output_at_destroy = output;
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "destroy service";
	pthread_mutex_unlock(&select_mutex);

	obs_output_release(output);

	assert_string_equal(order, "LD");
	assert_null(service_output_at_destroy);
	assert_null(service->output);

	obs_service_release(service);
}

/* The plugin's destroy runs while the encoders still hold the output; then
 * each encoder loses the output and one reference per slot it filled. */
static void test_encoders_detached(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output(ENCODED_ID, "destroy encoders");
	obs_encoder_t *video = obs_video_encoder_create(VIDEO_ID, "destroy video", NULL, NULL);
	obs_encoder_t *other = obs_video_encoder_create(VIDEO_ID, "destroy video other", NULL, NULL);
	obs_encoder_t *audio = obs_audio_encoder_create(AUDIO_ID, "destroy audio", NULL, 0, NULL);
	assert_non_null(video);
	assert_non_null(other);
	assert_non_null(audio);
	long video_refs = references(video);
	long other_refs = references(other);
	long audio_refs = references(audio);

	obs_output_set_video_encoder2(output, video, 0);
	obs_output_set_video_encoder2(output, other, 1);
	obs_output_set_video_encoder2(output, video, MAX_OUTPUT_VIDEO_ENCODERS - 1);
	obs_output_set_audio_encoder(output, audio, 0);
	obs_output_set_audio_encoder(output, audio, MAX_OUTPUT_AUDIO_ENCODERS - 1);
	assert_int_equal(video->outputs.num, 2);
	assert_int_equal(audio->outputs.num, 2);
	assert_int_equal(references(video), video_refs + 2);
	assert_int_equal(references(other), other_refs + 1);
	assert_int_equal(references(audio), audio_refs + 2);
	watched_video = video;
	watched_audio = audio;
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "destroy encoders";
	pthread_mutex_unlock(&select_mutex);

	obs_output_release(output);

	assert_string_equal(order, "LD");
	assert_int_equal(video_outputs_at_destroy, 2);
	assert_int_equal(audio_outputs_at_destroy, 2);
	assert_int_equal(video->outputs.num, 0);
	assert_int_equal(other->outputs.num, 0);
	assert_int_equal(audio->outputs.num, 0);
	assert_int_equal(references(video), video_refs);
	assert_int_equal(references(other), other_refs);
	assert_int_equal(references(audio), audio_refs);

	obs_encoder_release(video);
	obs_encoder_release(other);
	obs_encoder_release(audio);
}

/* An output whose type is not registered has no plugin data: it is taken
 * off the list and destroyed without a plugin call. */
static void test_unregistered_type(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output("test_destroy_missing_type", "destroy missing");
	assert_null(output->context.data);
	assert_true(output->owns_info_id);
	assert_non_null(output->context.prev_next);
	pthread_mutex_lock(&select_mutex);
	destroyed_name = "destroy missing";
	pthread_mutex_unlock(&select_mutex);

	obs_output_release(output);

	assert_string_equal(order, "L");
	assert_int_equal(destroy_calls, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_idle_output),           cmocka_unit_test(test_neighbours_stay_listed),
		cmocka_unit_test(test_active_output_stopped), cmocka_unit_test(test_invalid_output_not_stopped),
		cmocka_unit_test(test_service_unlinked),      cmocka_unit_test(test_encoders_detached),
		cmocka_unit_test(test_unregistered_type),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
