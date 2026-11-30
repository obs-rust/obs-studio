/* The source type owner registry (#6018): obs_register_source_owner(),
 * obs_source_get_registered_owner() and obs_source_owners_free(), seen
 * through obs_source_get_owner_mod_name(), which prefers a registered owner
 * for the source's unversioned type ID over its module's name. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

static const char *test_display_name(void *type_data)
{
	(void)type_data;
	return "Owner registry test";
}

static int test_data;

static void *test_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return &test_data;
}

static void test_destroy(void *data)
{
	(void)data;
}

static uint32_t test_size(void *data)
{
	(void)data;
	return 1;
}

/* Registers `id` at `version`, which the core stores as `full_id`. */
static void register_test_type(const char *id, uint32_t version, const char *full_id)
{
	struct obs_source_info info = {0};
	info.id = id;
	info.version = version;
	info.type = OBS_SOURCE_TYPE_INPUT;
	info.output_flags = OBS_SOURCE_VIDEO;
	info.get_name = test_display_name;
	info.create = test_create;
	info.destroy = test_destroy;
	info.get_width = test_size;
	info.get_height = test_size;
	obs_register_source(&info);
	assert_string_equal(obs_source_get_display_name(full_id), "Owner registry test");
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

/* The owner name a new source of `id` gets; the source is released before
 * the name is compared, which the registration outlives. */
static const char *owner_of(const char *id)
{
	obs_source_t *source = obs_source_create(id, "owner", NULL, NULL);
	assert_non_null(source);
	const char *owner = obs_source_get_owner_mod_name(source);
	assert_ptr_equal(obs_source_get_owner_mod_name(source), owner);
	obs_source_release(source);
	return owner;
}

static void a_second_owner_replaces_the_first(void **state)
{
	(void)state;
	register_test_type("owner_replace", 0, "owner_replace");
	obs_register_source_owner("owner_replace", "script one.lua");
	obs_register_source_owner("owner_replace", "script two.lua");
	assert_string_equal(owner_of("owner_replace"), "script two.lua");
}

static void a_cleared_owner_can_be_set_again(void **state)
{
	(void)state;
	register_test_type("owner_reset", 0, "owner_reset");
	obs_register_source_owner("owner_reset", "script one.lua");
	obs_register_source_owner("owner_reset", NULL);
	assert_null(owner_of("owner_reset"));
	obs_register_source_owner("owner_reset", "script three.lua");
	assert_string_equal(owner_of("owner_reset"), "script three.lua");
}

static void a_null_owner_for_an_unknown_id_adds_nothing(void **state)
{
	(void)state;
	register_test_type("owner_never", 0, "owner_never");
	obs_register_source_owner("owner_never", NULL);
	assert_null(owner_of("owner_never"));
	obs_register_source_owner("owner_never", "script late.lua");
	assert_string_equal(owner_of("owner_never"), "script late.lua");
}

static void an_empty_or_null_id_is_ignored(void **state)
{
	(void)state;
	obs_register_source_owner("", "script empty.lua");
	obs_register_source_owner(NULL, "script null.lua");
	register_test_type("owner_after_empty", 0, "owner_after_empty");
	assert_null(owner_of("owner_after_empty"));
}

static void the_owner_is_copied(void **state)
{
	(void)state;
	char id[] = "owner_copied";
	char owner[] = "script copied.lua";
	register_test_type("owner_copied", 0, "owner_copied");
	obs_register_source_owner(id, owner);
	memset(id, 'x', sizeof(id) - 1);
	memset(owner, 'y', sizeof(owner) - 1);
	assert_string_equal(owner_of("owner_copied"), "script copied.lua");
}

static void owners_are_kept_per_id(void **state)
{
	(void)state;
	register_test_type("owner_a", 0, "owner_a");
	register_test_type("owner_ab", 0, "owner_ab");
	register_test_type("Owner_a", 0, "Owner_a");
	obs_register_source_owner("owner_a", "script a.lua");
	obs_register_source_owner("owner_ab", "script ab.lua");
	assert_string_equal(owner_of("owner_a"), "script a.lua");
	assert_string_equal(owner_of("owner_ab"), "script ab.lua");
	/* Compared bytewise: another case is another ID. */
	assert_null(owner_of("Owner_a"));
}

static void the_unversioned_id_selects_the_owner(void **state)
{
	(void)state;
	/* Version 2 of "owner_versioned" is registered as "owner_versioned_v2"
	 * with the unversioned ID "owner_versioned". */
	register_test_type("owner_versioned", 2, "owner_versioned_v2");
	obs_register_source_owner("owner_versioned_v2", "script full.lua");
	assert_null(owner_of("owner_versioned_v2"));
	obs_register_source_owner("owner_versioned", "script unversioned.lua");
	assert_string_equal(owner_of("owner_versioned_v2"), "script unversioned.lua");
}

static void shutdown_frees_the_registrations(void **state)
{
	(void)state;
	register_test_type("owner_restart", 0, "owner_restart");
	obs_register_source_owner("owner_restart", "script before.lua");
	assert_string_equal(owner_of("owner_restart"), "script before.lua");

	obs_shutdown();
	assert_true(obs_startup("en-US", NULL, NULL));

	register_test_type("owner_restart", 0, "owner_restart");
	assert_null(owner_of("owner_restart"));
	obs_register_source_owner("owner_restart", "script after.lua");
	assert_string_equal(owner_of("owner_restart"), "script after.lua");
}

static void a_null_source_has_no_owner(void **state)
{
	(void)state;
	assert_null(obs_source_get_owner_mod_name(NULL));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(a_second_owner_replaces_the_first, setup, teardown),
		cmocka_unit_test_setup_teardown(a_cleared_owner_can_be_set_again, setup, teardown),
		cmocka_unit_test_setup_teardown(a_null_owner_for_an_unknown_id_adds_nothing, setup, teardown),
		cmocka_unit_test_setup_teardown(an_empty_or_null_id_is_ignored, setup, teardown),
		cmocka_unit_test_setup_teardown(the_owner_is_copied, setup, teardown),
		cmocka_unit_test_setup_teardown(owners_are_kept_per_id, setup, teardown),
		cmocka_unit_test_setup_teardown(the_unversioned_id_selects_the_owner, setup, teardown),
		cmocka_unit_test_setup_teardown(shutdown_frees_the_registrations, setup, teardown),
		cmocka_unit_test_setup_teardown(a_null_source_has_no_owner, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
