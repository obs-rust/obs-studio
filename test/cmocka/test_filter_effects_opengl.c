/* With OpenGL, the "SDR on HDR" filter could be added but did nothing and had
 * no settings: its effect calls pow() with a vector and a scalar, which HLSL
 * accepts and GLSL does not, so the effect did not compile and the filter was
 * left without data (obs-rust/obs-studio#7815).
 *
 * These cases load the built obs-filters module with OpenGL. They need a
 * display, so they run under xvfb-run and skip without one. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs.h>
#include <util/platform.h>

static bool obs_up;

static int setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "obs_reset_video failed: skipping\n");
		return 0;
	}

	obs_module_t *filters;
	if (obs_open_module(&filters, FILTERS_MODULE_PATH, FILTERS_DATA_PATH) != MODULE_SUCCESS ||
	    !obs_init_module(filters)) {
		fprintf(stderr, "could not load obs-filters\n");
		return -1;
	}
	obs_up = true;
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_initialized())
		obs_shutdown();
	return 0;
}

/* Every effect that the module ships compiles. */
static void shipped_effects_compile(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	os_glob_t *files;
	assert_int_equal(os_glob(FILTERS_DATA_PATH "/*.effect", 0, &files), 0);
	size_t count = files->gl_pathc, failed = 0;

	obs_enter_graphics();
	for (size_t i = 0; i < count; i++) {
		char *error = NULL;
		gs_effect_t *effect = gs_effect_create_from_file(files->gl_pathv[i].path, &error);
		if (!effect) {
			fprintf(stderr, "%s: %s\n", files->gl_pathv[i].path, error ? error : "no message");
			failed++;
		}
		bfree(error);
		gs_effect_destroy(effect);
	}
	obs_leave_graphics();
	os_globfree(files);

	assert_true(count > 0);
	assert_int_equal(failed, 0);
}

/* A filter whose effect does not load exists, but has no data and therefore
 * no settings. */
static void sdr_on_hdr_filter_loads(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *filter = obs_source_create_private("sdr_on_hdr_filter", "sdr on hdr", NULL);
	assert_non_null(filter);
	bool has_data = obs_obj_get_data(filter) != NULL;
	obs_properties_t *props = obs_source_properties(filter);
	bool has_settings = props && obs_properties_first(props);
	obs_properties_destroy(props);
	obs_source_release(filter);

	assert_true(has_data);
	assert_true(has_settings);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(shipped_effects_compile),
		cmocka_unit_test(sdr_on_hdr_filter_loads),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
