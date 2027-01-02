/* Tier 3 for libobs/obs-video-free.c.h (#6478): the original C and the Rust
 * shims of obs_core::video_free on one fixture.
 *
 * The C reference is the verbatim C, so it reads struct obs_core and
 * struct obs_core_video_mix directly; the Rust shims reach the same fields
 * through the real adapters of obs-video-free-fields.c.h, which this unit
 * includes. Every call that leaves the module is a recording double under the
 * name the original used, so both runs land in the same log: the mix's
 * video_output_close and bfree, the render-textures step, the graphics context
 * and the handles it destroys, each mix's GPU encoder teardown gate (#7707),
 * the ready encoder groups, the "remaining views"
 * warning, and the mix lock and its unlock.
 *
 * bfree() is a recording no-op here (the mix and the device handles are the
 * fixture's), so every field the teardown writes is still readable after the
 * run and is compared with it: the mix's video pointer, its reset flags and
 * counters, its buffer deques and its encoder list, the mix list and the
 * ready groups (whose da_free inlines really free, parsed before the rename),
 * the task deque and the graphics field.
 *
 * The fixture arms at most VF_SLOTS mixes with distinct device handles and
 * 0..VF_SLOTS ready groups. obs.c.h's static render-textures step is a double
 * here: it needs surfaces no fixture creates, and both runs reach it through
 * the same adapter, so its place in the sequence is still compared. The mix
 * list never holds NULL: the original dereferenced every entry, while the Rust
 * module skips a NULL slot, a difference recorded on #6478.
 *
 * Mutants of the C side, each breaking one compared item: a walk that leaves
 * the last mix alone, a warning that fires without a surviving view, an
 * effects teardown done outside the context, and a device teardown run with no
 * device. */
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "libobs/build/libobs.pch.h"

#define VF_LOG 8192
#define VF_SLOTS 4
#define VF_NAMES 24

/* One mix list, one device and the handles they own. */
struct vf_case {
	/* Entries in the mix list; 0 to VF_SLOTS. */
	uint32_t mixes;
	/* Bit i: mix i opened a video. */
	uint32_t has_video_mask;
	/* Bit i: mix i has a view. */
	uint32_t has_view_mask;
	/* A graphics device is present, with every handle it owns. */
	uint32_t graphics;
	/* Ready encoder groups to release; 0 to VF_SLOTS. */
	uint32_t ready_groups;
};

struct vf_named {
	const char *name;
	void *ptr;
};

struct vf_fixture {
	struct obs_core core;
	struct obs_core_video_mix *mix[VF_SLOTS];
	void *video_handle[VF_SLOTS];
	/* Mix i's teardown gate, never really created. */
	char gate[VF_SLOTS];
	struct vf_named named[VF_NAMES];
	char tok[VF_NAMES];
	size_t named_count;
	struct vf_case c;
	char log[VF_LOG];
	size_t log_len;
	bool overflow;
};

static _Thread_local struct vf_fixture *vf_current;

static struct vf_fixture *vf_f(void)
{
	return vf_current;
}

