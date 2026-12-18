/* Tier 3 for libobs/obs-video-mix-init.c.h (#7097): the original C and the
 * Rust safe core of obs_core::video_mix_init on one fixture.
 *
 * The C reference is the verbatim C, included below, so it reads
 * struct obs_core, struct obs_canvas and struct obs_core_video_mix directly.
 * The Rust side reaches the same fixture through the oracle_vmi_* step
 * exports, which call the same recording doubles, so both runs land in the
 * same log of effects and leave the same state behind: the two mutex marks,
 * the video info built from the caller's info (and the local struct
 * video_output_info the matrix and the open read, compared by identity), the
 * mix lock, the one count read and the FPS share, the stored conversion flag
 * and the cleared activity flags, the matrix, the video output open and its
 * code, the encoder mutex, lifecycle mutex and teardown condition variable
 * with the scripted answers, the tearing-down reset, the graphics context,
 * the conversion and mix textures, and every unwind label with the destroys,
 * marks, close and NULL write it runs.
 *
 * Every read of the core is traced (obs-> in the original, one obs token per
 * read), so the short-circuit of the FPS share is compared too: no main
 * canvas read when the mix list is empty. The fixture is calloc'd once per
 * thread; the mix's own mutexes and condition variable are never really
 * initialized (the doubles only answer and record), while the mix list's
 * mutex is real and taken, so a lock left held or taken twice is visible
 * instead of deadlocking.
 *
 * Compared: the effect log of both runs, the returned mix (NULL or the
 * fixture's) and the state after the run (the mix's ovi, conversion flag,
 * three activity flags, tearing-down flag and video pointer, the main mix's
 * frame rate, and whether the mix lock was left held).
 *
 * Excluded: a NULL allocation (the fixture's bzalloc always answers), an
 * unarmed fixture and a concurrent mix list change (outside the original's
 * contract). No intentional differences. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "libobs/build/libobs.pch.h"

#define VMI_LOG 16384
#define VMI_MESSAGES 7

/* One initialization's script and the values it works on. */
struct vmi_case {
	/* video_output_open()'s answer. */
	int32_t open;
	/* pthread_mutex_init()'s answer for the encoder mutex. */
	int32_t mutex_init;
	/* pthread_mutex_init()'s answer for the lifecycle mutex. */
	int32_t lifecycle_init;
	/* pthread_cond_init()'s answer for the teardown condition variable. */
	int32_t cond_init;
	/* obs_init_gpu_conversion()'s answer. */
	uint32_t gpu_conversion_ok;
	/* obs_init_textures()'s answer. */
	uint32_t textures_ok;
	/* The main canvas has a mix whose frame rate is shared. */
	uint32_t main_mix;
	uint32_t main_fps_num;
	uint32_t main_fps_den;
	/* Entries in obs->video.mixes.num. */
	uint32_t mixes;
	/* The caller's struct obs_video_info. */
	uint32_t fps_num;
	uint32_t fps_den;
	uint32_t base_width;
	uint32_t base_height;
	uint32_t output_width;
	uint32_t output_height;
	uint32_t output_format;
	uint32_t gpu_conversion;
	uint32_t colorspace;
	uint32_t range;
	/* The mix's state before the call. */
	uint32_t gpu_was_active;
	uint32_t raw_was_active;
	uint32_t was_active;
	uint32_t tearing_down;
	uint32_t video_armed;
	uint32_t mix_gpu_conversion;
	uint32_t mix_fps_num;
	uint32_t mix_fps_den;
};

/* The mix after one run, as both sides read it. */
struct vmi_state {
	uint32_t ovi_fps_num;
	uint32_t ovi_fps_den;
	uint32_t ovi_base_width;
	uint32_t ovi_output_width;
	uint32_t ovi_gpu_conversion;
	uint32_t gpu_conversion;
	uint32_t gpu_was_active;
	uint32_t raw_was_active;
	uint32_t was_active;
	uint32_t gpu_encoder_tearing_down;
	/* 0 NULL, 1 the armed token, 2 the opened token, 3 anything else. */
	uint32_t video;
	uint32_t locked;
	uint32_t main_fps_num;
	uint32_t main_fps_den;
};

