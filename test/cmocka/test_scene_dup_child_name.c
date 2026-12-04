/* Duplicating a scene names each copied source after the original: the copy
 * of "A" asks libobs for "A", and libobs makes the taken name unique, so the
 * copy is "A 2". Before, a public copy was created with no name and appeared
 * in the Sources list as "__unnamed0000", "__unnamed0001", ...
 * (obsproject/obs-studio#14149). A private copy keeps the name exactly and
 * stays private, as before.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_dup_child_name_input"
#define SKIP 77

static void quiet_log(int level, const char *format, va_list args, void *data)
{
	(void)level;
	(void)format;
	(void)args;
	(void)data;
}

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "dup child name input";
}

static void *data_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void data_destroy(void *data)
{
	(void)data;
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

static bool first_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	*(obs_sceneitem_t **)param = item;
	return false;
}

/* The source of the scene's first item, or NULL for an empty scene. */
static obs_source_t *first_item_source(obs_scene_t *scene)
{
	obs_sceneitem_t *item = NULL;
	obs_scene_enum_items(scene, first_item, &item);
	return item ? obs_sceneitem_get_source(item) : NULL;
}

/* The canvas holds a public scene until it is removed, which would keep its
 * input alive (and its name taken) into the next case. */
static void release_copy(obs_scene_t *copy)
{
	obs_source_remove(obs_scene_get_source(copy));
	obs_scene_release(copy);
	drain();
}

/* Scene "S" with input "A"; duplicate it and check the copied source's name,
 * that the original keeps "A", and that a public copy can be found by name. */
static void check_child_name(enum obs_scene_duplicate_type type, const char *want, const char *what)
{
	obs_scene_t *scene = obs_scene_create("S");
	assert_non_null(scene);
	obs_source_t *input = obs_source_create(INPUT_ID, "A", NULL, NULL);
	assert_non_null(input);
	assert_non_null(obs_scene_add(scene, input));
	obs_source_release(input);

	bool make_private = type == OBS_SCENE_DUP_PRIVATE_REFS || type == OBS_SCENE_DUP_PRIVATE_COPY;
	obs_scene_t *dup = obs_scene_duplicate(scene, make_private ? "S" : "S copy", type);
	assert_non_null(dup);
	obs_source_t *copy = first_item_source(dup);
	if (!copy) {
		fprintf(stderr, "%s: the copy lacks the input\n", what);
		goto fail;
	}

	const char *got = obs_source_get_name(copy);
	if (!got || strcmp(got, want) != 0) {
		fprintf(stderr, "%s: the copied input is named '%s', expected '%s'\n", what, got ? got : "(null)",
			want);
		goto fail;
	}
	const char *orig = obs_source_get_name(first_item_source(scene));
	if (!orig || strcmp(orig, "A") != 0) {
		fprintf(stderr, "%s: the original input was renamed to '%s'\n", what, orig ? orig : "(null)");
		goto fail;
	}
	if (!make_private) {
		obs_source_t *by_name = obs_get_source_by_name(want);
		if (by_name != copy) {
			fprintf(stderr, "%s: looking up '%s' does not find the copied input\n", what, want);
			obs_source_release(by_name);
			goto fail;
		}
		obs_source_release(by_name);
	} else {
		/* A private copy is not in the context: "A" is still the
		 * original, and the copy is a different source. */
		obs_source_t *by_name = obs_get_source_by_name("A");
		if (by_name == copy) {
			fprintf(stderr, "%s: the private copy is listed as 'A'\n", what);
			obs_source_release(by_name);
			goto fail;
		}
		obs_source_release(by_name);
	}

	release_copy(dup);
	release_copy(scene);
	return;

fail:
	release_copy(dup);
	release_copy(scene);
	fail();
}

static void public_copy_names_the_child(void **state)
{
	(void)state;
	check_child_name(OBS_SCENE_DUP_COPY, "A 2", "OBS_SCENE_DUP_COPY");
}

static void private_copy_keeps_the_child_name(void **state)
{
	(void)state;
	check_child_name(OBS_SCENE_DUP_PRIVATE_COPY, "A", "OBS_SCENE_DUP_PRIVATE_COPY");
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = input_name,
		.create = data_create,
		.destroy = data_destroy,
	};
	obs_register_source(&input);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	drain();
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(public_copy_names_the_child),
		cmocka_unit_test(private_copy_keeps_the_child_name),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
