/* A canvas removed by one thread while another uses it (#7747).
 *
 * obs_canvas_remove() writes the canvas's flags while the other thread's
 * calls read them: scenes entering and leaving the canvas, renames, channel
 * changes, and the flag getters. For ThreadSanitizer, which reports a plain
 * read or write there. The test itself checks that the other thread sees the
 * removed flag, once and for good, and that no other flag changes. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <obs.h>
#include <util/threading.h>

#define ROUNDS 100
#define REMOVED_BIT (1u << 31)

struct user {
	obs_canvas_t *canvas;
	os_event_t *start;
	uint32_t flags;
	unsigned wrong;
};

static int setup(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_wait_for_destroy_queue();
	obs_shutdown();
	return 0;
}

static void *use_canvas(void *param)
{
	struct user *user = param;
	bool removed = false;
	os_event_signal(user->start);
	/* A few turns after the removal too, so every call sees both states. */
	for (int left = 3; left > 0; left -= removed) {
		uint32_t flags = obs_canvas_get_flags(user->canvas);
		if ((flags & ~REMOVED_BIT) != user->flags || (removed && !(flags & REMOVED_BIT)))
			user->wrong++;
		removed = flags & REMOVED_BIT;
		if (removed && !obs_canvas_removed(user->canvas))
			user->wrong++;

		obs_scene_t *scene = obs_canvas_scene_create(user->canvas, "scene");
		if (!scene) {
			user->wrong++;
			break;
		}
		obs_source_set_name(obs_scene_get_source(scene), "renamed scene");
		obs_canvas_set_channel(user->canvas, 0, obs_scene_get_source(scene));
		obs_canvas_set_channel(user->canvas, 0, NULL);
		obs_canvas_set_name(user->canvas, removed ? "removed" : "used");
		obs_source_remove(obs_scene_get_source(scene));
		obs_scene_release(scene);
	}
	return NULL;
}

static void remove_while_used(uint32_t flags)
{
	for (int round = 0; round < ROUNDS; round++) {
		struct user user = {.flags = flags};
		user.canvas = obs_canvas_create("canvas", NULL, flags);
		assert_non_null(user.canvas);
		assert_int_equal(os_event_init(&user.start, OS_EVENT_TYPE_MANUAL), 0);
		pthread_t thread;
		assert_int_equal(pthread_create(&thread, NULL, use_canvas, &user), 0);
		os_event_wait(user.start);

		obs_canvas_remove(user.canvas);

		pthread_join(thread, NULL);
		os_event_destroy(user.start);
		assert_int_equal(user.wrong, 0);
		assert_int_equal(obs_canvas_get_flags(user.canvas), flags | REMOVED_BIT);
		obs_canvas_release(user.canvas);
		obs_wait_for_destroy_queue();
	}
}

static void program_canvas(void **state)
{
	(void)state;
	remove_while_used(PROGRAM);
}

/* The canvas holds a reference to each of its scenes. */
static void scene_ref_canvas(void **state)
{
	(void)state;
	remove_while_used(SCENE_REF);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(program_canvas, setup, teardown),
		cmocka_unit_test_setup_teardown(scene_ref_canvas, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