struct vmi_fixture {
	struct obs_core core;
	struct obs_canvas canvas;
	struct obs_core_video_mix main_mix;
	struct obs_core_video_mix mix;
	struct obs_video_info info;
	struct video_output_info vi;
	struct video_output_info *filled;
	uint64_t graphics_token;
	uint64_t video_token;
	uint64_t opened_token;
	struct vmi_case c;
	bool locked;
	char log[VMI_LOG];
	size_t log_len;
	bool overflow;
};

static _Thread_local struct vmi_fixture *vmi_current;

static struct vmi_fixture *vmi_f(void)
{
	return vmi_current;
}

static void vmi_append(struct vmi_fixture *f, const char *text, size_t len)
{
	if (f->log_len + len + 2 >= VMI_LOG) {
		f->overflow = true;
		return;
	}
	if (f->log_len)
		f->log[f->log_len++] = ' ';
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void vmi_put(const char *text)
{
	struct vmi_fixture *f = vmi_f();

	if (f)
		vmi_append(f, text, strlen(text));
}

/* `key=value`, one token even when the value holds spaces (quoted). */
static void vmi_put_pair(const char *key, const char *value, bool quote)
{
	struct vmi_fixture *f = vmi_f();
	size_t klen;
	size_t vlen;

	if (!f)
		return;
	klen = strlen(key);
	vlen = strlen(value);
	if (f->log_len + klen + vlen + 5 >= VMI_LOG) {
		f->overflow = true;
		return;
	}
	if (f->log_len)
		f->log[f->log_len++] = ' ';
	memcpy(f->log + f->log_len, key, klen);
	f->log_len += klen;
	f->log[f->log_len++] = '=';
	if (quote)
		f->log[f->log_len++] = '"';
	memcpy(f->log + f->log_len, value, vlen);
	f->log_len += vlen;
	if (quote)
		f->log[f->log_len++] = '"';
	f->log[f->log_len] = '\0';
}

static void vmi_kv(const char *key, const char *value)
{
	vmi_put_pair(key, value, false);
}

static void vmi_digits(char *out, size_t size, unsigned long long value)
{
	size_t at = size - 1;

	out[at] = '\0';
	do {
		out[--at] = (char)('0' + value % 10);
		value /= 10;
	} while (value && at);
	if (at != 0)
		memmove(out, out + at, size - at);
}

static void vmi_kvu(const char *key, unsigned long long value)
{
	char digits[24];

	vmi_digits(digits, sizeof(digits), value);
	vmi_kv(key, digits);
}

static void vmi_kvi(const char *key, long long value)
{
	char digits[25];

	if (value < 0) {
		digits[0] = '-';
		vmi_digits(digits + 1, sizeof(digits) - 1, (unsigned long long)(-(value + 1)) + 1);
		vmi_kv(key, digits);
	} else {
		vmi_digits(digits, sizeof(digits), (unsigned long long)value);
		vmi_kv(key, digits);
	}
}

static void vmi_kvb(const char *key, bool value)
{
	vmi_kv(key, value ? "true" : "false");
}

/* Every read of the core: the original's `obs->` and the Rust steps' one
 * read each. */
static struct obs_core *vmi_read_core(void)
{
	struct vmi_fixture *f = vmi_f();

	vmi_put("obs");
	return f ? &f->core : NULL;
}

enum vmi_primitive {
	VMI_PRIMITIVE_OTHER,
	VMI_PRIMITIVE_ENCODER,
	VMI_PRIMITIVE_LIFECYCLE,
};

static enum vmi_primitive vmi_mutex_kind(const pthread_mutex_t *mutex)
{
	struct vmi_fixture *f = vmi_f();

	if (!f)
		return VMI_PRIMITIVE_OTHER;
	if (mutex == &f->mix.gpu_encoder_mutex)
		return VMI_PRIMITIVE_ENCODER;
	if (mutex == &f->mix.gpu_encoder_lifecycle_mutex)
		return VMI_PRIMITIVE_LIFECYCLE;
	return VMI_PRIMITIVE_OTHER;
}

static const char *vmi_mutex_kind_name(enum vmi_primitive kind)
{
	switch (kind) {
	case VMI_PRIMITIVE_ENCODER:
		return "encoder";
	case VMI_PRIMITIVE_LIFECYCLE:
		return "lifecycle";
	case VMI_PRIMITIVE_OTHER:
		break;
	}
	return "?";
}

/* `mix` for the fixture's mix, `?` for any other pointer. */
static const char *vmi_mix_name(const struct obs_core_video_mix *mix)
{
	struct vmi_fixture *f = vmi_f();

	return f && mix == &f->mix ? "mix" : "?";
}

static void vmi_mutex_init_value(pthread_mutex_t *mutex)
{
	vmi_put("mark");
	vmi_kv("which", vmi_mutex_kind_name(vmi_mutex_kind(mutex)));
}

/* The mix's own mutexes are never really initialized: the scripted answer is
 * the whole effect, and the destroy only records. */
static int vmi_mutex_init(pthread_mutex_t *mutex, const pthread_mutexattr_t *attr)
{
	struct vmi_fixture *f = vmi_f();
	enum vmi_primitive kind = vmi_mutex_kind(mutex);
	int answer = 0;

	if (f && kind == VMI_PRIMITIVE_ENCODER)
		answer = f->c.mutex_init;
	else if (f && kind == VMI_PRIMITIVE_LIFECYCLE)
		answer = f->c.lifecycle_init;

	vmi_put("mutex_init");
	vmi_kv("which", vmi_mutex_kind_name(kind));
	vmi_kv("attr", attr == NULL ? "null" : "set");
	vmi_kvi("ret", answer);
	return answer;
}

static int vmi_mutex_destroy(pthread_mutex_t *mutex)
{
	vmi_put("mutex_destroy");
	vmi_kv("which", vmi_mutex_kind_name(vmi_mutex_kind(mutex)));
	vmi_kvi("ret", 0);
	return 0;
}

static bool vmi_cond_is_mix(const pthread_cond_t *cond)
{
	struct vmi_fixture *f = vmi_f();

	return f && cond == &f->mix.gpu_encoder_teardown_cond;
}

static int vmi_cond_init(pthread_cond_t *cond, const pthread_condattr_t *attr)
{
	struct vmi_fixture *f = vmi_f();
	int answer = f ? f->c.cond_init : 0;

	vmi_put("cond_init");
	vmi_kv("cond", vmi_cond_is_mix(cond) ? "same" : "other");
	vmi_kv("attr", attr == NULL ? "null" : "set");
	vmi_kvi("ret", answer);
	return answer;
}

static int vmi_cond_destroy(pthread_cond_t *cond)
{
	vmi_put("cond_destroy");
	vmi_kv("cond", vmi_cond_is_mix(cond) ? "same" : "other");
	vmi_kvi("ret", 0);
	return 0;
}

/* The mix list's mutex is the one real lock: a second take and a release
 * without one are recorded instead of deadlocking or failing. */
static int vmi_lock(pthread_mutex_t *mutex)
{
	struct vmi_fixture *f = vmi_f();

	vmi_put("lock");
	if (!f || mutex != &f->core.video.mixes_mutex) {
		vmi_kv("which", "other");
		return 0;
	}
	if (f->locked) {
		vmi_kv("which", "same,reentrant");
		return 0;
	}
	f->locked = true;
	vmi_kv("which", "same");
	return pthread_mutex_lock(mutex);
}

static int vmi_unlock(pthread_mutex_t *mutex)
{
	struct vmi_fixture *f = vmi_f();

	vmi_put("unlock");
	if (!f || mutex != &f->core.video.mixes_mutex) {
		vmi_kv("which", "other");
		return 0;
	}
	if (!f->locked) {
		vmi_kv("which", "same,unheld");
		return 0;
	}
	f->locked = false;
	vmi_kv("which", "same");
	return pthread_mutex_unlock(mutex);
}

/* make_video_info()'s body, recorded: the fixture's local info is filled like
 * the original fills its stack one, and remembered so the matrix and the open
 * can be checked to read the same struct. */
static void vmi_make_video_info(struct video_output_info *vi, struct obs_video_info *ovi)
{
	struct vmi_fixture *f = vmi_f();

	vmi_put("make_vi");
	vmi_kv("ovi", f && ovi == &f->info ? "same" : "other");

	vi->name = "video";
	vi->format = ovi->output_format;
	vi->fps_num = ovi->fps_num;
	vi->fps_den = ovi->fps_den;
	vi->width = ovi->output_width;
	vi->height = ovi->output_height;
	vi->range = ovi->range;
	vi->colorspace = ovi->colorspace;
	vi->cache_size = 6;
	if (f)
		f->filled = vi;

	vmi_kv("name", vi->name == NULL ? "none" : vi->name);
	vmi_kvu("format", (unsigned long long)vi->format);
	vmi_kvu("fps_num", vi->fps_num);
	vmi_kvu("fps_den", vi->fps_den);
	vmi_kvu("width", vi->width);
	vmi_kvu("height", vi->height);
	vmi_kvu("range", (unsigned long long)vi->range);
	vmi_kvu("colorspace", (unsigned long long)vi->colorspace);
	vmi_kvu("cache", vi->cache_size);
}

/* set_video_matrix() needs a device; the fixture has none, so the call and
 * the info it reads are recorded instead of the matrix it would write. */
static void vmi_set_video_matrix(struct obs_core_video_mix *video, struct video_output_info *info)
{
	struct vmi_fixture *f = vmi_f();

	vmi_put("set_matrix");
	vmi_kv("mix", vmi_mix_name(video));
	vmi_kv("vi", f && info == f->filled ? "same" : "other");
	vmi_kvu("format", (unsigned long long)info->format);
}

static int vmi_video_output_open(video_t **video, struct video_output_info *info)
{
	struct vmi_fixture *f = vmi_f();
	int answer = f ? f->c.open : 0;

	vmi_put("open");
	vmi_kv("handle", f && video == &f->mix.video ? "mix" : "?");
	vmi_kv("vi", f && info == f->filled ? "same" : "other");
	vmi_kvi("ret", answer);
	if (f && answer == VIDEO_OUTPUT_SUCCESS)
		*video = (video_t *)(void *)&f->opened_token;
	return answer;
}

static void vmi_video_close(video_t *video)
{
	struct vmi_fixture *f = vmi_f();

	vmi_put("close");
	if (!f)
		vmi_kv("video", "?");
	else if (video == NULL)
		vmi_kv("video", "null");
	else if (video == (video_t *)(void *)&f->video_token)
		vmi_kv("video", "armed");
	else if (video == (video_t *)(void *)&f->opened_token)
		vmi_kv("video", "opened");
	else
		vmi_kv("video", "?");
}

static bool vmi_init_gpu_conversion(struct obs_core_video_mix *video)
{
	struct vmi_fixture *f = vmi_f();
	bool answer = f ? f->c.gpu_conversion_ok != 0 : true;

	vmi_put("init_conversion");
	vmi_kv("mix", vmi_mix_name(video));
	vmi_kvb("ret", answer);
	return answer;
}

static bool vmi_init_textures(struct obs_core_video_mix *video)
{
	struct vmi_fixture *f = vmi_f();
	bool answer = f ? f->c.textures_ok != 0 : true;

	vmi_put("init_textures");
	vmi_kv("mix", vmi_mix_name(video));
	vmi_kvb("ret", answer);
	return answer;
}

static void vmi_free_render_textures(struct obs_core_video_mix *video)
{
	vmi_put("free_textures");
	vmi_kv("mix", vmi_mix_name(video));
}

static void vmi_enter(graphics_t *graphics)
{
	struct vmi_fixture *f = vmi_f();

	vmi_put("enter");
	if (f && graphics == (graphics_t *)(void *)&f->graphics_token)
		vmi_kv("context", "same");
	else
		vmi_kv("context", "other");
}

static void vmi_leave(void)
{
	vmi_put("leave");
}

/* blog() with the format string the module passed; none of the module's
 * calls carries an argument. */
static void vmi_blog(int level, const char *format, ...)
{
	vmi_kvi("blog", level);
	vmi_put_pair("msg", format, true);
}

static void *vmi_bzalloc(size_t size)
{
	struct vmi_fixture *f = vmi_f();

	vmi_put("alloc");
	vmi_kvu("size", size);
	vmi_kv("ret", f ? "mix" : "?");
	return f ? &f->mix : NULL;
}

static void vmi_bfree(void *ptr)
{
	struct vmi_fixture *f = vmi_f();

	vmi_put("free");
	vmi_kv("mix", f && ptr == &f->mix ? "mix" : "?");
}

/* The calls that leave the module, renamed to the doubles above; the two
 * entry points keep oracle names so the Rust exports of the same name do not
 * collide with them. */
#define bzalloc vmi_bzalloc
#define bfree vmi_bfree
#define make_video_info vmi_make_video_info
#define set_video_matrix vmi_set_video_matrix
#define video_output_open vmi_video_output_open
#define video_output_close vmi_video_close
#define gs_enter_context vmi_enter
#define gs_leave_context vmi_leave
#define obs_init_gpu_conversion vmi_init_gpu_conversion
#define obs_init_textures vmi_init_textures
#define obs_free_render_textures vmi_free_render_textures
#define blog vmi_blog
#define pthread_mutex_init_value vmi_mutex_init_value
/* Every read of the core's global (`obs->...`) is recorded: the helper
 * answers the fixture's core and puts one `obs` token. */
#define obs vmi_read_core()
/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name outside the original's copy. */
#pragma push_macro("pthread_mutex_init")
#pragma push_macro("pthread_mutex_destroy")
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#pragma push_macro("pthread_cond_init")
#pragma push_macro("pthread_cond_destroy")
#undef pthread_mutex_init
#undef pthread_mutex_destroy
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef pthread_cond_init
#undef pthread_cond_destroy
#define pthread_mutex_init vmi_mutex_init
#define pthread_mutex_destroy vmi_mutex_destroy
#define pthread_mutex_lock vmi_lock
#define pthread_mutex_unlock vmi_unlock
#define pthread_cond_init vmi_cond_init
#define pthread_cond_destroy vmi_cond_destroy

/* The precompiled header above has already read obs-internal.h, so the
 * include below declares nothing: the renamed definition needs its own
 * prototype (-Wmissing-prototypes). */
#define obs_create_video_mix oracle_obs_create_video_mix

struct obs_core_video_mix *oracle_obs_create_video_mix(struct obs_video_info *ovi);

#include "libobs/obs-video-mix-init.c.h"

/* The real adapters: the Rust shims call these names, and inside this macro
 * region their own calls reach the recording doubles above, so both runs land
 * in the same log. */
#include "libobs/obs-video-mix-init-fields.c.h"

#undef obs
#undef obs_create_video_mix
#undef pthread_cond_destroy
#undef pthread_cond_init
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#undef pthread_mutex_destroy
#undef pthread_mutex_init
#pragma pop_macro("pthread_cond_destroy")
#pragma pop_macro("pthread_cond_init")
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
#pragma pop_macro("pthread_mutex_destroy")
#pragma pop_macro("pthread_mutex_init")
#undef pthread_mutex_init_value
#undef blog
#undef obs_free_render_textures
#undef obs_init_textures
#undef obs_init_gpu_conversion
#undef gs_leave_context
#undef gs_enter_context
#undef video_output_close
#undef video_output_open
#undef set_video_matrix
#undef make_video_info
#undef bfree
#undef bzalloc

/* ---- the fixture and the steps the Rust side takes ---------------------- */

void oracle_vmi_arm(const struct vmi_case *c);
void oracle_vmi_free(void);
void oracle_vmi_state(struct vmi_state *out);
const char *oracle_vmi_trace(void);
bool oracle_vmi_overflowed(void);
const struct obs_video_info *oracle_vmi_info(void);
void *oracle_vmi_mix_ptr(void);
void *oracle_vmi_create_c(void);
void oracle_vmi_mark_encoder(void *mix);
void oracle_vmi_mark_lifecycle(void *mix);
void oracle_vmi_make_video_info(void *ovi);
void oracle_vmi_copy_ovi(void *mix, void *ovi);
void oracle_vmi_lock_mixes(void);
size_t oracle_vmi_mix_count(void);
void oracle_vmi_share_main_fps(void *mix);
void oracle_vmi_unlock_mixes(void);
bool oracle_vmi_set_gpu_conversion(void *mix, void *ovi);
void oracle_vmi_clear_activity(void *mix);
void oracle_vmi_set_video_matrix(void *mix);
int32_t oracle_vmi_open_video_output(void *mix);
bool oracle_vmi_init_gpu_encoder_mutex(void *mix);
bool oracle_vmi_init_gpu_encoder_lifecycle_mutex(void *mix);
bool oracle_vmi_init_gpu_encoder_teardown_cond(void *mix);
void oracle_vmi_clear_tearing_down(void *mix);
void oracle_vmi_enter_graphics(void);
void oracle_vmi_leave_graphics(void);
bool oracle_vmi_init_gpu_conversion(void *mix);
bool oracle_vmi_init_textures(void *mix);
void oracle_vmi_free_render_textures(void *mix);
void oracle_vmi_destroy_gpu_encoder_teardown_cond(void *mix);
void oracle_vmi_destroy_gpu_encoder_lifecycle_mutex(void *mix);
void oracle_vmi_destroy_gpu_encoder_mutex(void *mix);
void oracle_vmi_close_video_output(void *mix);
void oracle_vmi_log(int32_t which);
void *oracle_vmi_alloc_mix(void);
void oracle_vmi_free_mix(void *mix);

void oracle_vmi_arm(const struct vmi_case *c)
{
	struct vmi_fixture *f = vmi_f();

	if (f == NULL) {
		f = calloc(1, sizeof(*f));
		if (f == NULL)
			return;
		if (pthread_mutex_init(&f->core.video.mixes_mutex, NULL) != 0) {
			free(f);
			return;
		}
		vmi_current = f;
	} else if (f->locked) {
		/* A previous run left the mix lock held; release it so the next
		 * one cannot deadlock (the run's own state recorded it). */
		f->locked = false;
		pthread_mutex_unlock(&f->core.video.mixes_mutex);
	}

	f->c = *c;
	f->log_len = 0;
	f->log[0] = '\0';
	f->overflow = false;
	f->filled = NULL;

	f->core.data.main_canvas = &f->canvas;
	f->core.video.graphics = (graphics_t *)(void *)&f->graphics_token;
	f->core.video.mixes.num = c->mixes;
	f->canvas.mix = c->main_mix ? &f->main_mix : NULL;

	memset(&f->main_mix, 0, sizeof(f->main_mix));
	f->main_mix.ovi.fps_num = c->main_fps_num;
	f->main_mix.ovi.fps_den = c->main_fps_den;
	f->main_mix.ovi.base_width = 0x5151;
	f->main_mix.ovi.output_width = 77;
	f->main_mix.ovi.gpu_conversion = true;

	memset(&f->mix, 0, sizeof(f->mix));
	f->mix.gpu_was_active = c->gpu_was_active != 0;
	f->mix.raw_was_active = c->raw_was_active != 0;
	f->mix.was_active = c->was_active != 0;
	f->mix.gpu_encoder_tearing_down = c->tearing_down != 0;
	f->mix.video = c->video_armed ? (video_t *)(void *)&f->video_token : NULL;
	f->mix.gpu_conversion = c->mix_gpu_conversion != 0;
	f->mix.ovi.fps_num = c->mix_fps_num;
	f->mix.ovi.fps_den = c->mix_fps_den;
	f->mix.ovi.base_width = 0x4242;
	f->mix.ovi.base_height = 0x4343;
	f->mix.ovi.output_width = 33;
	f->mix.ovi.output_height = 44;
	f->mix.ovi.gpu_conversion = c->gpu_conversion == 0;

	memset(&f->info, 0, sizeof(f->info));
	f->info.fps_num = c->fps_num;
	f->info.fps_den = c->fps_den;
	f->info.base_width = c->base_width;
	f->info.base_height = c->base_height;
	f->info.output_width = c->output_width;
	f->info.output_height = c->output_height;
	f->info.output_format = (enum video_format)c->output_format;
	f->info.gpu_conversion = c->gpu_conversion != 0;
	f->info.colorspace = (enum video_colorspace)c->colorspace;
	f->info.range = (enum video_range_type)c->range;

	memset(&f->vi, 0, sizeof(f->vi));
}

void oracle_vmi_free(void)
{
	struct vmi_fixture *f = vmi_f();

	if (f == NULL)
		return;
	if (f->locked) {
		f->locked = false;
		pthread_mutex_unlock(&f->core.video.mixes_mutex);
	}
	pthread_mutex_destroy(&f->core.video.mixes_mutex);
	free(f);
	vmi_current = NULL;
}

void oracle_vmi_state(struct vmi_state *out)
{
	struct vmi_fixture *f = vmi_f();

	memset(out, 0, sizeof(*out));
	if (f == NULL)
		return;
	out->ovi_fps_num = f->mix.ovi.fps_num;
	out->ovi_fps_den = f->mix.ovi.fps_den;
	out->ovi_base_width = f->mix.ovi.base_width;
	out->ovi_output_width = f->mix.ovi.output_width;
	out->ovi_gpu_conversion = f->mix.ovi.gpu_conversion ? 1u : 0u;
	out->gpu_conversion = f->mix.gpu_conversion ? 1u : 0u;
	out->gpu_was_active = f->mix.gpu_was_active ? 1u : 0u;
	out->raw_was_active = f->mix.raw_was_active ? 1u : 0u;
	out->was_active = f->mix.was_active ? 1u : 0u;
	out->gpu_encoder_tearing_down = f->mix.gpu_encoder_tearing_down ? 1u : 0u;
	if (f->mix.video == NULL)
		out->video = 0u;
	else if (f->mix.video == (video_t *)(void *)&f->video_token)
		out->video = 1u;
	else if (f->mix.video == (video_t *)(void *)&f->opened_token)
		out->video = 2u;
	else
		out->video = 3u;
	out->locked = f->locked ? 1u : 0u;
	out->main_fps_num = f->main_mix.ovi.fps_num;
	out->main_fps_den = f->main_mix.ovi.fps_den;
}

const char *oracle_vmi_trace(void)
{
	struct vmi_fixture *f = vmi_f();

	return f ? f->log : "";
}

bool oracle_vmi_overflowed(void)
{
	struct vmi_fixture *f = vmi_f();

	return f ? f->overflow : false;
}

const struct obs_video_info *oracle_vmi_info(void)
{
	struct vmi_fixture *f = vmi_f();

	return f ? &f->info : NULL;
}

void *oracle_vmi_mix_ptr(void)
{
	struct vmi_fixture *f = vmi_f();

	return f ? &f->mix : NULL;
}

/* The original entry point, over the fixture's caller info. */
void *oracle_vmi_create_c(void)
{
	struct vmi_fixture *f = vmi_f();

	return f ? oracle_obs_create_video_mix(&f->info) : NULL;
}

void oracle_vmi_mark_encoder(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	vmi_mutex_init_value(&video->gpu_encoder_mutex);
}

void oracle_vmi_mark_lifecycle(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	vmi_mutex_init_value(&video->gpu_encoder_lifecycle_mutex);
}

void oracle_vmi_make_video_info(void *ovi)
{
	struct vmi_fixture *f = vmi_f();

	if (f)
		vmi_make_video_info(&f->vi, (struct obs_video_info *)ovi);
}

void oracle_vmi_copy_ovi(void *mix, void *ovi)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	video->ovi = *(struct obs_video_info *)ovi;
}

