/* Test-only oracle: the extracted libobs/obs-view-detach-outputs.c.h (the
 * original obs_view_detach_outputs(), renamed) and the real-named field
 * adapters of obs-view-detach-outputs-fields.c.h over one recording fixture
 * core (#7366). The Rust shim (obs_core::view::detach_outputs) and the
 * original run on the same fixture, so a C run and a Rust run give
 * comparable traces, output lists and untouched-bytes reports.
 *
 * The fixture is the core: a mix list, an outputs list, an encoders list,
 * three mutexes with no pthread behind them, and four video pointers plus a
 * foreign one, all distinct addresses never dereferenced. Every lock, unlock, bad lock and
 * bad unlock becomes a trace step through oracle_view_trace, so the trace
 * shows the lock order a side used; the fixture's own lock flags catch a
 * nesting the trace alone would only order differently. `untouched` fails
 * when a side writes anything but an output's video field (compared byte for
 * byte against a copy of the armed fixture).
 *
 * One fixture per run (heap, thread-local), armed by oracle_vd_arm and
 * closed by oracle_vd_finish: tests run in parallel threads. The mix mirror
 * (oracle_vd_mix_reset/added, called from oracle/view.c's doubles) fills a
 * per-thread spare, which the adapters reach when no run is armed.
 */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include "encoder_fps_override.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define VD_MIXES 16
#define VD_OUTPUTS 4
#define VD_ENCODERS 4
#define VD_VIDEOS 4
#define VD_NONE 0xff
#define VD_FOREIGN 0xfe
#define VD_UNKNOWN 0xfd

/* Storage a `video_t *` or `audio_t *` points at: real bytes, never read. */
struct vd_video {
	long double align;
	unsigned char bytes[64];
};

struct vd_fixture {
	struct obs_core core;
	struct obs_core_video_mix mix[VD_MIXES];
	struct obs_core_video_mix *mix_list[VD_MIXES];
	struct obs_output output[VD_OUTPUTS];
	struct obs_encoder encoder[VD_ENCODERS];
	struct vd_video video[VD_VIDEOS];
	struct vd_video foreign;
	bool mixes_locked;
	bool outputs_locked;
	bool encoders_locked;
};

/* oracle/view.c's hook, the mix mirror it calls, and the arm helper. */
void oracle_view_trace(const char *event, const char *name, long long value);
void oracle_vd_mix_reset(void);
void oracle_vd_mix_added(size_t i, struct obs_view *view, video_t *video);
void oracle_view_arm_mixes(struct obs_view *const *views, video_t *const *videos, size_t count);

static _Thread_local struct vd_fixture *vd_current;
static _Thread_local struct vd_fixture *vd_before;
static _Thread_local struct vd_fixture *vd_spare;
static _Thread_local struct obs_view vd_views[2];

static void vd_init_fixture(struct vd_fixture *f)
{
	memset(f, 0, sizeof(*f));
	f->core.video.mixes.array = f->mix_list;
	f->core.video.mixes.capacity = VD_MIXES;
}

static struct vd_fixture *vd_spare_fixture(void)
{
	if (!vd_spare) {
		vd_spare = calloc(1, sizeof(*vd_spare));
		vd_init_fixture(vd_spare);
	}
	return vd_spare;
}

/* The core the recorders and the fields adapter reach: the armed fixture
 * during a run, the spare for every other call. */
static struct vd_fixture *vd_fixture(void)
{
	return vd_current ? vd_current : vd_spare_fixture();
}

static struct obs_core *vd_core(void)
{
	return &vd_fixture()->core;
}

/* The lock recorders: the fixture's own mutex, one lock at a time. */
static int vd_lock(pthread_mutex_t *mutex)
{
	struct vd_fixture *f = vd_fixture();
	if (f->mixes_locked || f->outputs_locked || f->encoders_locked) {
		oracle_view_trace("bad_lock", NULL, 0);
		return 0;
	}
	if (mutex == &f->core.video.mixes_mutex) {
		f->mixes_locked = true;
		oracle_view_trace("mixes_lock", NULL, 0);
	} else if (mutex == &f->core.data.outputs_mutex) {
		f->outputs_locked = true;
		oracle_view_trace("outputs_lock", NULL, 0);
	} else if (mutex == &f->core.data.encoders_mutex) {
		f->encoders_locked = true;
		oracle_view_trace("encoders_lock", NULL, 0);
	} else {
		oracle_view_trace("bad_lock", NULL, 0);
	}
	return 0;
}

static int vd_unlock(pthread_mutex_t *mutex)
{
	struct vd_fixture *f = vd_fixture();
	if (mutex == &f->core.video.mixes_mutex && f->mixes_locked) {
		f->mixes_locked = false;
		oracle_view_trace("mixes_unlock", NULL, 0);
	} else if (mutex == &f->core.data.outputs_mutex && f->outputs_locked) {
		f->outputs_locked = false;
		oracle_view_trace("outputs_unlock", NULL, 0);
	} else if (mutex == &f->core.data.encoders_mutex && f->encoders_locked) {
		f->encoders_locked = false;
		oracle_view_trace("encoders_unlock", NULL, 0);
	} else {
		oracle_view_trace("bad_unlock", NULL, 0);
	}
	return 0;
}

