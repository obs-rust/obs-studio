/* C-source characterization before the separate Rust swap. The core is
 * required; no graphics device, video thread or OBS startup is needed. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <string.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

static struct obs_core core;
static struct obs_core *current_core = &core;
static struct obs_canvas canvas;
static struct obs_weak_canvas control;
static struct obs_core_video_mix mix;
static unsigned char video_token;

/* Compile the real extracted body against controlled, initialized state.
 * video_t has no general reference count; pin the canvas reference counts
 * and every byte of the borrowed state instead of inventing ownership. */
video_t *characterized_obs_get_video(void);
#define obs current_core
#define obs_get_video characterized_obs_get_video
#include "libobs/obs-get-video.c.h"
#undef obs_get_video
#undef obs

static int setup(void **state)
{
	(void)state;
	memset(&core, 0, sizeof(core));
	memset(&canvas, 0, sizeof(canvas));
	memset(&control, 0, sizeof(control));
	memset(&mix, 0, sizeof(mix));
	control.canvas = &canvas;
	control.ref.refs = 17;
	control.ref.weak_refs = 23;
	canvas.context.control = (struct obs_weak_object *)&control;
	core.data.main_canvas = &canvas;
	return 0;
}

static void main_canvas_mix_borrows_current_video(void **state)
{
	(void)state;
	canvas.mix = &mix;
	mix.video = (video_t *)&video_token;
	struct obs_core core_before;
	struct obs_canvas canvas_before;
	struct obs_weak_canvas control_before;
	struct obs_core_video_mix mix_before;
	memcpy(&core_before, &core, sizeof(core));
	memcpy(&canvas_before, &canvas, sizeof(canvas));
	memcpy(&control_before, &control, sizeof(control));
	memcpy(&mix_before, &mix, sizeof(mix));
	assert_ptr_equal(characterized_obs_get_video(), mix.video);
	assert_ptr_equal(characterized_obs_get_video(), mix.video);
	assert_int_equal(control.ref.refs, 17);
	assert_int_equal(control.ref.weak_refs, 23);
	assert_memory_equal(&core, &core_before, sizeof(core));
	assert_memory_equal(&canvas, &canvas_before, sizeof(canvas));
	assert_memory_equal(&control, &control_before, sizeof(control));
	assert_memory_equal(&mix, &mix_before, sizeof(mix));
	assert_int_equal(video_token, 0);
}

static void null_main_canvas_returns_null(void **state)
{
	(void)state;
	core.data.main_canvas = NULL;
	assert_null(characterized_obs_get_video());
}

static void main_canvas_without_mix_returns_null(void **state)
{
	(void)state;
	assert_null(canvas.mix);
	assert_null(characterized_obs_get_video());
	assert_int_equal(control.ref.refs, 17);
	assert_int_equal(control.ref.weak_refs, 23);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup(main_canvas_mix_borrows_current_video, setup),
		cmocka_unit_test_setup(null_main_canvas_returns_null, setup),
		cmocka_unit_test_setup(main_canvas_without_mix_returns_null, setup),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
