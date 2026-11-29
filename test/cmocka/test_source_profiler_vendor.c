/* The obs-websocket vendor requests of the source profiler runs
 * (obs-rust/obs-studio#5947): the request data and the answers, through
 * source_profiler_vendor_handle() over the real global procs of #5939.
 *
 * libobs starts without video, so a run without a duration starts and a
 * timed run does not (no frame rate). obs-websocket is not loaded, so the
 * registration reports it. libobs needs an X display on Linux, so the cases
 * that need libobs skip without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <string.h>

#include <obs.h>

#include "frontend/utility/source-profiler-vendor.h"

static bool obs_up;

static obs_data_t *request(const char *json)
{
	return obs_data_create_from_json(json);
}

/* Handles a request and returns the response; the caller releases it. */
static obs_data_t *call(const char *type, const char *json)
{
	obs_data_t *req = request(json);
	obs_data_t *res = obs_data_create();
	assert_true(source_profiler_vendor_handle(type, req, res));
	obs_data_release(req);
	return res;
}

static void start_args_have_defaults_and_ranges(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	bool gpu = true;
	uint32_t seconds = 7;
	obs_data_t *empty = request("{}");
	assert_null(source_profiler_vendor_start_args(empty, &gpu, &seconds));
	assert_false(gpu);
	assert_int_equal(seconds, 0);
	obs_data_release(empty);

	obs_data_t *both = request("{\"gpu\":true,\"seconds\":600}");
	assert_null(source_profiler_vendor_start_args(both, &gpu, &seconds));
	assert_true(gpu);
	assert_int_equal(seconds, 600);
	obs_data_release(both);

	const char *bad[] = {
		"{\"seconds\":-1}",     "{\"seconds\":4294967296}", "{\"seconds\":1.5}",
		"{\"seconds\":\"10\"}", "{\"gpu\":\"yes\"}",
	};
	for (size_t i = 0; i < sizeof(bad) / sizeof(bad[0]); i++) {
		obs_data_t *data = request(bad[i]);
		assert_non_null(source_profiler_vendor_start_args(data, &gpu, &seconds));
		obs_data_release(data);
	}
}

static void start_status_stop_and_results(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_data_t *res = call(SOURCE_PROFILER_VENDOR_START, "{}");
	assert_true(obs_data_get_bool(res, "started"));
	obs_data_t *status = obs_data_get_obj(res, "status");
	assert_non_null(status);
	assert_true(obs_data_get_bool(status, "active"));
	obs_data_release(status);
	obs_data_release(res);

	res = call(SOURCE_PROFILER_VENDOR_STATUS, "{}");
	assert_true(obs_data_get_bool(res, "active"));
	assert_true(obs_data_has_user_value(res, "frames"));
	obs_data_release(res);

	res = call(SOURCE_PROFILER_VENDOR_STOP, "{}");
	status = obs_data_get_obj(res, "status");
	assert_non_null(status);
	assert_false(obs_data_get_bool(status, "active"));
	obs_data_release(status);
	obs_data_release(res);

	res = call(SOURCE_PROFILER_VENDOR_RESULTS, "{}");
	assert_false(obs_data_get_bool(res, "active"));
	obs_data_array_t *plugins = obs_data_get_array(res, "plugins");
	obs_data_array_t *sources = obs_data_get_array(res, "sources");
	assert_non_null(plugins);
	assert_non_null(sources);
	obs_data_array_release(plugins);
	obs_data_array_release(sources);
	obs_data_release(res);
}

static void invalid_data_and_no_frame_rate_do_not_start(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_data_t *res = call(SOURCE_PROFILER_VENDOR_START, "{\"seconds\":-5}");
	assert_false(obs_data_get_bool(res, "started"));
	assert_string_equal(obs_data_get_string(res, "error"), "seconds must be from 0 to 4294967295");
	obs_data_release(res);

	/* No video, no frame rate: a timed run does not start */
	res = call(SOURCE_PROFILER_VENDOR_START, "{\"seconds\":10}");
	assert_false(obs_data_get_bool(res, "started"));
	assert_non_null(strstr(obs_data_get_string(res, "error"), "frame rate"));
	obs_data_release(res);
}

static void unknown_requests_and_no_websocket(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_data_t *res = obs_data_create();
	assert_false(source_profiler_vendor_handle("GetSomethingElse", NULL, res));
	assert_false(source_profiler_vendor_handle(NULL, NULL, res));
	obs_data_release(res);
	assert_false(source_profiler_vendor_register());
	source_profiler_vendor_unregister();
}

static int setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(start_args_have_defaults_and_ranges),
		cmocka_unit_test(start_status_stop_and_results),
		cmocka_unit_test(invalid_data_and_no_frame_rate_do_not_start),
		cmocka_unit_test(unknown_requests_and_no_websocket),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