void oracle_vmi_lock_mixes(void)
{
	struct obs_core *core = vmi_read_core();

	if (core)
		vmi_lock(&core->video.mixes_mutex);
}

size_t oracle_vmi_mix_count(void)
{
	struct obs_core *core = vmi_read_core();

	return core ? core->video.mixes.num : 0;
}

/* The share alone: the safe core asks for it only above a zero count, as the
 * original's `num &&` does, and reads the core where the original does: once
 * for the main canvas test and once, with a main mix present, for its info. */
void oracle_vmi_share_main_fps(void *mix)
{
	struct obs_core *core = vmi_read_core();
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	if (core && core->data.main_canvas->mix) {
		struct obs_video_info main_ovi = vmi_read_core()->data.main_canvas->mix->ovi;
		video->ovi.fps_num = main_ovi.fps_num;
		video->ovi.fps_den = main_ovi.fps_den;
	}
}

void oracle_vmi_unlock_mixes(void)
{
	struct obs_core *core = vmi_read_core();

	if (core)
		vmi_unlock(&core->video.mixes_mutex);
}

bool oracle_vmi_set_gpu_conversion(void *mix, void *ovi)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	video->gpu_conversion = ((struct obs_video_info *)ovi)->gpu_conversion;
	return video->gpu_conversion;
}

