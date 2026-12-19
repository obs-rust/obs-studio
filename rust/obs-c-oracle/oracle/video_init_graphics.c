/* Tier 3 for libobs/obs-video-init-graphics.c.h (#7183): the original C and
 * the Rust safe core of obs_core::video_init_graphics on one fixture.
 *
 * The C reference is the verbatim original, included below, so it reads the
 * fixture's real struct obs_core, struct obs_core_video and graphics_t
 * directly. The Rust side reaches the same fixture through the oracle_vig_*
 * step exports, which call the same recording doubles and the same field
 * adapters, so both runs land in the same log of effects and leave the same
 * state behind: the outer profile, gs_create()'s out slot, module and adapter
 * with its scripted answer, the installed memory hook and the two video
 * levels, the shader profile, the entered and left context, every found,
 * created, stored and freed effect (the default-rectangle one gated on the
 * first gs_get_device_type()), the point sampler with all six fields, the 2x2
 * RGBA transparent texture with its 16 zero bytes, the second independent
 * gs_get_device_type() and every read of the success predicate, and the
 * unconditional context leave and two profile ends.
 *
 * The fixture is calloc'd on this thread. Its effect, sampler and texture
 * tokens are distinct addresses that are never dereferenced; obs_find_data_file
 * returns the fixture's found buffer holding "path/<file>", and bfree is
 * recorded without releasing it.
 *
 * Compared: the effect log of both runs, the returned code and the state
 * after the run (the graphics pointer, memory hook, level bit patterns, all
 * eleven effect slots, point sampler, transparent texture and the number of
 * effect and device-type calls), with stale sentinels before an untouched
 * field. No intentional differences. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "libobs/build/libobs.pch.h"

#define VIG_LOG 16384
#define VIG_EFFECTS 11

/* One initialization's script and the values it works on. */
struct vig_case {
	/* gs_create()'s answer. */
	int32_t create_rc;
	/* First and second gs_get_device_type()'s answers. */
	int32_t device_type_1;
	int32_t device_type_2;
	/* The caller's struct obs_video_info: module string choice and adapter. */
	uint32_t module_kind;
	uint32_t adapter;
	/* Bit i fails the i-th gs_effect_create_from_file() call. */
	uint32_t fail_effect_mask;
	/* gs_samplerstate_create() and gs_texture_create() answers. */
	uint32_t sampler_ok;
	uint32_t texture_ok;
};

/* The video state after one run, as both sides read it. */
struct vig_state {
	/* 0 NULL, 1 the fixture's graphics, 99 anything else. */
	uint32_t graphics;
	/* 0 NULL, 1 gpu_memory_hook, 2 stale hook, 99 anything else. */
	uint32_t memory_hook;
	uint32_t sdr_white_level;
	uint32_t hdr_nominal_peak_level;
	/* 0 NULL, 2 stale token, 10 + i effect token i, 99 anything else. */
	uint32_t default_effect;
	uint32_t default_rect_effect;
	uint32_t opaque_effect;
	uint32_t solid_effect;
	uint32_t repeat_effect;
	uint32_t conversion_effect;
	uint32_t bicubic_effect;
	uint32_t lanczos_effect;
	uint32_t area_effect;
	uint32_t bilinear_lowres_effect;
	uint32_t premultiplied_alpha_effect;
	/* 0 NULL, 1 token, 2 stale token, 99 anything else. */
	uint32_t point_sampler;
	uint32_t transparent_texture;
	/* How many effect creations and device-type queries were made. */
	uint32_t effect_calls;
	uint32_t device_calls;
};

struct vig_fixture {
	struct obs_core core;
	graphics_t graphics;
	struct obs_video_info info;
	struct vig_case c;
	struct gs_memory_hook stale_hook;
	char stale_token;
	char effect_tokens[VIG_EFFECTS];
	char sampler_token;
	char texture_token;
	char found[128];
	uint32_t effect_calls;
	uint32_t device_calls;
	size_t log_len;
	bool overflow;
	char log[VIG_LOG];
};

static _Thread_local struct vig_fixture *vig_current;

static struct vig_fixture *vig_f(void)
{
	return vig_current;
}

static struct obs_core *vig_core(void)
{
	struct vig_fixture *f = vig_f();

	return f ? &f->core : NULL;
}

