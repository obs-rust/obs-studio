/* Tier 3 for libobs/obs-video-reset.c.h (#6469): the original C and the Rust
 * shims of obs_core::video_reset on one fixture.
 *
 * The field adapters are the real ones, included from libobs, so both sides
 * reach the same `struct obs_core` through the same five steps, the graphics
 * field and the `core_video_release` signal. The five steps are `static` in
 * obs.c.h and have no meaning without a device, so they are recording doubles
 * here; `obs_free_canvas_mixes()` is C (obs-canvas.c.h) and is a double for the
 * same reason. The six re-pointing helpers are the Rust exports of #6468, run
 * over an empty fixture: no mixes, canvases, outputs or encoders, so they have
 * nothing to do and the run is this module's sequence. Their own bodies and
 * order are #6468's Tier 3 and this module's Tier 1.
 *
 * Compared: the effect log of both runs (every step in order, with the code
 * each answers), the two blog() lines with their level and text, the code the
 * reset returns, and the caller's struct after the alignment. Three mutants of
 * the C side (a dropped signal, two steps swapped, a failure hidden) show the
 * probes see the steps they cover. */
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>

#include "libobs/build/libobs.pch.h"

#define VR_LOG 4096

/* The #6468 fixture owns `obs`; its empty arm gives this module a core with no
 * mixes, canvases, outputs or encoders. */
extern struct obs_core *obs;

/* An empty #6468 fixture (oracle/video_reset_repoint.c). */
void oracle_rp_arm_empty(void);

/* `outputs_starting()` reads #6468's empty fixture here, which holds no
 * output, so the starting gate always answers false and is not a case. */
struct vr_case {
	uint32_t core_present;
	uint32_t video_active;
	uint32_t graphics_present;
	int32_t init_graphics;
	int32_t init_video;
	uint32_t base_width;
	uint32_t base_height;
	uint32_t output_width;
	uint32_t output_height;
	uint32_t fps_num;
	uint32_t fps_den;
	int32_t format;
	int32_t colorspace;
	int32_t range;
	int32_t scale_type;
};

struct vr_fixture {
	struct obs_video_info info;
	struct vr_case c;
	char log[VR_LOG];
	size_t log_len;
	bool overflow;
	bool armed;
};

static _Thread_local struct vr_fixture *vr_current;

static struct vr_fixture *vr_f(void)
{
	return vr_current;
}

