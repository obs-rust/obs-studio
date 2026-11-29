/* Tier 3: the unchanged extracted render_filter_bypass() and
 * render_filter_tex() behind their hidden wrappers
 * (libobs/obs-source-filter-draw.c.h), renamed oracle_*, and the production
 * adapters the Rust shim calls (obs-source-filter-draw-fields.c.h, under
 * their real names, the one definition of each in the test binaries).
 *
 * Both compile against the same recording stand-ins for every call they
 * make (the technique and "image" lookups, linear and framebuffer sRGB, the
 * texture setters, the technique and pass begins and ends, the target's
 * render and the sprite): each records what it is given as an index and
 * answers from the case. Framebuffer sRGB is the fixture's state, set by
 * the enable stand-in and reported after the call. */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define SFD_EVENTS 40
/* An index for NULL, and for a pointer that is none of the fixture's. */
#define SFD_NULL 0xfe
#define SFD_OTHER 0xff

/* The technique names a case can pass, and how a call's name is recorded:
 * 0 NULL, 1 "Draw", 2 "DrawAlphaDivide", 3 "", 4 any other. */
static const char *const sfd_names[] = {NULL, "Draw", "DrawAlphaDivide", ""};

/* One call: `tex` true for the texture draw, false for the bypass, with
 * the fixture's target (or NULL when `target` is false), texture (or NULL),
 * effect (or NULL), `width`, `height` and name `name` (an index into
 * sfd_names). The technique lookup answers the fixture's technique when
 * `technique` is set, the "image" lookup its parameter when `image` is set,
 * linear sRGB `linear`; framebuffer sRGB starts as `framebuffer`; begin
 * answers `passes`. */
struct sfd_case {
	bool tex;
	bool target;
	bool texture;
	bool effect;
	bool technique;
	bool image;
	bool linear;
	bool framebuffer;
	uint8_t name;
	uint32_t width;
	uint32_t height;
	uint64_t passes;
};

/* What one side did: each call in order as {kind, a, b, c, d}, and
 * framebuffer sRGB after. */
struct sfd_result {
	uint32_t events;
	int64_t trace[SFD_EVENTS][5];
	bool framebuffer;
};