static void vig_put(const char *text)
{
	struct vig_fixture *f = vig_f();
	size_t len = strlen(text);

	if (!f)
		return;
	if (f->log_len + len + 2 >= VIG_LOG) {
		f->overflow = true;
		return;
	}
	if (f->log_len)
		f->log[f->log_len++] = ' ';
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

/* `key=value`, one token even when the value holds spaces (quoted). */
static void vig_put_pair(const char *key, const char *value, bool quote)
{
	struct vig_fixture *f = vig_f();
	size_t klen;
	size_t vlen;

	if (!f)
		return;
	klen = strlen(key);
	vlen = strlen(value);
	if (f->log_len + klen + vlen + 5 >= VIG_LOG) {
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

static void vig_kv(const char *key, const char *value)
{
	vig_put_pair(key, value, false);
}

static void vig_kvq(const char *key, const char *value)
{
	vig_put_pair(key, value, true);
}

static void vig_kvu(const char *key, unsigned long long value)
{
	char digits[32];
	size_t at = sizeof(digits) - 1;

	digits[at] = '\0';
	do {
		digits[--at] = (char)('0' + value % 10);
		value /= 10;
	} while (value && at);
	vig_put_pair(key, digits + at, false);
}

static void vig_kvi(const char *key, long long value)
{
	char digits[32];
	size_t at = sizeof(digits) - 1;
	unsigned long long mag;

	digits[at] = '\0';
	mag = value < 0 ? (unsigned long long)(-(value + 1)) + 1 : (unsigned long long)value;
	do {
		digits[--at] = (char)('0' + mag % 10);
		mag /= 10;
	} while (mag && at);
	if (value < 0 && at)
		digits[--at] = '-';
	vig_put_pair(key, digits + at, false);
}

/* The steps that leave the module, in the names the original used. The
 * reference file and the field adapters are both in this unit, so one
 * definition answers both. */

static void vig_profile_start(const char *name)
{
	vig_put_pair("profile_start", name ? name : "(null)", true);
}

static void vig_profile_end(const char *name)
{
	vig_put_pair("profile_end", name ? name : "(null)", true);
}

static int vig_gs_create(graphics_t **out, const char *module, uint32_t adapter)
{
	struct vig_fixture *f = vig_f();
	int answer = f ? f->c.create_rc : GS_SUCCESS;

	vig_put("gs_create");
	vig_kv("out", f && out == &f->core.video.graphics ? "same" : "other");
	vig_kvq("module", module ? module : "(null)");
	vig_kvu("adapter", adapter);
	vig_kvi("ret", answer);
	if (f && answer == GS_SUCCESS && out)
		*out = &f->graphics;
	return answer;
}

static void vig_enter(graphics_t *graphics)
{
	struct vig_fixture *f = vig_f();

	vig_put("enter");
	if (f && graphics && graphics == (graphics_t *)(void *)&f->graphics && graphics == f->core.video.graphics)
		vig_kv("context", "same");
	else if (!graphics)
		vig_kv("context", "null");
	else
		vig_kv("context", "other");
}

static void vig_leave(void)
{
	vig_put("leave");
}

static char *vig_find_data_file(const char *file)
{
	struct vig_fixture *f = vig_f();
	size_t n;

	vig_put("find");
	vig_kvq("file", file ? file : "(null)");
	if (!f || !file) {
		vig_kv("ret", "null");
		return NULL;
	}
	n = strlen(file);
	if (n > sizeof(f->found) - 7)
		n = sizeof(f->found) - 7;
	memcpy(f->found, "path/", 5);
	memcpy(f->found + 5, file, n);
	f->found[5 + n] = '\0';
	vig_kvq("ret", f->found);
	return f->found;
}

static gs_effect_t *vig_effect_create_from_file(const char *filename, char **error_string)
{
	struct vig_fixture *f = vig_f();
	uint32_t call = f ? f->effect_calls++ : 0;
	bool ok = f && call < VIG_EFFECTS && (f->c.fail_effect_mask & (1u << call)) == 0;

	vig_put("load_effect");
	vig_kvq("file", filename ? filename : "(null)");
	vig_kv("error", error_string == NULL ? "null" : "set");
	vig_kvu("call", call);
	vig_kvu("ret", ok ? call + 1 : 0);
	return ok ? (gs_effect_t *)(void *)&f->effect_tokens[call] : NULL;
}

static void vig_bfree(void *ptr)
{
	struct vig_fixture *f = vig_f();

	vig_put("free");
	if (f && ptr == (void *)f->found)
		vig_kvq("file", f->found);
	else
		vig_kv("file", ptr ? "other" : "null");
}

static int vig_device_type(void)
{
	struct vig_fixture *f = vig_f();
	int answer = 0;

	if (f) {
		answer = f->device_calls == 0 ? f->c.device_type_1 : f->c.device_type_2;
		f->device_calls++;
	}
	vig_put("device_type");
	vig_kvi("ret", answer);
	return answer;
}

static gs_samplerstate_t *vig_samplerstate_create(const struct gs_sampler_info *info)
{
	struct vig_fixture *f = vig_f();
	bool ok = f && f->c.sampler_ok;

	vig_put("sampler");
	if (info) {
		vig_kvi("filter", (int)info->filter);
		vig_kvi("address_u", (int)info->address_u);
		vig_kvi("address_v", (int)info->address_v);
		vig_kvi("address_w", (int)info->address_w);
		vig_kvi("max_anisotropy", info->max_anisotropy);
		vig_kvu("border_color", info->border_color);
	} else {
		vig_kv("info", "null");
	}
	vig_kv("ret", ok ? "token" : "null");
	return ok ? (gs_samplerstate_t *)(void *)&f->sampler_token : NULL;
}

static gs_texture_t *vig_texture_create(uint32_t width, uint32_t height, enum gs_color_format format, uint32_t levels,
					const uint8_t **data, uint32_t flags)
{
	struct vig_fixture *f = vig_f();
	bool ok = f && f->c.texture_ok;
	const char *data_desc = "null";

	vig_put("texture");
	vig_kvu("width", width);
	vig_kvu("height", height);
	vig_kvi("format", (int)format);
	vig_kvu("levels", levels);
	if (data) {
		if (!data[0]) {
			data_desc = "null-plane";
		} else {
			bool zero = true;
			uint32_t i;

			for (i = 0; i < 16; i++) {
				if (data[0][i] != 0) {
					zero = false;
					break;
				}
			}
			data_desc = zero ? "zero16" : "other";
		}
	}
	vig_kv("data", data_desc);
	vig_kvu("flags", flags);
	vig_kv("ret", ok ? "token" : "null");
	return ok ? (gs_texture_t *)(void *)&f->texture_token : NULL;
}

/* The precompiled header above has already read obs-internal.h and
 * obs-video-init-graphics.h, so the includes below declare nothing: the
 * renamed definition needs its own prototype (-Wmissing-prototypes). */
#define profile_start vig_profile_start
#define profile_end vig_profile_end
#define gs_create vig_gs_create
#define gs_enter_context vig_enter
#define gs_leave_context vig_leave
#define gs_get_device_type vig_device_type
#define obs_find_data_file vig_find_data_file
#define gs_effect_create_from_file vig_effect_create_from_file
#define bfree vig_bfree
#define gs_samplerstate_create vig_samplerstate_create
#define gs_texture_create vig_texture_create
#define obs vig_core()
#define obs_init_graphics oracle_vig_init_graphics

int oracle_vig_init_graphics(struct obs_video_info *ovi);

#include "libobs/obs-video-init-graphics.c.h"

/* The real adapters: the Rust shims call these names, and inside this macro
 * region their own reads of `obs` reach the fixture. */
#include "libobs/obs-video-init-graphics-fields.c.h"

#undef obs_init_graphics
#undef obs
#undef gs_texture_create
#undef gs_samplerstate_create
#undef bfree
#undef gs_effect_create_from_file
#undef obs_find_data_file
#undef gs_get_device_type
#undef gs_leave_context
#undef gs_enter_context
#undef gs_create
#undef profile_end
#undef profile_start

/* ---- the fixture and the steps the Rust side takes ---------------------- */

void oracle_vig_arm(const struct vig_case *c);
void oracle_vig_free(void);
void oracle_vig_state(struct vig_state *out);
const char *oracle_vig_trace(void);
bool oracle_vig_overflowed(void);
const struct obs_video_info *oracle_vig_info(void);
int oracle_vig_init_c(void);
int oracle_vig_create_graphics(const struct obs_video_info *ovi);
void oracle_vig_set_memory_hook(void);
void oracle_vig_set_sdr_white_level(float level);
void oracle_vig_set_hdr_nominal_peak_level(float level);
void oracle_vig_enter_context(void);
void oracle_vig_leave_context(void);
char *oracle_vig_find_data_file(const char *file);
void *oracle_vig_effect_create_from_file(const char *filename);
void oracle_vig_bfree(void *filename);
void oracle_vig_profile_start(const char *name);
void oracle_vig_profile_end(const char *name);
int oracle_vig_device_type(void);
void *oracle_vig_samplerstate_create(int filter, int address_u, int address_v, int address_w, int max_anisotropy,
				     uint32_t border_color);
void *oracle_vig_texture_create(uint32_t width, uint32_t height, int format, uint32_t levels, const uint8_t *data,
				uint32_t flags);
void oracle_vig_store_effect(int which, void *effect);
void *oracle_vig_effect(int which);
void oracle_vig_store_point_sampler(void *sampler);
void *oracle_vig_point_sampler(void);
void oracle_vig_store_transparent_texture(void *texture);
void *oracle_vig_transparent_texture(void);

static const char *vig_module_name(uint32_t kind)
{
	switch (kind) {
	case 0:
		return "graphics-module-a";
	case 1:
		return "graphics-module-b";
	default:
		return "graphics-module-other";
	}
}

void oracle_vig_arm(const struct vig_case *c)
{
	struct vig_fixture *f = vig_f();
	gs_effect_t *stale_effect;
	gs_samplerstate_t *stale_sampler;
	gs_texture_t *stale_texture;

	if (f)
		free(f);
	f = calloc(1, sizeof(*f));
	vig_current = f;
	if (!f)
		return;
	f->c = *c;

	stale_effect = (gs_effect_t *)(void *)&f->stale_token;
	stale_sampler = (gs_samplerstate_t *)(void *)&f->stale_token;
	stale_texture = (gs_texture_t *)(void *)&f->stale_token;

	f->core.video.graphics = NULL;
	f->core.video.default_effect = stale_effect;
	f->core.video.default_rect_effect = stale_effect;
	f->core.video.opaque_effect = stale_effect;
	f->core.video.solid_effect = stale_effect;
	f->core.video.repeat_effect = stale_effect;
	f->core.video.conversion_effect = stale_effect;
	f->core.video.bicubic_effect = stale_effect;
	f->core.video.lanczos_effect = stale_effect;
	f->core.video.area_effect = stale_effect;
	f->core.video.bilinear_lowres_effect = stale_effect;
	f->core.video.premultiplied_alpha_effect = stale_effect;
	f->core.video.point_sampler = stale_sampler;
	f->core.video.transparent_texture = stale_texture;
	f->core.video.sdr_white_level = -12.5f;
	f->core.video.hdr_nominal_peak_level = 42.25f;
	f->graphics.memory_hook = &f->stale_hook;

	memset(&f->info, 0, sizeof(f->info));
	f->info.graphics_module = vig_module_name(c->module_kind);
	f->info.adapter = c->adapter;
}

void oracle_vig_free(void)
{
	struct vig_fixture *f = vig_f();

	if (!f)
		return;
	free(f);
	vig_current = NULL;
}

const char *oracle_vig_trace(void)
{
	struct vig_fixture *f = vig_f();

	return f ? f->log : "";
}

bool oracle_vig_overflowed(void)
{
	struct vig_fixture *f = vig_f();

	return f ? f->overflow : false;
}

const struct obs_video_info *oracle_vig_info(void)
{
	struct vig_fixture *f = vig_f();

	return f ? &f->info : NULL;
}

int oracle_vig_init_c(void)
{
	struct vig_fixture *f = vig_f();

	return f ? oracle_vig_init_graphics(&f->info) : OBS_VIDEO_FAIL;
}

static uint32_t vig_bits(float value)
{
	uint32_t bits;

	memcpy(&bits, &value, sizeof(bits));
	return bits;
}

static uint32_t vig_graphics_code(const struct vig_fixture *f, const graphics_t *graphics)
{
	if (!graphics)
		return 0;
	if (graphics == &f->graphics)
		return 1;
	return 99;
}

static uint32_t vig_hook_code(const struct vig_fixture *f, const struct gs_memory_hook *hook)
{
	if (!hook)
		return 0;
	if (hook == &gpu_memory_hook)
		return 1;
	if (hook == &f->stale_hook)
		return 2;
	return 99;
}

static uint32_t vig_effect_code(const struct vig_fixture *f, const gs_effect_t *effect)
{
	uint32_t i;

	if (!effect)
		return 0;
	if (effect == (const gs_effect_t *)(const void *)&f->stale_token)
		return 2;
	for (i = 0; i < VIG_EFFECTS; i++) {
		if (effect == (const gs_effect_t *)(const void *)&f->effect_tokens[i])
			return 10 + i;
	}
	return 99;
}

static uint32_t vig_sampler_code(const struct vig_fixture *f, const gs_samplerstate_t *sampler)
{
	if (!sampler)
		return 0;
	if (sampler == (const gs_samplerstate_t *)(const void *)&f->sampler_token)
		return 1;
	if (sampler == (const gs_samplerstate_t *)(const void *)&f->stale_token)
		return 2;
	return 99;
}

static uint32_t vig_texture_code(const struct vig_fixture *f, const gs_texture_t *texture)
{
	if (!texture)
		return 0;
	if (texture == (const gs_texture_t *)(const void *)&f->texture_token)
		return 1;
	if (texture == (const gs_texture_t *)(const void *)&f->stale_token)
		return 2;
	return 99;
}

void oracle_vig_state(struct vig_state *out)
{
	struct vig_fixture *f = vig_f();

	memset(out, 0, sizeof(*out));
	if (!f)
		return;
	out->graphics = vig_graphics_code(f, f->core.video.graphics);
	out->memory_hook = vig_hook_code(f, f->graphics.memory_hook);
	out->sdr_white_level = vig_bits(f->core.video.sdr_white_level);
	out->hdr_nominal_peak_level = vig_bits(f->core.video.hdr_nominal_peak_level);
	out->default_effect = vig_effect_code(f, f->core.video.default_effect);
	out->default_rect_effect = vig_effect_code(f, f->core.video.default_rect_effect);
	out->opaque_effect = vig_effect_code(f, f->core.video.opaque_effect);
	out->solid_effect = vig_effect_code(f, f->core.video.solid_effect);
	out->repeat_effect = vig_effect_code(f, f->core.video.repeat_effect);
	out->conversion_effect = vig_effect_code(f, f->core.video.conversion_effect);
	out->bicubic_effect = vig_effect_code(f, f->core.video.bicubic_effect);
	out->lanczos_effect = vig_effect_code(f, f->core.video.lanczos_effect);
	out->area_effect = vig_effect_code(f, f->core.video.area_effect);
	out->bilinear_lowres_effect = vig_effect_code(f, f->core.video.bilinear_lowres_effect);
	out->premultiplied_alpha_effect = vig_effect_code(f, f->core.video.premultiplied_alpha_effect);
	out->point_sampler = vig_sampler_code(f, f->core.video.point_sampler);
	out->transparent_texture = vig_texture_code(f, f->core.video.transparent_texture);
	out->effect_calls = f->effect_calls;
	out->device_calls = f->device_calls;
}

int oracle_vig_create_graphics(const struct obs_video_info *ovi)
{
	struct vig_fixture *f = vig_f();

	if (!f || !ovi)
		return OBS_VIDEO_FAIL;
	return vig_gs_create(obs_video_init_graphics_graphics_slot(&f->core.video), ovi->graphics_module, ovi->adapter);
}

void oracle_vig_set_memory_hook(void)
{
	struct vig_fixture *f = vig_f();

	if (f)
		obs_video_init_graphics_store_memory_hook(&f->core.video, &gpu_memory_hook);
}

void oracle_vig_set_sdr_white_level(float level)
{
	struct vig_fixture *f = vig_f();

	if (f)
		obs_video_init_graphics_store_sdr_white_level(&f->core.video, level);
}

void oracle_vig_set_hdr_nominal_peak_level(float level)
{
	struct vig_fixture *f = vig_f();

	if (f)
		obs_video_init_graphics_store_hdr_nominal_peak_level(&f->core.video, level);
}

void oracle_vig_enter_context(void)
{
	struct vig_fixture *f = vig_f();

	vig_enter(f ? obs_video_init_graphics_graphics(&f->core.video) : NULL);
}

void oracle_vig_leave_context(void)
{
	vig_leave();
}

char *oracle_vig_find_data_file(const char *file)
{
	return vig_find_data_file(file);
}

void *oracle_vig_effect_create_from_file(const char *filename)
{
	return vig_effect_create_from_file(filename, NULL);
}

void oracle_vig_bfree(void *filename)
{
	vig_bfree(filename);
}

void oracle_vig_profile_start(const char *name)
{
	vig_profile_start(name);
}

void oracle_vig_profile_end(const char *name)
{
	vig_profile_end(name);
}

int oracle_vig_device_type(void)
{
	return vig_device_type();
}

void *oracle_vig_samplerstate_create(int filter, int address_u, int address_v, int address_w, int max_anisotropy,
				     uint32_t border_color)
{
	struct gs_sampler_info info = {0};

	info.filter = (enum gs_sample_filter)filter;
	info.address_u = (enum gs_address_mode)address_u;
	info.address_v = (enum gs_address_mode)address_v;
	info.address_w = (enum gs_address_mode)address_w;
	info.max_anisotropy = max_anisotropy;
	info.border_color = border_color;
	return vig_samplerstate_create(&info);
}

void *oracle_vig_texture_create(uint32_t width, uint32_t height, int format, uint32_t levels, const uint8_t *data,
				uint32_t flags)
{
	const uint8_t *planes[1];
	const uint8_t **planes_arg = NULL;

	planes[0] = data;
	if (data)
		planes_arg = planes;
	return vig_texture_create(width, height, (enum gs_color_format)format, levels, planes_arg, flags);
}

void oracle_vig_store_effect(int which, void *effect)
{
	struct vig_fixture *f = vig_f();
	gs_effect_t *value = (gs_effect_t *)effect;

	if (!f)
		return;
	switch (which) {
	case 0:
		obs_video_init_graphics_store_default_effect(&f->core.video, value);
		break;
	case 1:
		obs_video_init_graphics_store_default_rect_effect(&f->core.video, value);
		break;
	case 2:
		obs_video_init_graphics_store_opaque_effect(&f->core.video, value);
		break;
	case 3:
		obs_video_init_graphics_store_solid_effect(&f->core.video, value);
		break;
	case 4:
		obs_video_init_graphics_store_repeat_effect(&f->core.video, value);
		break;
	case 5:
		obs_video_init_graphics_store_conversion_effect(&f->core.video, value);
		break;
	case 6:
		obs_video_init_graphics_store_bicubic_effect(&f->core.video, value);
		break;
	case 7:
		obs_video_init_graphics_store_lanczos_effect(&f->core.video, value);
		break;
	case 8:
		obs_video_init_graphics_store_area_effect(&f->core.video, value);
		break;
	case 9:
		obs_video_init_graphics_store_bilinear_lowres_effect(&f->core.video, value);
		break;
	case 10:
		obs_video_init_graphics_store_premultiplied_alpha_effect(&f->core.video, value);
		break;
	default:
		break;
	}
}

void *oracle_vig_effect(int which)
{
	struct vig_fixture *f = vig_f();

	if (!f)
		return NULL;
	switch (which) {
	case 0:
		return obs_video_init_graphics_default_effect(&f->core.video);
	case 1:
		return obs_video_init_graphics_default_rect_effect(&f->core.video);
	case 2:
		return obs_video_init_graphics_opaque_effect(&f->core.video);
	case 3:
		return obs_video_init_graphics_solid_effect(&f->core.video);
	case 4:
		return obs_video_init_graphics_repeat_effect(&f->core.video);
	case 5:
		return obs_video_init_graphics_conversion_effect(&f->core.video);
	case 6:
		return obs_video_init_graphics_bicubic_effect(&f->core.video);
	case 7:
		return obs_video_init_graphics_lanczos_effect(&f->core.video);
	case 8:
		return obs_video_init_graphics_area_effect(&f->core.video);
	case 9:
		return obs_video_init_graphics_bilinear_lowres_effect(&f->core.video);
	case 10:
		return obs_video_init_graphics_premultiplied_alpha_effect(&f->core.video);
	default:
		return NULL;
	}
}

void oracle_vig_store_point_sampler(void *sampler)
{
	struct vig_fixture *f = vig_f();

	if (f)
		obs_video_init_graphics_store_point_sampler(&f->core.video, (gs_samplerstate_t *)sampler);
}

void *oracle_vig_point_sampler(void)
{
	struct vig_fixture *f = vig_f();

	return f ? obs_video_init_graphics_point_sampler(&f->core.video) : NULL;
}

void oracle_vig_store_transparent_texture(void *texture)
{
	struct vig_fixture *f = vig_f();

	if (f)
		obs_video_init_graphics_store_transparent_texture(&f->core.video, (gs_texture_t *)texture);
}

void *oracle_vig_transparent_texture(void)
{
	struct vig_fixture *f = vig_f();

	return f ? obs_video_init_graphics_transparent_texture(&f->core.video) : NULL;
}
