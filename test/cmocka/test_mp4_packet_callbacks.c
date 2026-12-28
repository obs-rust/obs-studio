/* Regression test (#8199): the Hybrid MP4/MOV output removes the packet
 * callbacks it adds.
 *
 * OBS keeps one output object for all recordings. The output added its chapter
 * callback at each start with itself as the parameter and removed it with NULL,
 * which matches nothing, so each recording left one more behind. A start that
 * could not open its file left the BPM callback behind too.
 *
 * The test builds mp4-output.c into the binary, with a list of callbacks that
 * matches as libobs does (function and parameter), and without a real muxer or
 * encoder. No libobs start-up. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include "plugins/obs-outputs/build/obs-outputs.pch.h"

const char *obs_module_text(const char *val)
{
	return val;
}

typedef void (*packet_cb)(obs_output_t *output, struct encoder_packet *pkt, struct encoder_packet_time *pkt_time,
			  void *param);

static struct {
	packet_cb cb;
	void *param;
} registered[16];
static size_t callbacks;
static obs_data_t *settings;
static int fake_muxer;

static void add_callback(obs_output_t *output, packet_cb cb, void *param)
{
	UNUSED_PARAMETER(output);
	assert_true(callbacks < OBS_COUNTOF(registered));
	registered[callbacks].cb = cb;
	registered[callbacks].param = param;
	callbacks++;
}

static void remove_callback(obs_output_t *output, packet_cb cb, void *param)
{
	UNUSED_PARAMETER(output);
	for (size_t i = 0; i < callbacks; i++) {
		if (registered[i].cb == cb && registered[i].param == param) {
			registered[i] = registered[--callbacks];
			return;
		}
	}
}

static obs_data_t *output_settings(void)
{
	obs_data_addref(settings);
	return settings;
}

static bool finalise(struct mp4_mux *muxer)
{
	assert_ptr_equal(muxer, &fake_muxer);
	return true;
}

#define obs_output_add_packet_callback add_callback
#define obs_output_remove_packet_callback remove_callback
#define obs_output_can_begin_data_capture(output, flags) ((void)(output), true)
#define obs_output_initialize_encoders(output, flags) ((void)(output), true)
#define obs_output_begin_data_capture(output, flags) ((void)(output))
#define obs_output_end_data_capture(output) ((void)(output))
#define obs_output_signal_stop(output, code) ((void)(output))
#define obs_output_get_settings(output) ((void)(output), output_settings())
#define obs_output_get_name(output) ((void)(output), "test")
#define mp4_mux_create(output, serializer, flags, flavor) ((struct mp4_mux *)&fake_muxer)
#define mp4_mux_finalise finalise
#define obs_queue_task(type, task, param, wait) ((void)0)
#define bpm_destroy(output) ((void)(output))
#include "mp4-output.c.h"

#define FILE_NAME "test_mp4_packet_callbacks.mp4"

static struct mp4_output out;

static int setup(void **state)
{
	(void)state;
	memset(&out, 0, sizeof(out));
	callbacks = 0;
	settings = obs_data_create();
	obs_data_set_string(settings, "path", FILE_NAME);
	return pthread_mutex_init(&out.mutex, NULL);
}

static int teardown(void **state)
{
	(void)state;
	pthread_mutex_destroy(&out.mutex);
	deque_free(&out.chapters);
	dstr_free(&out.path);
	obs_data_release(settings);
	os_unlink(FILE_NAME);
	return 0;
}

static void record(int code, size_t while_recording)
{
	assert_true(mp4_output_start(&out));
	assert_int_equal(callbacks, while_recording);
	mp4_output_actual_stop(&out, code);
	assert_int_equal(callbacks, 0);
}

static void a_recording_leaves_no_callback(void **state)
{
	(void)state;
	for (int i = 0; i < 3; i++)
		record(0, 1);
}

static void a_recording_that_fails_leaves_no_callback(void **state)
{
	(void)state;
	record(OBS_OUTPUT_ERROR, 1);
	record(OBS_OUTPUT_ENCODE_ERROR, 1);
}

static void a_recording_with_bpm_leaves_no_callback(void **state)
{
	(void)state;
	obs_data_set_string(settings, "muxer_settings", "bpm=1");
	record(0, 2);
	record(OBS_OUTPUT_ERROR, 2);
}

static void a_start_without_a_file_leaves_no_callback(void **state)
{
	(void)state;
	obs_data_set_string(settings, "muxer_settings", "bpm=1");
	obs_data_set_string(settings, "path", "no such folder/" FILE_NAME);
	assert_false(mp4_output_start(&out));
	assert_int_equal(callbacks, 0);

	obs_data_set_string(settings, "path", FILE_NAME);
	record(0, 2);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(a_recording_leaves_no_callback, setup, teardown),
		cmocka_unit_test_setup_teardown(a_recording_that_fails_leaves_no_callback, setup, teardown),
		cmocka_unit_test_setup_teardown(a_recording_with_bpm_leaves_no_callback, setup, teardown),
		cmocka_unit_test_setup_teardown(a_start_without_a_file_leaves_no_callback, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
