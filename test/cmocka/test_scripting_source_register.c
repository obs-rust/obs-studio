/* A script's obs_register_source() learns whether libobs kept the type
 * (obs-rust/obs-studio#6507). libobs frees a refused type's type_data
 * inside obs_register_source(), which returns nothing, and the Lua binding
 * then linked the freed definition into its global list. With the helper,
 * a refusal returns false and leaves the definition to the caller; an
 * accepted type is freed by libobs at shutdown, as before. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <util/bmem.h>

#include "obs-scripting-source-register.h"

#define TAKEN_ID "test_scripting_register_taken"

struct test_def {
	pthread_mutex_t mutex;
	struct obs_scripting_source_registration reg;
};

static int frees;

static const char *test_name(void *type_data)
{
	(void)type_data;
	return "Scripting registration test";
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

/* A synchronous video input must have both sizes, or libobs refuses it. */
static uint32_t test_size(void *data)
{
	(void)data;
	return 0;
}

/* What the Lua binding's free_type_data does: ask first, then free. */
static void test_free_type_data(void *type_data)
{
	struct test_def *def = type_data;

	pthread_mutex_lock(&def->mutex);
	bool deferred = obs_scripting_source_free_deferred(&def->reg);
	pthread_mutex_unlock(&def->mutex);
	if (deferred)
		return;

	frees++;
	pthread_mutex_destroy(&def->mutex);
	bfree(def);
}

static struct obs_source_info source_info(const char *id, enum obs_source_type type)
{
	struct obs_source_info info = {0};
	info.id = id;
	info.type = type;
	info.output_flags = OBS_SOURCE_VIDEO;
	info.get_name = test_name;
	info.create = test_create;
	info.destroy = test_destroy;
	info.get_width = test_size;
	info.get_height = test_size;
	return info;
}

static struct test_def *new_def(void)
{
	struct test_def *def = bzalloc(sizeof(*def));
	assert_int_equal(pthread_mutex_init(&def->mutex, NULL), 0);
	return def;
}

/* The caller's own free after a refusal: libobs no longer holds it. */
static void free_refused(struct test_def *def)
{
	pthread_mutex_lock(&def->mutex);
	assert_false(def->reg.registering);
	pthread_mutex_unlock(&def->mutex);
	test_free_type_data(def);
}

static bool register_def(struct test_def *def, const char *id, enum obs_source_type type)
{
	struct obs_source_info info = source_info(id, type);
	info.type_data = def;
	info.free_type_data = test_free_type_data;
	return obs_scripting_register_source(&info, &def->mutex, &def->reg);
}

static int setup(void **state)
{
	(void)state;
	frees = 0;
	return obs_startup("en-US", NULL, NULL) ? 0 : -1;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_initialized())
		obs_shutdown();
	return 0;
}

/* A plugin already registered the id: the case a script reaches by reusing
 * a built-in id such as color_source. */
static void duplicate_id_is_refused_and_left_to_caller(void **state)
{
	(void)state;
	struct obs_source_info taken = source_info(TAKEN_ID, OBS_SOURCE_TYPE_INPUT);
	obs_register_source(&taken);
	/* The plugin's type is registered, so the next one is refused as a
	 * duplicate, not for another reason. */
	assert_non_null(obs_source_get_display_name(TAKEN_ID));

	struct test_def *def = new_def();
	assert_false(register_def(def, TAKEN_ID, OBS_SOURCE_TYPE_INPUT));
	assert_int_equal(frees, 0);

	free_refused(def);
	assert_int_equal(frees, 1);
}

/* A type outside the enum: refused before the duplicate check. */
static void unknown_type_is_refused_and_left_to_caller(void **state)
{
	(void)state;
	struct test_def *def = new_def();
	assert_false(register_def(def, "test_scripting_register_unknown", (enum obs_source_type)99));
	assert_int_equal(frees, 0);

	free_refused(def);
	assert_int_equal(frees, 1);
}

/* An accepted type stays libobs's: shutdown frees it once, not deferred. */
static void accepted_type_is_freed_by_libobs(void **state)
{
	(void)state;
	struct test_def *def = new_def();
	assert_true(register_def(def, "test_scripting_register_new", OBS_SOURCE_TYPE_INPUT));
	assert_int_equal(frees, 0);

	pthread_mutex_lock(&def->mutex);
	assert_false(def->reg.registering);
	assert_false(def->reg.refused);
	pthread_mutex_unlock(&def->mutex);

	obs_shutdown();
	assert_int_equal(frees, 1);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(duplicate_id_is_refused_and_left_to_caller, setup, teardown),
		cmocka_unit_test_setup_teardown(unknown_type_is_refused_and_left_to_caller, setup, teardown),
		cmocka_unit_test_setup_teardown(accepted_type_is_freed_by_libobs, setup, teardown),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
