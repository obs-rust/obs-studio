/* Characterize obs_hotkeys_background_clear_shortcuts before its Rust swap
 * (#7011): on an isolated background struct, every trigger string is freed
 * once, entries without a trigger are skipped, and the array is emptied
 * without releasing its storage, so the next set_shortcuts reuses it. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#ifndef HOTKEY_BACKGROUND_CLEAR_SHORTCUTS_EXTERNAL
#include "libobs/obs-hotkey-background-clear-shortcuts.c.h"
#endif

static void add_shortcut(struct obs_hotkeys_background *background, obs_key_t key, const char *trigger, bool bound)
{
	struct obs_hotkey_background_shortcut *shortcut = da_push_back_new(background->shortcuts);
	shortcut->combo.key = key;
	shortcut->trigger = trigger ? bstrdup(trigger) : NULL;
	shortcut->bound = bound;
}

static void frees_every_trigger_and_keeps_storage(void **unused)
{
	(void)unused;
	struct obs_hotkeys_background background;
	memset(&background, 0, sizeof(background));
	background.state = OBS_HOTKEYS_BACKGROUND_ACTIVE;
	background.flags = 0xa5a5u;
	const char *app_id = "com.obsproject.Studio";
	background.app_id = app_id;

	long start = bnum_allocs();
	add_shortcut(&background, OBS_KEY_A, "CTRL+a", true);
	add_shortcut(&background, OBS_KEY_B, NULL, false);
	add_shortcut(&background, OBS_KEY_C, "", true);
	add_shortcut(&background, OBS_KEY_D, "ALT+SHIFT+d", false);
	assert_int_equal(background.shortcuts.num, 4);

	struct obs_hotkey_background_shortcut *array = background.shortcuts.array;
	size_t capacity = background.shortcuts.capacity;
	/* The array itself is the one allocation left once the triggers go. */
	long with_storage = start + 1;
	assert_int_equal(bnum_allocs(), with_storage + 3);

	obs_hotkeys_background_clear_shortcuts(&background);

	assert_int_equal(bnum_allocs(), with_storage);
	assert_int_equal(background.shortcuts.num, 0);
	assert_ptr_equal(background.shortcuts.array, array);
	assert_int_equal(background.shortcuts.capacity, capacity);
	/* The rest of the background state is left alone. */
	assert_int_equal(background.state, OBS_HOTKEYS_BACKGROUND_ACTIVE);
	assert_int_equal(background.flags, 0xa5a5u);
	assert_ptr_equal(background.app_id, app_id);

	/* A second clear on the emptied array frees nothing more. */
	obs_hotkeys_background_clear_shortcuts(&background);
	assert_int_equal(bnum_allocs(), with_storage);
	assert_int_equal(background.shortcuts.num, 0);
	assert_ptr_equal(background.shortcuts.array, array);

	/* The kept storage is reused by the next fill. */
	add_shortcut(&background, OBS_KEY_E, "e", true);
	assert_ptr_equal(background.shortcuts.array, array);
	obs_hotkeys_background_clear_shortcuts(&background);

	da_free(background.shortcuts);
	assert_int_equal(bnum_allocs(), start);
}

static void clears_a_never_filled_array(void **unused)
{
	(void)unused;
	struct obs_hotkeys_background background;
	memset(&background, 0, sizeof(background));
	long start = bnum_allocs();

	obs_hotkeys_background_clear_shortcuts(&background);

	assert_int_equal(bnum_allocs(), start);
	assert_int_equal(background.shortcuts.num, 0);
	assert_null(background.shortcuts.array);
	assert_int_equal(background.shortcuts.capacity, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(frees_every_trigger_and_keeps_storage),
		cmocka_unit_test(clears_a_never_filled_array),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
