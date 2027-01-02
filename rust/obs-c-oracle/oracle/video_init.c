/* Tier 3 for libobs/obs-video-init.c.h (#6475): the original C and the Rust
 * shims of obs_core::video_init on one fixture.
 *
 * The field adapters are the real ones, included from libobs, so both sides
 * reach the same `struct obs_core` through the same steps: the main canvas
 * reset, the remaining canvases, the graphics thread, the `video_reset`
 * signal, the mix walk under its lock and the join. Every call that leaves the
 * module is a recording double under the name the original used, so the C
 * reference and the Rust adapters land in the same place and the log of
 * effects compares exactly.
 *
 * The mix list is empty — the walk is the lock, the read and the unlock — and
 * the join is a double, so no thread is created and no `video_t`, canvas or
 * signal handler is ever dereferenced; the fixture's canvases and handler only
 * have to be stable addresses.
 *
 * Compared: the effect log of both runs, the two intervals written to the
 * core, the code the initialize returns and `thread_initialized` after the
 * call. Three mutants of the C side (a dropped signal, the two canvas steps
 * swapped, a failed thread hidden) show the probes see the steps they cover. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "libobs/build/libobs.pch.h"

#define VI_LOG 4096

struct vi_case {
	uint32_t fps_num;
	uint32_t fps_den;
	uint32_t main_canvas_ok;
	uint32_t canvases_ok;
	/* `obs_host_create_graphics_thread()`'s answer: 0 created it. */
	int32_t create_thread;
	/* `thread_initialized` before the call; only `stop_video()` reads it. */
	uint32_t thread_initialized;
};

struct vi_fixture {
	struct obs_core core;
	struct obs_canvas canvas;
	struct obs_video_info info;
	/* Stand-in signal handler: compared, never dereferenced. */
	int signals;
	struct vi_case c;
	char log[VI_LOG];
	size_t log_len;
	bool overflow;
};

static _Thread_local struct vi_fixture *vi_current;

static struct vi_fixture *vi_f(void)
{
	return vi_current;
}

