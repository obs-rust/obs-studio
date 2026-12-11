/* obs_get_source_by_uuid() and obs_get_canvas_by_uuid() look a context up by
 * its UUID string. Both go through get_context_by_uuid(), which hashed and
 * compared exactly UUID_STR_LENGTH (36) bytes of the caller's string without
 * checking its length (#6483):
 *
 *   - a shorter string was read past its end (an ASan heap-buffer-overflow,
 *     the nightly asan test_scene_transform_states failure);
 *   - a longer string whose first 36 bytes are a live UUID found that
 *     context, so "<uuid>junk" named a source it is not the UUID of;
 *   - NULL was dereferenced once the table held any entry.
 *
 * Only a string of exactly 36 bytes can be a context's UUID, the rule
 * obs_context_data_init() already applies when it takes a UUID. The strings
 * here are heap copies of exactly their own length, so ASan sees any read
 * past them.
 *
 * Public API only, so it runs against libobs, the hybrid libobs and
 * libobs-c-reference. obs_startup() needs a display on Linux; without one
 * the cases skip. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>

#define UUID_LEN 36

struct fixture {
	obs_source_t *source;
	obs_canvas_t *canvas;
};

static const char *lookup_name(void *unused)
{
	(void)unused;
	return "UUID lookup length fixture";
}

static void *lookup_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void lookup_destroy(void *data)
{
	(void)data;
}

static int setup(void **state)
{
	static struct fixture f;
	f = (struct fixture){0};
	*state = &f;
	if (!obs_startup("en-US", NULL, NULL))
		return 0;
	struct obs_source_info info = {
		.id = "uuid_lookup_length_input",
		.type = OBS_SOURCE_TYPE_INPUT,
		.get_name = lookup_name,
		.create = lookup_create,
		.destroy = lookup_destroy,
	};
	obs_register_source(&info);
	f.source = obs_source_create("uuid_lookup_length_input", "uuid lookup length", NULL, NULL);
	f.canvas = obs_canvas_create("uuid lookup length", NULL, 0);
	return 0;
}

static int teardown(void **state)
{
	struct fixture *f = *state;
	if (!obs_initialized())
		return 0;
	if (f->canvas) {
		obs_canvas_remove(f->canvas);
		obs_canvas_release(f->canvas);
	}
	obs_source_release(f->source);
	obs_wait_for_destroy_queue();
	obs_shutdown();
	return 0;
}

#define REQUIRE_OBS()                                                              \
	do {                                                                       \
		if (!obs_initialized()) {                                          \
			fprintf(stderr, "skipped: obs_startup failed (no display?)\n"); \
			skip();                                                    \
		}                                                                  \
	} while (0)

/* A heap string of exactly `len` bytes (plus its NUL): the first
 * min(len, 36) bytes of `uuid`, padded with 'x'. */
static char *uuid_of_length(const char *uuid, size_t len)
{
	char *s = malloc(len + 1);
	assert_non_null(s);
	for (size_t i = 0; i < len; i++)
		s[i] = i < UUID_LEN ? uuid[i] : 'x';
	s[len] = '\0';
	return s;
}

static void source_by_exact_uuid(void **state)
{
	REQUIRE_OBS();
	struct fixture *f = *state;
	assert_non_null(f->source);
	const char *uuid = obs_source_get_uuid(f->source);
	assert_int_equal(strlen(uuid), UUID_LEN);

	char *copy = uuid_of_length(uuid, UUID_LEN);
	obs_source_t *found = obs_get_source_by_uuid(copy);
	free(copy);
	assert_ptr_equal(found, f->source);
	obs_source_release(found);
}

static void source_by_wrong_length_uuid(void **state)
{
	REQUIRE_OBS();
	struct fixture *f = *state;
	assert_non_null(f->source);
	const char *uuid = obs_source_get_uuid(f->source);

	static const size_t lengths[] = {0, 1, 18, UUID_LEN - 1, UUID_LEN + 1, UUID_LEN + 4};
	for (size_t i = 0; i < sizeof(lengths) / sizeof(lengths[0]); i++) {
		char *s = uuid_of_length(uuid, lengths[i]);
		obs_source_t *found = obs_get_source_by_uuid(s);
		if (found) {
			fprintf(stderr, "obs_get_source_by_uuid(\"%s\") (%zu bytes) found a source\n", s, lengths[i]);
			obs_source_release(found);
		}
		free(s);
		assert_null(found);
	}
	assert_null(obs_get_source_by_uuid(NULL));
}

static void canvas_by_exact_uuid(void **state)
{
	REQUIRE_OBS();
	struct fixture *f = *state;
	assert_non_null(f->canvas);
	const char *uuid = obs_canvas_get_uuid(f->canvas);
	assert_int_equal(strlen(uuid), UUID_LEN);

	char *copy = uuid_of_length(uuid, UUID_LEN);
	obs_canvas_t *found = obs_get_canvas_by_uuid(copy);
	free(copy);
	assert_ptr_equal(found, f->canvas);
	obs_canvas_release(found);
}

static void canvas_by_wrong_length_uuid(void **state)
{
	REQUIRE_OBS();
	struct fixture *f = *state;
	assert_non_null(f->canvas);
	const char *uuid = obs_canvas_get_uuid(f->canvas);

	static const size_t lengths[] = {0, 1, 18, UUID_LEN - 1, UUID_LEN + 1, UUID_LEN + 4};
	for (size_t i = 0; i < sizeof(lengths) / sizeof(lengths[0]); i++) {
		char *s = uuid_of_length(uuid, lengths[i]);
		obs_canvas_t *found = obs_get_canvas_by_uuid(s);
		if (found) {
			fprintf(stderr, "obs_get_canvas_by_uuid(\"%s\") (%zu bytes) found a canvas\n", s, lengths[i]);
			obs_canvas_release(found);
		}
		free(s);
		assert_null(found);
	}
	assert_null(obs_get_canvas_by_uuid(NULL));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(source_by_exact_uuid, setup, teardown),
		cmocka_unit_test_setup_teardown(source_by_wrong_length_uuid, setup, teardown),
		cmocka_unit_test_setup_teardown(canvas_by_exact_uuid, setup, teardown),
		cmocka_unit_test_setup_teardown(canvas_by_wrong_length_uuid, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