static void vr_put(const char *text)
{
	struct vr_fixture *f = vr_f();
	size_t len = strlen(text);
	/* The log handler is the process's: a line from another thread, or from
	 * after the fixture is gone, is not this run's. */
	if (!f)
		return;
	if (f->log_len + len + 2 >= VR_LOG) {
		f->overflow = true;
		return;
	}
	if (f->log_len)
		f->log[f->log_len++] = ' ';
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void vr_put_i(long long value)
{
	char digits[24];
	size_t at = sizeof(digits) - 1;
	digits[at] = '\0';
	if (value < 0) {
		vr_put("-");
		value = -value;
	}
	do {
		digits[--at] = (char)('0' + value % 10);
		value /= 10;
	} while (value && at);
	vr_put(digits + at);
}

/* One blog() line: its level and the text it rendered, in quotes, so the
 * settings block's newlines stay inside one entry. */
static void vr_log_line(int level, const char *format, va_list args, void *param)
{
	char text[1024];
	UNUSED_PARAMETER(param);
#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wformat-nonliteral"
#endif
	vsnprintf(text, sizeof(text), format, args);
#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
	vr_put("blog");
	vr_put_i(level);
	vr_put("\"");
	vr_put(text);
	vr_put("\"");
}

/* The precompiled header declares the real obs_init_video(), stop_video()
 * (#6475), obs_free_video(), obs_free_graphics() (#6478) and obs_init_graphics()
 * (#7183); the doubles below carry the same names, which MSVC reports as an
 * extern-to-static redefinition (C4211) and /WX turns into an error. Give the
 * doubles their own names and let the moved C and the adapters reach them
 * through these: the macros stand for exactly the five steps those headers
 * name. */
#define obs_init_video vr_init_video
#define stop_video vr_stop_video
#define obs_free_video vr_free_video
#define obs_free_graphics vr_free_graphics
#define obs_init_graphics vr_init_graphics

/* The graphics field the steps write: only its nullness is ever read. */
static int vr_graphics_marker;

static int obs_init_graphics(struct obs_video_info *ovi)
{
	UNUSED_PARAMETER(ovi);
	vr_put("init_graphics");
	vr_put_i(vr_f()->c.init_graphics);
	if (vr_f()->c.init_graphics == OBS_VIDEO_SUCCESS)
		obs->video.graphics = (graphics_t *)&vr_graphics_marker;
	return vr_f()->c.init_graphics;
}

static void obs_free_graphics(void)
{
	vr_put("free_graphics");
}

static void stop_video(void)
{
	vr_put("stop_video");
}

/* obs-canvas.c.h's, which is C and not in this link. */
void obs_free_canvas_mixes(void);
void obs_free_canvas_mixes(void)
{
	vr_put("free_canvas_mixes");
}

static void obs_free_video(void)
{
	vr_put("free_video");
}

static int obs_init_video(struct obs_video_info *ovi)
{
	vr_put("init_video");
	vr_put_i(vr_f()->c.init_video);
	/* The video sees the aligned size and the caller's own interval. */
	vr_put("size");
	vr_put_i(ovi->output_width);
	vr_put_i(ovi->output_height);
	return vr_f()->c.init_video;
}

#include "libobs/obs-video-reset-fields.c.h"

/* The Rust export #6468's shim provides (`obs-video-reset-repoint.c.h`'s
 * `static` original has no prototype outside obs.c.h). */
bool outputs_starting(void);

/* The two entry points under names of their own, so the oracle's copies do not
 * collide with the Rust exports. */
#define obs_reset_video oracle_vr_reset_video
#define obs_reset_video_internal oracle_vr_reset_video_internal

/* Prototype for -Wmissing-prototypes: the entry point is global, and the
 * include's declaration carries the original name. */
int obs_reset_video(struct obs_video_info *ovi);

#include "libobs/obs-video-reset.c.h"

#undef obs_reset_video
#undef obs_reset_video_internal
#undef obs_init_video
#undef stop_video
#undef obs_free_video
#undef obs_free_graphics
#undef obs_init_graphics

/* The signal's own observer: a connected proc is what makes the step visible
 * in both runs. */
static void vr_on_core_video_release(void *param, calldata_t *params)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(params);
	vr_put("signal");
}

/* The core's own signal (`obs.c.h`'s `"void core_video_release()"`), declared
 * so the observer can connect, and connected to a proc, so the step is the
 * one thing both runs can see. */
static signal_handler_t *vr_signals(void)
{
	static signal_handler_t *handler;
	if (!handler) {
		handler = signal_handler_create();
		if (handler) {
			signal_handler_add(handler, "void core_video_release()");
			signal_handler_connect(handler, "core_video_release", vr_on_core_video_release, NULL);
		}
	}
	return handler;
}

/* The video-active port's own fixture (oracle/video_active.c): the reset's
 * second gate asks it, and its adapters read that fixture, not this one.
 * The starting gate walks the core's own output list, which the fixture below
 * leaves empty. */
void oracle_video_active_arm_one(long raw_count);
void oracle_rp_arm_no_outputs(void);

/* One run: the fixture rebuilt, the trace cleared, the log handler armed on
 * this thread. */
