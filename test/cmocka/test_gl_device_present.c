/* The GL device sentinel of the Tier 2 Linux lanes (#6703).
 *
 * The GL device tests (test_effect_destroy, test_source_draw,
 * test_gl_dynamic_texture and the rest) call cmocka's skip() when
 * gs_create() fails, and a cmocka skip exits 0, which CTest reports as
 * Passed. A lane that loses xvfb, xauth or Mesa, or stops running ctest
 * under xvfb-run, would pass them all.
 *
 * This test creates the OpenGL device and enters its context, and exits 77
 * when it can't. Its fragment sets skip_return_code 77, so CTest reports it
 * Skipped, and rust/tools/linux-validate/check_skips.py, whose MUST_RUN
 * names it, fails the lane. It does not use cmocka: skip() is what it
 * replaces. */

#include <stdio.h>
#include <stdlib.h>

#include <obs.h>

int main(void)
{
	const char *display = getenv("DISPLAY");
	const char *wayland = getenv("WAYLAND_DISPLAY");
	graphics_t *graphics = NULL;

	int ret = gs_create(&graphics, GRAPHICS_MODULE_PATH, 0);
	if (ret != GS_SUCCESS) {
		fprintf(stderr, "gs_create(%s) failed: %d (DISPLAY=%s, WAYLAND_DISPLAY=%s)\n", GRAPHICS_MODULE_PATH,
			ret, display ? display : "(unset)", wayland ? wayland : "(unset)");
		fprintf(stderr, "no OpenGL device: every GL device test skipped as a pass\n");
		return 77;
	}

	gs_enter_context(graphics);
	printf("OpenGL device: %s\n", gs_get_device_name());
	gs_leave_context();
	gs_destroy(graphics);
	return 0;
}