void oracle_vmi_clear_activity(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	video->gpu_was_active = false;
	video->raw_was_active = false;
	video->was_active = false;
}

void oracle_vmi_set_video_matrix(void *mix)
{
	struct vmi_fixture *f = vmi_f();

	if (f)
		vmi_set_video_matrix((struct obs_core_video_mix *)mix, &f->vi);
}

int32_t oracle_vmi_open_video_output(void *mix)
{
	struct vmi_fixture *f = vmi_f();
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	if (f == NULL)
		return VIDEO_OUTPUT_INVALIDPARAM;
	return vmi_video_output_open(&video->video, &f->vi);
}

bool oracle_vmi_init_gpu_encoder_mutex(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	return vmi_mutex_init(&video->gpu_encoder_mutex, NULL) == 0;
}

bool oracle_vmi_init_gpu_encoder_lifecycle_mutex(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	return vmi_mutex_init(&video->gpu_encoder_lifecycle_mutex, NULL) == 0;
}

bool oracle_vmi_init_gpu_encoder_teardown_cond(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	return vmi_cond_init(&video->gpu_encoder_teardown_cond, NULL) == 0;
}

void oracle_vmi_clear_tearing_down(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	video->gpu_encoder_tearing_down = false;
}

void oracle_vmi_enter_graphics(void)
{
	struct obs_core *core = vmi_read_core();

	if (core)
		vmi_enter(core->video.graphics);
}