void oracle_vr_arm(const struct vr_case *c);
void oracle_vr_arm(const struct vr_case *c)
{
	struct vr_fixture *f = vr_current;
	if (f)
		free(f);
	f = calloc(1, sizeof(*f));
	f->c = *c;
	vr_current = f;

	/* One listed mix with a raw count above zero is a video in use, and the
	 * core's output list stays empty. */
	oracle_video_active_arm_one(c->video_active ? 3 : 0);
	oracle_rp_arm_no_outputs();
	if (!c->core_present)
		obs = NULL;
	if (obs) {
		obs->signals = vr_signals();
		obs->video.graphics = c->graphics_present ? (graphics_t *)&vr_graphics_marker : NULL;
	}

	f->info.base_width = c->base_width;
	f->info.base_height = c->base_height;
	f->info.output_width = c->output_width;
	f->info.output_height = c->output_height;
	f->info.fps_num = c->fps_num;
	f->info.fps_den = c->fps_den;
	f->info.output_format = (enum video_format)c->format;
	f->info.colorspace = (enum video_colorspace)c->colorspace;
	f->info.range = (enum video_range_type)c->range;
	f->info.scale_type = (enum obs_scale_type)c->scale_type;

	base_set_log_handler(vr_log_line, NULL);
	f->armed = true;
	vr_put("arm");
}

/* `oracle_vr_free` is source_video_render.c's, so this unit's teardown has a
 * name of its own. */
void oracle_vr_reset_free(void);
void oracle_vr_reset_free(void)
{
	if (vr_current) {
		free(vr_current);
		vr_current = NULL;
	}
	base_set_log_handler(NULL, NULL);
}

/* The caller's `struct obs_video_info`, for the Rust shim's run. */
const struct obs_video_info *oracle_vr_info(void);
const struct obs_video_info *oracle_vr_info(void)
{
	return &vr_f()->info;
}

/* The C original. */
int oracle_vr_reset_c(void);
int oracle_vr_reset_c(void)
{
	return oracle_vr_reset_video(&vr_f()->info);
}

/* The C original with no caller struct: the gates before the output-size gate
 * refuse, so it is never read. */
int oracle_vr_reset_c_null(void);
int oracle_vr_reset_c_null(void)
{
	return oracle_vr_reset_video(NULL);
}

/* The same sequence with one thing wrong, so a probe that still passes has
 * stopped looking: 1 drops the signal step, 2 frees the video before the
 * mixes, 3 hides a failing initialize. */
int oracle_vr_reset_c_mutant(int which);
int oracle_vr_reset_c_mutant(int which)
{
	struct vr_fixture *f = vr_f();
	struct obs_video_info *ovi = &f->info;
	struct freed_video *freed;
	size_t num_freed;
	struct unbound_encoder *unbound;
	size_t num_unbound;

	/* No marker of its own: what the mutant changes must be the only
	 * difference the probes see. */
	collect_mix_videos(&freed, &num_freed);
	if (which != 1)
		obs_video_reset_signal_core_video_release();
	unbind_encoders(freed, num_freed, &unbound, &num_unbound);
	obs_video_reset_stop_video();
	if (which == 2)
		obs_video_reset_free_video();
	obs_free_canvas_mixes();
	if (which != 2)
		obs_video_reset_free_video();

	int ret = oracle_vr_reset_video_internal(ovi);

	repoint_outputs(freed, num_freed);
	rebind_encoders(unbound, num_unbound);
	release_freed_videos(freed, num_freed);
	if (which == 3)
		ret = OBS_VIDEO_SUCCESS;
	return ret;
}

const char *oracle_vr_trace(void);
const char *oracle_vr_trace(void)
{
	return vr_f()->log;
}

bool oracle_vr_overflowed(void);
bool oracle_vr_overflowed(void)
{
	return vr_f()->overflow;
}

uint32_t oracle_vr_output_width(void);
uint32_t oracle_vr_output_width(void)
{
	return vr_f()->info.output_width;
}

uint32_t oracle_vr_output_height(void);
uint32_t oracle_vr_output_height(void)
{
	return vr_f()->info.output_height;
}

/* Whether the run let go of the reset mutex (#6495). It is recursive, so only
 * another thread than the run's can tell. */
bool oracle_vr_reset_unlocked(void);
bool oracle_vr_reset_unlocked(void)
{
	if (!obs)
		return true;
	if (pthread_mutex_trylock(&obs->video.reset_mutex) != 0)
		return false;
	pthread_mutex_unlock(&obs->video.reset_mutex);
	return true;
}

/* Whether the run left a device behind: the steps' only state change. */
bool oracle_vr_graphics_present(void);
bool oracle_vr_graphics_present(void)
{
	return obs && obs->video.graphics != NULL;
}