struct sfd_fixture {
	char target;
	char texture;
	char effect;
	char technique;
	char image;
	bool framebuffer;
	const struct sfd_case *c;
	struct sfd_result *out;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct sfd_fixture *sfd_current;

static int64_t sfd_index(const void *ptr, const void *mine)
{
	if (!ptr)
		return SFD_NULL;
	return ptr == mine ? 1 : SFD_OTHER;
}

static int64_t sfd_name_index(const char *name)
{
	for (size_t i = 0; i < sizeof(sfd_names) / sizeof(sfd_names[0]); i++) {
		if (name == sfd_names[i])
			return (int64_t)i;
	}
	return 4;
}

static void sfd_event(int64_t kind, int64_t a, int64_t b, int64_t c, int64_t d)
{
	struct sfd_result *out = sfd_current->out;
	if (out->events < SFD_EVENTS) {
		out->trace[out->events][0] = kind;
		out->trace[out->events][1] = a;
		out->trace[out->events][2] = b;
		out->trace[out->events][3] = c;
		out->trace[out->events][4] = d;
	}
	out->events++;
}

/* ------------------------------------------------------------------------- */
/* the stand-ins */

gs_technique_t *sfd_get_technique(const gs_effect_t *effect, const char *name);
gs_technique_t *sfd_get_technique(const gs_effect_t *effect, const char *name)
{
	struct sfd_fixture *f = sfd_current;
	sfd_event('G', sfd_index(effect, &f->effect), sfd_name_index(name), 0, 0);
	return f->c->technique ? (gs_technique_t *)&f->technique : NULL;
}

gs_eparam_t *sfd_get_param_by_name(const gs_effect_t *effect, const char *name);
gs_eparam_t *sfd_get_param_by_name(const gs_effect_t *effect, const char *name)
{
	struct sfd_fixture *f = sfd_current;
	sfd_event('P', sfd_index(effect, &f->effect), name && strcmp(name, "image") == 0, 0, 0);
	return f->c->image ? (gs_eparam_t *)&f->image : NULL;
}

bool sfd_get_linear_srgb(void);
bool sfd_get_linear_srgb(void)
{
	sfd_event('L', 0, 0, 0, 0);
	return sfd_current->c->linear;
}

bool sfd_framebuffer_srgb_enabled(void);
bool sfd_framebuffer_srgb_enabled(void)
{
	sfd_event('F', 0, 0, 0, 0);
	return sfd_current->framebuffer;
}

void sfd_enable_framebuffer_srgb(bool enable);
void sfd_enable_framebuffer_srgb(bool enable)
{
	sfd_event('f', enable, 0, 0, 0);
	sfd_current->framebuffer = enable;
}

void sfd_set_texture_srgb(gs_eparam_t *param, gs_texture_t *val);
void sfd_set_texture_srgb(gs_eparam_t *param, gs_texture_t *val)
{
	struct sfd_fixture *f = sfd_current;
	sfd_event('S', sfd_index(param, &f->image), sfd_index(val, &f->texture), 0, 0);
}

void sfd_set_texture(gs_eparam_t *param, gs_texture_t *val);
void sfd_set_texture(gs_eparam_t *param, gs_texture_t *val)
{
	struct sfd_fixture *f = sfd_current;
	sfd_event('s', sfd_index(param, &f->image), sfd_index(val, &f->texture), 0, 0);
}

size_t sfd_technique_begin(gs_technique_t *technique);
size_t sfd_technique_begin(gs_technique_t *technique)
{
	struct sfd_fixture *f = sfd_current;
	sfd_event('B', sfd_index(technique, &f->technique), 0, 0, 0);
	return (size_t)f->c->passes;
}

bool sfd_technique_begin_pass(gs_technique_t *technique, size_t pass);
bool sfd_technique_begin_pass(gs_technique_t *technique, size_t pass)
{
	struct sfd_fixture *f = sfd_current;
	sfd_event('b', sfd_index(technique, &f->technique), (int64_t)pass, 0, 0);
	return true;
}

void sfd_video_render(obs_source_t *source);
void sfd_video_render(obs_source_t *source)
{
	struct sfd_fixture *f = sfd_current;
	sfd_event('R', sfd_index(source, &f->target), 0, 0, 0);
}

void sfd_draw_sprite(gs_texture_t *tex, uint32_t flip, uint32_t width, uint32_t height);
void sfd_draw_sprite(gs_texture_t *tex, uint32_t flip, uint32_t width, uint32_t height)
{
	struct sfd_fixture *f = sfd_current;
	sfd_event('D', sfd_index(tex, &f->texture), flip, width, height);
}

void sfd_technique_end_pass(gs_technique_t *technique);
void sfd_technique_end_pass(gs_technique_t *technique)
{
	struct sfd_fixture *f = sfd_current;
	sfd_event('e', sfd_index(technique, &f->technique), 0, 0, 0);
}

void sfd_technique_end(gs_technique_t *technique);
void sfd_technique_end(gs_technique_t *technique)
{
	struct sfd_fixture *f = sfd_current;
	sfd_event('E', sfd_index(technique, &f->technique), 0, 0, 0);
}

/* ------------------------------------------------------------------------- */
/* the original and the production adapters, over the stand-ins */

#define gs_effect_get_technique sfd_get_technique
#define gs_effect_get_param_by_name sfd_get_param_by_name
#define gs_get_linear_srgb sfd_get_linear_srgb
#define gs_framebuffer_srgb_enabled sfd_framebuffer_srgb_enabled
#define gs_enable_framebuffer_srgb sfd_enable_framebuffer_srgb
#define gs_effect_set_texture_srgb sfd_set_texture_srgb
#define gs_effect_set_texture sfd_set_texture
#define gs_technique_begin sfd_technique_begin
#define gs_technique_begin_pass sfd_technique_begin_pass
#define obs_source_video_render sfd_video_render
#define gs_draw_sprite sfd_draw_sprite
#define gs_technique_end_pass sfd_technique_end_pass
#define gs_technique_end sfd_technique_end
#define obs_source_process_filter_end_render_bypass oracle_obs_source_process_filter_end_render_bypass
#define obs_source_process_filter_end_render_tex oracle_obs_source_process_filter_end_render_tex
#include "source-filter-draw.inc"
#undef obs_source_process_filter_end_render_tex
#undef obs_source_process_filter_end_render_bypass
#include "source_filter_draw_fields.inc"
#undef gs_technique_end
#undef gs_technique_end_pass
#undef gs_draw_sprite
#undef obs_source_video_render
#undef gs_technique_begin_pass
#undef gs_technique_begin
#undef gs_effect_set_texture
#undef gs_effect_set_texture_srgb
#undef gs_enable_framebuffer_srgb
#undef gs_framebuffer_srgb_enabled
#undef gs_get_linear_srgb
#undef gs_effect_get_param_by_name
#undef gs_effect_get_technique

/* ------------------------------------------------------------------------- */
/* the parity run */

typedef void (*sfd_bypass)(obs_source_t *, gs_effect_t *, const char *);
typedef void (*sfd_tex)(gs_texture_t *, gs_effect_t *, uint32_t, uint32_t, const char *);

/* The originals, for the parity test's other side. */
sfd_bypass oracle_source_filter_draw_bypass_original(void);
sfd_bypass oracle_source_filter_draw_bypass_original(void)
{
	return oracle_obs_source_process_filter_end_render_bypass;
}

sfd_tex oracle_source_filter_draw_tex_original(void);
sfd_tex oracle_source_filter_draw_tex_original(void)
{
	return oracle_obs_source_process_filter_end_render_tex;
}

/* Runs one case through `tex` (c->tex true) or `bypass` (false) on a fresh
 * fixture. False when the fixture could not be built. */
bool oracle_source_filter_draw_run(sfd_bypass bypass, sfd_tex tex, const struct sfd_case *c, struct sfd_result *out);
bool oracle_source_filter_draw_run(sfd_bypass bypass, sfd_tex tex, const struct sfd_case *c, struct sfd_result *out)
{
	struct sfd_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		return false;
	memset(out, 0, sizeof(*out));
	f->c = c;
	f->out = out;
	f->framebuffer = c->framebuffer;
	sfd_current = f;

	gs_effect_t *effect = c->effect ? (gs_effect_t *)&f->effect : NULL;
	const char *name = c->name < sizeof(sfd_names) / sizeof(sfd_names[0]) ? sfd_names[c->name] : NULL;
	if (c->tex)
		tex(c->texture ? (gs_texture_t *)&f->texture : NULL, effect, c->width, c->height, name);
	else
		bypass(c->target ? (obs_source_t *)&f->target : NULL, effect, name);

	sfd_current = NULL;
	out->framebuffer = f->framebuffer;
	free(f);
	return true;
}