void oracle_vmi_leave_graphics(void)
{
	vmi_leave();
}

bool oracle_vmi_init_gpu_conversion(void *mix)
{
	return vmi_init_gpu_conversion((struct obs_core_video_mix *)mix);
}

bool oracle_vmi_init_textures(void *mix)
{
	return vmi_init_textures((struct obs_core_video_mix *)mix);
}

void oracle_vmi_free_render_textures(void *mix)
{
	vmi_free_render_textures((struct obs_core_video_mix *)mix);
}

void oracle_vmi_destroy_gpu_encoder_teardown_cond(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	vmi_cond_destroy(&video->gpu_encoder_teardown_cond);
}

void oracle_vmi_destroy_gpu_encoder_lifecycle_mutex(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	vmi_mutex_destroy(&video->gpu_encoder_lifecycle_mutex);
}

void oracle_vmi_destroy_gpu_encoder_mutex(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	vmi_mutex_destroy(&video->gpu_encoder_mutex);
}

void oracle_vmi_close_video_output(void *mix)
{
	struct obs_core_video_mix *video = (struct obs_core_video_mix *)mix;

	vmi_video_close(video->video);
	video->video = NULL;
}

/* The module's seven log lines, in the C's order. */
static const char *const vmi_messages[VMI_MESSAGES] = {
	"Invalid video parameters specified",
	"Could not open video output",
	"Could not initialize GPU encoder mutex",
	"Could not initialize GPU encoder lifecycle mutex",
	"Could not initialize GPU encoder teardown condition variable",
	"Could not initialize GPU video conversion textures",
	"Could not initialize video mix textures",
};

void oracle_vmi_log(int32_t which)
{
	if (which < 0 || which >= VMI_MESSAGES)
		return;
	vmi_blog(LOG_ERROR, vmi_messages[which]);
}

void *oracle_vmi_alloc_mix(void)
{
	return vmi_bzalloc(sizeof(struct obs_core_video_mix));
}

void oracle_vmi_free_mix(void *mix)
{
	vmi_bfree(mix);
}