/* The mix mirror: oracle/view.c's doubles call these, so the spare always
 * matches the mixes they hold while no run is armed. */
void oracle_vd_mix_reset(void);
void oracle_vd_mix_reset(void)
{
	struct vd_fixture *f = vd_spare_fixture();
	f->core.video.mixes.num = 0;
	memset(f->mix_list, 0, sizeof(f->mix_list));
}

void oracle_vd_mix_added(size_t i, struct obs_view *view, video_t *video);
void oracle_vd_mix_added(size_t i, struct obs_view *view, video_t *video)
{
	struct vd_fixture *f = vd_spare_fixture();
	if (i >= VD_MIXES)
		return;
	f->mix[i].view = view;
	f->mix[i].video = video;
	f->mix_list[i] = &f->mix[i];
	f->core.video.mixes.num = i + 1;
}

/* The original, renamed, compiled over the fixture's `obs` and locks: the
 * mingw build renames pthread_mutex_lock on the command line, so push_macro
 * keeps that name for the rest of the file. */
void oracle_obs_view_detach_outputs(struct obs_view *view);

#pragma push_macro("pthread_mutex_lock")
#undef pthread_mutex_lock
#define pthread_mutex_lock vd_lock
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_unlock
#define pthread_mutex_unlock vd_unlock
#define obs vd_core()
/* A fixture video is never a real child: the stand-in traces which one was
 * freed. */
static void vd_free_fps_override(video_t *video);
#define video_output_free_frame_rate_divisor vd_free_fps_override
#define obs_view_detach_outputs oracle_obs_view_detach_outputs
#include "libobs/obs-view-detach-outputs.c.h"
#undef obs_view_detach_outputs
/* The live walks go through the registry (#7702). Here they walk the fixture's
 * list, as the C reference does. */
struct obs_context_data *vd_registry_first(int type);
struct obs_context_data *vd_registry_next(struct obs_context_data *context);
struct obs_context_data *vd_source_registry_walk(bool public_only, uint64_t *place);
struct obs_context_data *vd_canvas_list_walk(bool named_only, uint64_t *place);
#define obs_context_registry_first vd_registry_first
#define obs_context_registry_next vd_registry_next
#define obs_source_registry_walk vd_source_registry_walk
#define obs_canvas_list_walk vd_canvas_list_walk
#include "libobs/obs-context-registry-reference.c.h"
#include "view_detach_outputs_fields.inc"
#undef obs_canvas_list_walk
#undef obs_source_registry_walk
#undef obs_context_registry_next
#undef obs_context_registry_first
#undef video_output_free_frame_rate_divisor
#undef obs
#undef pthread_mutex_unlock
#pragma pop_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_lock")

/* The case and result of one run, mirroring obs_c_oracle::view_detach_outputs. */
struct vd_case {
	uint8_t mixes;
	uint8_t mix_video[VD_MIXES];
	uint8_t mix_view[VD_MIXES];
	uint8_t outputs;
	uint8_t output_video[VD_OUTPUTS];
	uint8_t target;
	uint8_t encoders;
	uint8_t encoder_media[VD_ENCODERS];
	uint8_t encoder_fps[VD_ENCODERS];
};

struct vd_result {
	uint8_t output_video[VD_OUTPUTS];
	uint8_t encoder_media[VD_ENCODERS];
	uint8_t encoder_fps[VD_ENCODERS];
	bool unlocked;
	bool untouched;
};

/* View code 0 is vd_views[0], 1 is vd_views[1], anything else is NULL (so a
 * case can ask for the NULL view the original does not exclude). */
static struct obs_view *vd_view(uint8_t code)
{
	return code < 2 ? &vd_views[code] : NULL;
}

/* Video code VD_NONE is NULL, 0..VD_VIDEOS-1 that slot's pointer, anything
 * else the foreign pointer, which no mix or output is meant to hold. */
static video_t *vd_video(struct vd_fixture *f, uint8_t code)
{
	if (code == VD_NONE)
		return NULL;
	if (code < VD_VIDEOS)
		return (video_t *)(void *)&f->video[code];
	return (video_t *)(void *)&f->foreign;
}

static uint8_t vd_code(const struct vd_fixture *f, const video_t *video)
{
	if (!video)
		return VD_NONE;
	if (video == (const video_t *)(const void *)&f->foreign)
		return VD_FOREIGN;
	for (size_t i = 0; i < VD_VIDEOS; i++) {
		if (video == (const video_t *)(const void *)&f->video[i])
			return (uint8_t)i;
	}
	return VD_UNKNOWN;
}

static void vd_free_fps_override(video_t *video)
{
	oracle_view_trace("free_fps_override", NULL, vd_code(vd_fixture(), video));
}

