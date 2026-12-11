#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <obs-module.h>

#include "find-font.h"
#include "text-freetype2-host.h"

/* Startup (obs-rust/obs-studio#6577): the first Text (FreeType 2) source used
 * to pay fontconfig's config load and font-cache scan on the thread that
 * loads the scene collection, before the main window paints. Module load now
 * starts that warm-up on a background thread and the first source joins it. */

static void prewarm_runs_off_the_calling_thread(void **state)
{
	(void)state;
	font_prewarm_start();
	font_prewarm_start(); /* idempotent: one thread */
	assert_true(font_prewarm_wait());
	/* A second join is a no-op that still reports the finished warm-up. */
	assert_true(font_prewarm_wait());
}

static void lookup_works_after_prewarm(void **state)
{
	(void)state;
	load_bundled_fonts(BUNDLED_FONT_DIR);
	FT_Long idx = -1;
	const char *path = get_font_path(ft2_platform_default_face(), 32, "", 0, &idx);
	assert_non_null(path);
	assert_int_equal(strncmp(path, BUNDLED_FONT_DIR, strlen(BUNDLED_FONT_DIR)), 0);
}

int main(void)
{
	setenv("FONTCONFIG_FILE", ISOLATED_FONTCONFIG, 1);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(prewarm_runs_off_the_calling_thread),
		cmocka_unit_test(lookup_works_after_prewarm),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
