/* A source type a script registers is attributed to the script, not to the
 * frontend-tools module that owns its list entry (#5906). The type stays in
 * the module's list; the profiler's owner name prefers the registration. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

static const char *test_display_name(void *type_data)
{
	(void)type_data;
	return "Script owner test";
}

static void *test_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return NULL;
}

static void test_destroy(void *data)
{
	(void)data;
}

static void register_test_type(const char *id)
{
	struct obs_source_info info = {0};
	info.id = id;
	info.type = OBS_SOURCE_TYPE_INPUT;
	info.output_flags = OBS_SOURCE_VIDEO;
	info.get_name = test_display_name;
	info.create = test_create;
	info.destroy = test_destroy;
	obs_register_source(&info);
}

static int setup(void **state)
{
	(void)state;
	return obs_startup("en-US", NULL, NULL) ? 0 : -1;
}

static int teardown(void **state)
{
	(void)state;
	obs_shutdown();
	return 0;
}

static void registered_owner_names_the_script(void **state)
{
	(void)state;
	register_test_type("test_script_owner_registered");
	obs_register_source_owner("test_script_owner_registered", "script late_line_test.lua");

	obs_source_t *source = obs_source_create("test_script_owner_registered", "owner", NULL, NULL);
	assert_non_null(source);
	assert_string_equal(obs_source_get_owner_mod_name(source), "script late_line_test.lua");
	obs_source_release(source);
}

static void no_override_keeps_the_module_lookup(void **state)
{
	(void)state;
	register_test_type("test_script_owner_plain");

	obs_source_t *source = obs_source_create("test_script_owner_plain", "plain", NULL, NULL);
	assert_non_null(source);
	/* A test type belongs to no module, so the module lookup is NULL. */
	assert_null(obs_source_get_owner_mod_name(source));
	obs_source_release(source);
}

static void clearing_an_owner_restores_the_lookup(void **state)
{
	(void)state;
	register_test_type("test_script_owner_cleared");
	obs_register_source_owner("test_script_owner_cleared", "script x.lua");
	obs_register_source_owner("test_script_owner_cleared", NULL);

	obs_source_t *source = obs_source_create("test_script_owner_cleared", "cleared", NULL, NULL);
	assert_non_null(source);
	assert_null(obs_source_get_owner_mod_name(source));
	obs_source_release(source);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(registered_owner_names_the_script, setup, teardown),
		cmocka_unit_test_setup_teardown(no_override_keeps_the_module_lookup, setup, teardown),
		cmocka_unit_test_setup_teardown(clearing_an_owner_restores_the_lookup, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