void *oracle_vd_view(uint8_t code);
void *oracle_vd_view(uint8_t code)
{
	return vd_view(code);
}

/* Arms a fresh fixture for one run; closes any run left open. */
void oracle_vd_arm(const struct vd_case *c);
void oracle_vd_arm(const struct vd_case *c)
{
	if (vd_current) {
		free(vd_before);
		free(vd_current);
		vd_current = NULL;
	}
	struct vd_fixture *f = calloc(1, sizeof(*f));
	vd_before = malloc(sizeof(*vd_before));
	vd_init_fixture(f);
	vd_current = f;

	uint8_t mixes = c->mixes > VD_MIXES ? VD_MIXES : c->mixes;
	for (uint8_t i = 0; i < mixes; i++) {
		f->mix[i].view = vd_view(c->mix_view[i]);
		f->mix[i].video = vd_video(f, c->mix_video[i]);
		f->mix_list[i] = &f->mix[i];
	}
	f->core.video.mixes.num = mixes;

	/* Outputs link in reverse address order, so a walk that reads the
	 * array instead of context.next reaches a different first output. */
	uint8_t outputs = c->outputs > VD_OUTPUTS ? VD_OUTPUTS : c->outputs;
	for (uint8_t i = 0; i < outputs; i++) {
		f->output[i].video = vd_video(f, c->output_video[i]);
		f->output[i].audio = (audio_t *)(void *)&f->video[i];
		f->output[i].context.data = (void *)(uintptr_t)(0x7000 + i);
		f->output[i].context.next = i > 0 ? &f->output[i - 1].context : NULL;
	}
	f->core.data.first_output = outputs ? &f->output[outputs - 1] : NULL;

	/* Encoders link the same way. Their media is a video code too. */
	uint8_t encoders = c->encoders > VD_ENCODERS ? VD_ENCODERS : c->encoders;
	for (uint8_t i = 0; i < encoders; i++) {
		f->encoder[i].media = vd_video(f, c->encoder_media[i]);
		f->encoder[i].fps_override = vd_video(f, c->encoder_fps[i]);
		f->encoder[i].context.data = (void *)(uintptr_t)(0x8000 + i);
		f->encoder[i].context.next = i > 0 ? &f->encoder[i - 1].context : NULL;
	}
	f->core.data.first_encoder = encoders ? &f->encoder[encoders - 1] : NULL;

	/* The doubles' own mix list (obs_view_mix_count/_view), which the Rust
	 * shim reads to decide which mixes are the view's, and the spare the
	 * shim's video adapter reads. */
	struct obs_view *views[VD_MIXES];
	video_t *videos[VD_MIXES];
	for (uint8_t i = 0; i < mixes; i++) {
		views[i] = f->mix[i].view;
		videos[i] = f->mix[i].video;
	}
	oracle_view_arm_mixes(views, videos, mixes);

	memcpy(vd_before, f, sizeof(*vd_before));
	oracle_encoder_fps_override_set_calls(NULL, vd_free_fps_override);
}

/* Closes the armed run: the output video, encoder media and encoder
 * fps_override codes, whether every lock was released, and whether nothing
 * but those fields changed. */
void oracle_vd_finish(struct vd_result *out);
void oracle_vd_finish(struct vd_result *out)
{
	struct vd_fixture *f = vd_current;
	memset(out, 0, sizeof(*out));
	oracle_encoder_fps_override_set_calls(NULL, NULL);
	if (!f) {
		out->untouched = true;
		return;
	}
	for (size_t i = 0; i < VD_OUTPUTS; i++)
		out->output_video[i] = vd_code(f, f->output[i].video);
	for (size_t i = 0; i < VD_ENCODERS; i++)
		out->encoder_media[i] = vd_code(f, f->encoder[i].media);
	for (size_t i = 0; i < VD_ENCODERS; i++)
		out->encoder_fps[i] = vd_code(f, f->encoder[i].fps_override);
	out->unlocked = !f->mixes_locked && !f->outputs_locked && !f->encoders_locked;
	/* The video fields are reported above; every other byte must match. */
	for (size_t i = 0; i < VD_OUTPUTS; i++)
		f->output[i].video = vd_before->output[i].video;
	for (size_t i = 0; i < VD_ENCODERS; i++) {
		f->encoder[i].media = vd_before->encoder[i].media;
		f->encoder[i].fps_override = vd_before->encoder[i].fps_override;
	}
	out->untouched = memcmp(vd_before, f, sizeof(*vd_before)) == 0;
	free(vd_before);
	free(f);
	vd_current = NULL;
}

/* The original whole: arm, run, finish. */
void oracle_vd_original(const struct vd_case *c, struct vd_result *out);
void oracle_vd_original(const struct vd_case *c, struct vd_result *out)
{
	oracle_vd_arm(c);
	oracle_obs_view_detach_outputs(vd_view(c->target));
	oracle_vd_finish(out);
}