static void vi_put(const char *text)
{
	struct vi_fixture *f = vi_f();
	size_t len = strlen(text);
	if (!f)
		return;
	if (f->log_len + len + 2 >= VI_LOG) {
		f->overflow = true;
		return;
	}
	if (f->log_len)
		f->log[f->log_len++] = ' ';
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void vi_put_u(unsigned long long value)
{
	char digits[24];
	size_t at = sizeof(digits) - 1;
	digits[at] = '\0';
	do {
		digits[--at] = (char)('0' + value % 10);
		value /= 10;
	} while (value && at);
	vi_put(digits + at);
}

static void vi_put_i(long long value)
{
	if (value < 0) {
		vi_put("-");
		vi_put_u((unsigned long long)(-(value + 1)) + 1);
	} else {
		vi_put_u((unsigned long long)value);
	}
}

/* The steps that leave the module, in the names the original used. The
 * reference file and the field adapters are both in this unit, so one
 * definition answers both. The mingw build renames every pthread function on
 * the command line (w32-pthreads), so pthread_join is pushed aside first: a
 * bare redefinition of it is -Werror on that leg. */

#pragma push_macro("pthread_join")
#undef pthread_join
#define obs_canvas_reset_video_internal vi_reset_main_canvas
#define restore_canvases vi_restore_canvases
#define obs_host_create_graphics_thread vi_create_graphics_thread
#define signal_handler_signal vi_signal_video_reset
#define pthread_join vi_join
#define obs_init_video oracle_vi_init_video
#define stop_video oracle_vi_stop_video

/* The entry points under names of their own: obs-video-init.h is read by the
 * precompiled header above, before these renames, so including it here would
 * find its guard set and declare nothing (-Wmissing-prototypes). */
int oracle_vi_init_video(struct obs_video_info *ovi);
void oracle_vi_stop_video(void);

/* The doubles' own prototypes: each is defined below, and the ones whose
 * name was renamed at the call site have none from the headers. */
bool vi_reset_main_canvas(obs_canvas_t *canvas, struct obs_video_info *ovi);
bool vi_restore_canvases(void);
int vi_create_graphics_thread(pthread_t *thread, void *param);
bool vi_signal_video_reset(signal_handler_t *handler, const char *signal, calldata_t *params);
int vi_join(pthread_t thread, void **retval);

bool vi_reset_main_canvas(obs_canvas_t *canvas, struct obs_video_info *ovi)
{
	struct vi_fixture *f = vi_f();
	vi_put("main_canvas");
	vi_put(canvas == f->core.data.main_canvas ? "=same" : "=other");
	/* The caller's own struct, unchanged: the intervals come from it. */
	vi_put("fps");
	vi_put_u(ovi->fps_num);
	vi_put("/");
	vi_put_u(ovi->fps_den);
	vi_put(f->c.main_canvas_ok ? "ok" : "fail");
	return f->c.main_canvas_ok != 0;
}

bool vi_restore_canvases(void)
{
	struct vi_fixture *f = vi_f();
	vi_put("canvases");
	vi_put(f->c.canvases_ok ? "ok" : "fail");
	return f->c.canvases_ok != 0;
}

int vi_create_graphics_thread(pthread_t *thread, void *param)
{
	struct vi_fixture *f = vi_f();
	UNUSED_PARAMETER(thread);
	UNUSED_PARAMETER(param);
	vi_put("thread");
	vi_put_i(f->c.create_thread);
	return f->c.create_thread;
}

bool vi_signal_video_reset(signal_handler_t *handler, const char *signal, calldata_t *params)
{
	struct vi_fixture *f = vi_f();
	UNUSED_PARAMETER(params);
	vi_put("signal");
	vi_put(handler == f->core.signals ? "=same" : "=other");
	vi_put(signal);
	return true;
}

int vi_join(pthread_t thread, void **retval)
{
	UNUSED_PARAMETER(thread);
	UNUSED_PARAMETER(retval);
	vi_put("join");
	return 0;
}

#include "libobs/obs-video-init-fields.c.h"
#include "libobs/obs-video-init.c.h"

/* One run: the fixture rebuilt and the trace cleared. */
void oracle_vi_arm(const struct vi_case *c);
void oracle_vi_arm(const struct vi_case *c)
{
	struct vi_fixture *f = vi_current;
	if (f) {
		pthread_mutex_destroy(&f->core.video.mixes_mutex);
		pthread_mutex_destroy(&f->core.video.task_mutex);
		free(f);
	}
	f = calloc(1, sizeof(*f));
	f->c = *c;
	vi_current = f;
	obs = &f->core;
	pthread_mutex_init(&f->core.video.mixes_mutex, NULL);
	pthread_mutex_init(&f->core.video.task_mutex, NULL);

	/* No mix, so the walk is the lock, the read and the unlock. */
	f->core.video.mixes.array = NULL;
	f->core.video.mixes.num = 0;
	f->core.video.mixes.capacity = 0;
	f->core.video.thread_initialized = c->thread_initialized != 0;

	/* Sentinels: a run that does not write them leaves them visible. */
	f->core.video.video_frame_interval_ns = 7;
	f->core.video.video_half_frame_interval_ns = 9;

	f->core.data.main_canvas = &f->canvas;
	f->core.signals = (signal_handler_t *)&f->signals;

	f->info.fps_num = c->fps_num;
	f->info.fps_den = c->fps_den;

	vi_put("arm");
}

void oracle_vi_free(void);
void oracle_vi_free(void)
{
	struct vi_fixture *f = vi_current;
	if (!f)
		return;
	pthread_mutex_destroy(&f->core.video.mixes_mutex);
	free(f);
	vi_current = NULL;
	obs = NULL;
}

/* The caller's `struct obs_video_info`, for the Rust shim's run. */
const struct obs_video_info *oracle_vi_info(void);
const struct obs_video_info *oracle_vi_info(void)
{
	return &vi_f()->info;
}

/* The C original. */
int oracle_vi_init_c(void);
int oracle_vi_init_c(void)
{
	return oracle_vi_init_video(&vi_f()->info);
}

void oracle_vi_stop_c(void);
void oracle_vi_stop_c(void)
{
	oracle_vi_stop_video();
}

/* The same sequence with one thing wrong, so a probe that still passes has
 * stopped looking: 1 drops the signal, 2 restores the canvases before the main
 * one, 3 hides a failed graphics thread. */
int oracle_vi_init_c_mutant(int which);
int oracle_vi_init_c_mutant(int which)
{
	struct vi_fixture *f = vi_f();
	struct obs_video_info *ovi = &f->info;
	struct obs_core_video *video = &obs->video;

	video->video_frame_interval_ns = util_mul_div64(1000000000ULL, ovi->fps_den, ovi->fps_num);
	video->video_half_frame_interval_ns = util_mul_div64(500000000ULL, ovi->fps_den, ovi->fps_num);

	if (which == 2) {
		if (!vi_restore_canvases())
			return OBS_VIDEO_FAIL;
		if (!vi_reset_main_canvas(obs->data.main_canvas, ovi))
			return OBS_VIDEO_FAIL;
	} else {
		if (!vi_reset_main_canvas(obs->data.main_canvas, ovi))
			return OBS_VIDEO_FAIL;
		if (!vi_restore_canvases())
			return OBS_VIDEO_FAIL;
	}

	int errorcode = vi_create_graphics_thread(&video->video_thread, obs);
	if (which != 3 && errorcode != 0)
		return OBS_VIDEO_FAIL;

	video->thread_initialized = true;
	if (which != 1) {
		calldata_t parameters = {0};
		vi_signal_video_reset(obs->signals, "video_reset", &parameters);
	}

	return OBS_VIDEO_SUCCESS;
}

const char *oracle_vi_trace(void);
const char *oracle_vi_trace(void)
{
	return vi_f() ? vi_f()->log : "";
}

bool oracle_vi_overflowed(void);
bool oracle_vi_overflowed(void)
{
	return vi_f() && vi_f()->overflow;
}

uint64_t oracle_vi_frame_interval_ns(void);
uint64_t oracle_vi_frame_interval_ns(void)
{
	return vi_f()->core.video.video_frame_interval_ns;
}

uint64_t oracle_vi_half_frame_interval_ns(void);
uint64_t oracle_vi_half_frame_interval_ns(void)
{
	return vi_f()->core.video.video_half_frame_interval_ns;
}

bool oracle_vi_thread_initialized(void);
bool oracle_vi_thread_initialized(void)
{
	return vi_f()->core.video.thread_initialized;
}

#undef pthread_join
#pragma pop_macro("pthread_join")