static void vf_put(const char *text)
{
	struct vf_fixture *f = vf_f();
	size_t len = strlen(text);

	if (!f)
		return;
	if (f->log_len + len + 2 >= VF_LOG) {
		f->overflow = true;
		return;
	}
	if (f->log_len)
		f->log[f->log_len++] = ' ';
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void vf_put_u(unsigned long long value)
{
	char digits[24];
	size_t at = sizeof(digits) - 1;

	digits[at] = '\0';
	do {
		digits[--at] = (char)('0' + value % 10);
		value /= 10;
	} while (value && at);
	vf_put(digits + at);
}

static void vf_put_i(long long value)
{
	if (value < 0) {
		vf_put("-");
		vf_put_u((unsigned long long)(-(value + 1)) + 1);
	} else {
		vf_put_u((unsigned long long)value);
	}
}

/* `slot=2` for one of the fixture's mixes, `slot=?` for any other pointer. */
static void vf_put_slot(const char *what, const void *ptr)
{
	struct vf_fixture *f = vf_f();
	size_t i = 0;

	vf_put(what);
	vf_put("=");
	for (i = 0; i < VF_SLOTS; i++) {
		if (f->mix[i] == ptr) {
			vf_put_u((unsigned long long)i);
			return;
		}
	}
	vf_put("?");
}

/* The name of one handle the fixture owns, `null` or `?`. */
static void vf_put_handle(const char *what, const void *ptr)
{
	struct vf_fixture *f = vf_f();
	size_t i = 0;

	vf_put(what);
	vf_put("=");
	if (!ptr) {
		vf_put("null");
		return;
	}
	for (i = 0; i < f->named_count; i++) {
		if (f->named[i].ptr == ptr) {
			vf_put(f->named[i].name);
			return;
		}
	}
	vf_put("?");
}

/* A stable, named address for one handle the device or the ready groups own. */
static void *vf_token(struct vf_fixture *f, const char *name)
{
	struct vf_named *named;

	if (f->named_count >= VF_NAMES)
		return NULL;
	named = &f->named[f->named_count];
	named->name = name;
	named->ptr = (void *)&f->tok[f->named_count];
	f->named_count++;
	return named->ptr;
}

/* ---- the doubles, in the names the original used ---- */

void vf_bfree(void *ptr);
void vf_close_video(video_t *video);
void vf_gs_enter(graphics_t *graphics);
void vf_gs_leave(void);
void vf_gs_texture_destroy(gs_texture_t *texture);
void vf_gs_samplerstate_destroy(gs_samplerstate_t *sampler);
void vf_gs_effect_destroy(gs_effect_t *effect);
void vf_gs_destroy(graphics_t *graphics);
void vf_release_encoder(obs_weak_encoder_t *encoder);
void vf_blog(int level, const char *format, ...);
void vf_gate_destroy(struct gpu_encode_gate *gate);

/* The mix's own free: recorded and not taken, so the fields the teardown ends
 * on stay readable. The da_free inlines were parsed before this rename, so the
 * mix list, the ready groups and the encoder lists are really freed. */
void vf_bfree(void *ptr)
{
	vf_put_slot("free", ptr);
}

void vf_close_video(video_t *video)
{
	vf_put_slot("close", video);
}

/* `gate_destroy = 2` for mix 2's gate, `= null` or `= ?`. */
void vf_gate_destroy(struct gpu_encode_gate *gate)
{
	struct vf_fixture *f = vf_f();

	vf_put("gate_destroy");
	vf_put("=");
	if (!gate) {
		vf_put("null");
		return;
	}
	for (size_t i = 0; f && i < VF_SLOTS; i++) {
		if ((void *)gate == (void *)&f->gate[i]) {
			vf_put_u((unsigned long long)i);
			return;
		}
	}
	vf_put("?");
}

void vf_gs_enter(graphics_t *graphics)
{
	vf_put("enter");
	vf_put_handle("context", graphics);
}

void vf_gs_leave(void)
{
	vf_put("leave");
}

void vf_gs_texture_destroy(gs_texture_t *texture)
{
	vf_put_handle("texture", texture);
}

void vf_gs_samplerstate_destroy(gs_samplerstate_t *sampler)
{
	vf_put_handle("sampler", sampler);
}

void vf_gs_effect_destroy(gs_effect_t *effect)
{
	vf_put_handle("effect", effect);
}

void vf_gs_destroy(graphics_t *graphics)
{
	vf_put_handle("destroy", graphics);
}

void vf_release_encoder(obs_weak_encoder_t *encoder)
{
	vf_put_handle("release", encoder);
}

/* One blog() line: its level, its format string and the one argument the
 * module passes it (the view count). */
void vf_blog(int level, const char *format, ...)
{
	va_list args;
	size_t value = 0;

	va_start(args, format);
	value = va_arg(args, size_t);
	va_end(args);

	vf_put("blog");
	vf_put_i(level);
	vf_put("\"");
	vf_put(format);
	vf_put("\"");
	vf_put("=");
	vf_put_u((unsigned long long)value);
}

/* The mix lock and its unlock, taken for real, so the order of the walk
 * against the ready groups is compared. Both are written before the rename so
 * their own calls reach the real implementation. */
static int vf_pthread_lock(pthread_mutex_t *mutex);
static int vf_pthread_unlock(pthread_mutex_t *mutex);

static int vf_pthread_lock(pthread_mutex_t *mutex)
{
	vf_put("lock");
	return pthread_mutex_lock(mutex);
}

static int vf_pthread_unlock(pthread_mutex_t *mutex)
{
	vf_put("unlock");
	return pthread_mutex_unlock(mutex);
}

#define bfree vf_bfree
#define video_output_close vf_close_video
#define obs_free_render_textures vf_render_textures
#define gs_enter_context vf_gs_enter
#define gs_leave_context vf_gs_leave
#define gs_texture_destroy vf_gs_texture_destroy
#define gs_samplerstate_destroy vf_gs_samplerstate_destroy
#define gs_effect_destroy vf_gs_effect_destroy
#define gs_destroy vf_gs_destroy
#define obs_weak_encoder_release vf_release_encoder
#define blog vf_blog
#define obs_gpu_encode_gate_destroy vf_gate_destroy
/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name outside the original's copy. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock vf_pthread_lock
#define pthread_mutex_unlock vf_pthread_unlock

/* The three entry points under oracle names, so the module's own copies do not
 * collide with the Rust exports of the same name. The header included below
 * carries these prototypes, but the precompiled header above has already read
 * it, so that include finds the guard set and declares nothing: the renamed
 * definitions would have no prototype (-Wmissing-prototypes). */
#define obs_free_video_mix oracle_vf_free_video_mix
#define obs_free_video oracle_vf_free_video
#define obs_free_graphics oracle_vf_free_graphics

void oracle_vf_free_video_mix(struct obs_core_video_mix *video);
void oracle_vf_free_video(void);
void oracle_vf_free_graphics(void);

#include "libobs/obs-video-free.h"

/* The real adapters: both sides reach the fixture's struct obs_core through
 * them, and the one call the reference still makes (the render-textures step)
 * arrives here. */
#include "libobs/obs-video-free-fields.c.h"

/* obs.c.h's static, declared by the field adapters and replaced here: it needs
 * a device and a mix whose surfaces exist, and no fixture arms them. Both runs
 * reach it through obs_video_free_mix_render_textures(), so its position in
 * the teardown is compared even though its body is not. */
static void vf_render_textures(struct obs_core_video_mix *video)
{
	vf_put_slot("textures", video);
	vf_put("graphics");
	vf_put_u(vf_f()->core.video.graphics ? 1 : 0);
}

#include "libobs/obs-video-free.c.h"

/* ---- the fixture ---- */

void oracle_vf_arm(const struct vf_case *c);
void oracle_vf_arm(const struct vf_case *c)
{
	struct vf_fixture *f = vf_current;

	for (size_t i = 0; f && i < VF_SLOTS; i++)
		free(f->mix[i]);
	if (f) {
		deque_free(&f->core.video.tasks);
		pthread_mutex_destroy(&f->core.video.mixes_mutex);
		free(f);
	}

	f = calloc(1, sizeof(*f));
	f->c = *c;
	vf_current = f;
	obs = &f->core;
	pthread_mutex_init(&f->core.video.mixes_mutex, NULL);

	for (uint32_t i = 0; i < c->mixes && i < VF_SLOTS; i++) {
		struct obs_core_video_mix *mix = calloc(1, sizeof(*mix));
		obs_encoder_t *encoder = (obs_encoder_t *)(uintptr_t)0x200;

		pthread_mutex_init(&mix->gpu_encoder_mutex, NULL);
		mix->gpu_encode_gate = (struct gpu_encode_gate *)(void *)&f->gate[i];

		/* Sentinels: a run that does not clear them leaves them visible. */
		f->video_handle[i] = (void *)(uintptr_t)(0x100 + i);
		mix->video = (c->has_video_mask & (1u << i)) ? (video_t *)f->video_handle[i] : NULL;
		mix->view = (c->has_view_mask & (1u << i)) ? (struct obs_view *)vf_token(f, "view") : NULL;
		mix->cur_texture = 3;
		mix->gpu_encoder_active = 2;
		mix->texture_rendered = true;
		mix->texture_converted = true;
		for (size_t t = 0; t < NUM_TEXTURES; t++)
			mix->textures_copied[t] = true;
		deque_push_back(&mix->vframe_info_buffer, vf_token(f, "frame"), sizeof(void *));
		deque_push_back(&mix->vframe_info_buffer_gpu, vf_token(f, "frame-gpu"), sizeof(void *));
		da_push_back(mix->gpu_encoders, &encoder);

		f->mix[i] = mix;
		da_push_back(f->core.video.mixes, &mix);
	}

	if (c->graphics) {
		struct obs_core_video *state = &f->core.video;

		state->graphics = (graphics_t *)vf_token(f, "device");
		state->transparent_texture = (gs_texture_t *)vf_token(f, "transparent");
		state->point_sampler = (gs_samplerstate_t *)vf_token(f, "sampler");
		state->default_effect = (gs_effect_t *)vf_token(f, "default");
		state->default_rect_effect = (gs_effect_t *)vf_token(f, "default-rect");
		state->opaque_effect = (gs_effect_t *)vf_token(f, "opaque");
		state->solid_effect = (gs_effect_t *)vf_token(f, "solid");
		state->conversion_effect = (gs_effect_t *)vf_token(f, "conversion");
		state->bicubic_effect = (gs_effect_t *)vf_token(f, "bicubic");
		state->repeat_effect = (gs_effect_t *)vf_token(f, "repeat");
		state->lanczos_effect = (gs_effect_t *)vf_token(f, "lanczos");
		state->area_effect = (gs_effect_t *)vf_token(f, "area");
		state->bilinear_lowres_effect = (gs_effect_t *)vf_token(f, "bilinear-lowres");
	}

	for (uint32_t i = 0; i < c->ready_groups && i < VF_SLOTS; i++) {
		obs_weak_encoder_t *group = (obs_weak_encoder_t *)vf_token(f, "group");

		da_push_back(f->core.video.ready_encoder_groups, &group);
	}
	deque_push_back(&f->core.video.tasks, vf_token(f, "task"), sizeof(void *));

	vf_put("arm");
}

void oracle_vf_free(void);
void oracle_vf_free(void)
{
	struct vf_fixture *f = vf_current;

	if (!f)
		return;
	/* The mix mutexes may already be destroyed by the run: only the memory is
	 * the fixture's to release. */
	for (size_t i = 0; i < VF_SLOTS; i++)
		free(f->mix[i]);
	deque_free(&f->core.video.tasks);
	pthread_mutex_destroy(&f->core.video.mixes_mutex);
	free(f);
	vf_current = NULL;
	obs = NULL;
}

/* The C original. */
void oracle_vf_free_mix_c(int slot);
void oracle_vf_free_mix_c(int slot)
{
	oracle_vf_free_video_mix(vf_f()->mix[slot]);
}

/* The mix the fixture armed in one slot, for the Rust shim's own call. */
void *oracle_vf_mix_ptr(int slot);
void *oracle_vf_mix_ptr(int slot)
{
	return vf_f()->mix[slot];
}

void oracle_vf_free_video_c(void);
void oracle_vf_free_video_c(void)
{
	oracle_vf_free_video();
}

void oracle_vf_free_graphics_c(void);
void oracle_vf_free_graphics_c(void)
{
	oracle_vf_free_graphics();
}

/* One mix's teardown as the original took it, for the mutant below. */
static void vf_free_one(struct obs_core_video_mix *mix);

static void vf_free_one(struct obs_core_video_mix *mix)
{
	if (obs_video_free_mix_has_video(mix)) {
		obs_video_free_mix_close_video(mix);
		obs_video_free_mix_render_textures(mix);
		obs_video_free_mix_free_buffers(mix);
		obs_video_free_mix_reset_encoder_state(mix);
	}
	obs_video_free_mix_free(mix);
}

/* The same sequence with one thing wrong, so a probe that still passes has
 * stopped looking: 1 leaves the last mix alone, 2 warns without a surviving
 * view, 3 destroys the effects outside the context, 4 tears a device down that
 * was never there. */
void oracle_vf_mutant(int which);
void oracle_vf_mutant(int which)
{
	size_t count = obs_video_free_mixes_count();
	size_t views = 0;

	obs_video_free_mixes_lock();
	for (size_t i = 0; i < count; i++) {
		struct obs_core_video_mix *mix = obs_video_free_mixes_at(i);

		if (mix && obs_video_free_mix_has_view(mix))
			views++;
		if (which == 1 && i + 1 == count)
			continue;
		vf_free_one(mix);
		obs_video_free_mixes_clear(i);
	}
	obs_video_free_mixes_da_free();
	if (views > 0 || (which == 2 && count > 0))
		obs_video_free_log_remaining_views(views);
	obs_video_free_mixes_unlock();

	for (size_t i = 0; i < obs_video_free_ready_group_count(); i++)
		obs_video_free_ready_group_release(i);
	obs_video_free_ready_groups_free();

	if (which == 4 || obs_video_free_graphics_present()) {
		if (which == 3)
			obs_video_free_graphics_destroy_effects();
		obs_video_free_graphics_enter();
		obs_video_free_graphics_destroy_texture();
		obs_video_free_graphics_destroy_sampler();
		if (which != 3)
			obs_video_free_graphics_destroy_effects();
		obs_video_free_graphics_leave();
		obs_video_free_graphics_destroy();
	}
}

const char *oracle_vf_trace(void);
const char *oracle_vf_trace(void)
{
	return vf_f() ? vf_f()->log : "";
}

bool oracle_vf_overflowed(void);
bool oracle_vf_overflowed(void)
{
	return vf_f() && vf_f()->overflow;
}

/* What one mix looks like after the run. bfree is recorded and not taken, so
 * every field the teardown wrote is still there to compare. */
struct vf_mix_state {
	int32_t present;
	int32_t video_is_null;
	int32_t texture_rendered;
	int32_t textures_copied;
	int32_t texture_converted;
	int32_t cur_texture;
	int32_t gpu_encoder_active;
	uint32_t gpu_encoders;
	int32_t buffers_freed;
	int32_t buffers_gpu_freed;
};

void oracle_vf_mix_state(int slot, struct vf_mix_state *out);
void oracle_vf_mix_state(int slot, struct vf_mix_state *out)
{
	struct vf_fixture *f = vf_f();
	struct obs_core_video_mix *mix = f->mix[slot];
	int32_t copied = 0;

	memset(out, 0, sizeof(*out));
	if (!mix)
		return;

	for (size_t t = 0; t < NUM_TEXTURES; t++) {
		if (mix->textures_copied[t])
			copied++;
	}

	out->present = 1;
	out->video_is_null = mix->video == NULL;
	out->texture_rendered = mix->texture_rendered;
	out->textures_copied = copied;
	out->texture_converted = mix->texture_converted;
	out->cur_texture = mix->cur_texture;
	out->gpu_encoder_active = (int32_t)mix->gpu_encoder_active;
	out->gpu_encoders = (uint32_t)mix->gpu_encoders.num;
	out->buffers_freed = mix->vframe_info_buffer.data == NULL && mix->vframe_info_buffer.size == 0;
	out->buffers_gpu_freed = mix->vframe_info_buffer_gpu.data == NULL && mix->vframe_info_buffer_gpu.size == 0;
}

/* What the core looks like after the run: the two lists, the tasks and the
 * device. */
struct vf_core_state {
	uint32_t mixes_num;
	int32_t mixes_array_is_null;
	uint32_t ready_groups_num;
	int32_t ready_groups_array_is_null;
	int32_t tasks_is_null;
	int32_t graphics_is_null;
};

void oracle_vf_core_state(struct vf_core_state *out);
void oracle_vf_core_state(struct vf_core_state *out)
{
	struct obs_core_video *state = &vf_f()->core.video;

	out->mixes_num = (uint32_t)state->mixes.num;
	out->mixes_array_is_null = state->mixes.array == NULL;
	out->ready_groups_num = (uint32_t)state->ready_encoder_groups.num;
	out->ready_groups_array_is_null = state->ready_encoder_groups.array == NULL;
	out->tasks_is_null = state->tasks.data == NULL && state->tasks.size == 0;
	out->graphics_is_null = state->graphics == NULL;
}

#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
