/* A filter without a name must not crash the by-name lookup (#6485).
 *
 * obs_source_create_private() with a NULL name keeps a NULL context.name
 * (dup_name() returns NULL for a private source without a name), and
 * obs_source_filter_add() attaches such a filter. obs_source_get_filter_by_name()
 * then compared every filter's name with strcmp() without checking it for
 * NULL, so any lookup on that parent read address 0: before a later match, or
 * when nothing matched. Only plugin code creates an unnamed filter, but
 * obs-websocket and the Filters dialog look filters up by name on any source.
 *
 * An unnamed filter never matches a name. The named filter attached after it
 * is still found, a name nobody has returns NULL, and the filter is still
 * attached afterwards. Needs no video; obs_startup() needs a display on
 * Linux, so the case skips without one. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs.h>

#define BOX_ID "filter_null_name_box"
#define PASS_ID "filter_null_name_pass"

static bool obs_up;

static const char *type_name(void *unused)
{
	(void)unused;
	return "filter null name";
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

static void register_types(void)
{
	struct obs_source_info box = {
		.id = BOX_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = type_name,
		.create = data_create,
		.destroy = data_destroy,
	};
	struct obs_source_info pass = {
		.id = PASS_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = type_name,
		.create = data_create,
		.destroy = data_destroy,
	};
	obs_register_source(&box);
	obs_register_source(&pass);
}

static void lookup_skips_a_filter_without_a_name(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *box = obs_source_create(BOX_ID, "box", NULL, NULL);
	obs_source_t *unnamed = obs_source_create_private(PASS_ID, NULL, NULL);
	obs_source_t *named = obs_source_create_private(PASS_ID, "named", NULL);
	assert_non_null(box);
	assert_non_null(unnamed);
	assert_non_null(named);
	assert_null(obs_source_get_name(unnamed));

	/* The unnamed filter is first in the chain, so the lookup reaches it
	 * before any later match. */
	obs_source_filter_add(box, unnamed);
	obs_source_filter_add(box, named);

	obs_source_t *found = obs_source_get_filter_by_name(box, "named");
	assert_ptr_equal(found, named);
	obs_source_release(found);

	assert_null(obs_source_get_filter_by_name(box, "missing"));

	/* Still attached, and still unnamed. */
	obs_source_filter_remove(box, unnamed);
	obs_source_filter_remove(box, named);

	obs_source_release(unnamed);
	obs_source_release(named);
	obs_source_release(box);
}

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (obs_up)
		register_types();
	else
		fprintf(stderr, "obs_startup failed (no display?), skipping\n");
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(lookup_skips_a_filter_without_a_name),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
