/* Tier 3: the unchanged render_item() of libobs/obs-scenes-item-render.c.h
 * (#7313), with render_empty_item_transition(), as
 * oracle_scene_item_render(), against the Rust export
 * obs_scene_item_render_run(). Both run on the same real-layout scene item
 * and source and through the same recording stand-ins for the debug marker
 * (format and name), obs_source_get_name(), gs_get_color_space(),
 * obs_source_get_color_space() (count and preferred space),
 * gs_get_format_from_space(), gs_texrender_get_format(),
 * scene_transition_active(), gs_texrender_destroy() and
 * gs_texrender_create() (format and depth), obs_source_get_width() and
 * obs_source_get_height() (the script says whether each read drifts),
 * gs_texrender_begin_with_color_space(), gs_clear(), gs_ortho(),
 * gs_matrix_scale3f() and gs_matrix_translate3f() (values as bits),
 * obs_transition_set_size(), obs_source_video_render() (which may clear the
 * item's texrender, so a value read once and reused shows),
 * obs_source_set_texcoords_centered(), gs_texrender_end(),
 * gs_set_linear_srgb(), gs_matrix_push(), gs_matrix_mul() (which matrix)
 * and gs_matrix_pop(), and the texture draw (render_item_texture() for the
 * original, obs_scene_item_texture_run() for the adapter: the plan's
 * effect, flags, technique, multiplier and blend row). The original's
 * render plan is the original C (obs-scene-render-plan-batch.c.h over the
 * oracle's obs-scene-render-plan.c.h); the export's is Rust. The export
 * goes through the production adapter
 * (libobs/obs-scenes-item-render-fields.c.h, compiled here). Each call is
 * logged in order with the marker and matrix depth, whether a texrender is
 * being drawn into and the linear sRGB state at it (libobs builds the
 * markers out; here both sides record them), and the item's texrender and
 * the state after the draw are logged last. The original reads the item's
 * fields in one designated initializer, which is unsequenced; those reads
 * have no side effect and are not logged, and their values show through
 * the plan's calls. Planted mutants of the original run through the same
 * probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE

/* The original's render plan in C: the batched plan of
 * obs-scene-render-plan-batch.c.h, over the original per-decision functions
 * the oracle compiles as oracle_obs_scene_render_* (scene_render_plan.c).
 * The names are set before the plan header is first read, so it declares
 * them, and they stay set for the original below. */
#define obs_scene_render_item_plan sir_item_plan
#define obs_scene_render_texrender_size sir_texrender_size
#define obs_scene_render_texture_enabled oracle_obs_scene_render_texture_enabled
#define obs_scene_render_texrender_action oracle_obs_scene_render_texrender_action
#define obs_scene_render_size_empty oracle_obs_scene_render_size_empty
#define obs_scene_render_clear_white oracle_obs_scene_render_clear_white
#define obs_scene_render_blend_row oracle_obs_scene_render_blend_row
#define obs_scene_render_child oracle_obs_scene_render_child
#define obs_scene_render_linear_srgb oracle_obs_scene_render_linear_srgb
#define obs_scene_texcoords_centered oracle_obs_scene_texcoords_centered
#define obs_scene_render_effect oracle_obs_scene_render_effect
#define obs_scene_render_multiplier oracle_obs_scene_render_multiplier
#define obs_scene_render_technique oracle_obs_scene_render_technique
#include "libobs/obs-scene-render-plan-batch.c.h"

#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SIR_TLS __declspec(thread)
#else
#define SIR_TLS _Thread_local
#endif

#define SIR_LOG_MAX 96
#define SIR_NAME "item name"

enum sir_op {
	OP_MARKER_BEGIN = 1,
	OP_MARKER_END,
	OP_NAME,
	OP_CURRENT_SPACE,
	OP_SOURCE_SPACE,
	OP_FORMAT,
	OP_TEXRENDER_FORMAT,
	OP_ACTIVE,
	OP_DESTROY,
	OP_CREATE,
	OP_WIDTH,
	OP_HEIGHT,
	OP_BEGIN,
	OP_CLEAR,
	OP_ORTHO,
	OP_SCALE,
	OP_TRANSLATE,
	OP_SET_SIZE,
	OP_RENDER,
	OP_CENTERED,
	OP_END,
	OP_LINEAR,
	OP_PUSH,
	OP_MUL,
	OP_POP,
	OP_TEXTURE,
	OP_FINAL,
};

/* Script flags. */
#define F_HAS_TEXRENDER (1u << 0)
#define F_CREATE_OK (1u << 1)
#define F_BEGIN_OK (1u << 2)
#define F_USER_VISIBLE (1u << 3)
#define F_HAS_SHOW (1u << 4)
#define F_SHOW_ACTIVE (1u << 5)
#define F_HAS_HIDE (1u << 6)
#define F_HIDE_ACTIVE (1u << 7)
#define F_IS_GROUP (1u << 8)
#define F_HAS_SOURCE (1u << 9)
#define F_GRAPHICS (1u << 10)
#define F_NO_OBS (1u << 11)
#define F_LINEAR (1u << 12)
#define F_CLOBBER (1u << 13)

/* `struct Script` of scene_item_render_parity.rs: no padding. */
struct sir_script {
	float matrix[16];
	float scale_x;
	float scale_y;
	float sdr_white_level;
	int32_t crop[4];
	int32_t bounds_crop[4];
	int32_t scale_filter;
	int32_t blend_method;
	int32_t blend_type;
	int32_t current_space;
	int32_t source_space;
	int32_t texrender_format;
	int32_t source_type;
	uint32_t width;
	uint32_t height;
	uint32_t drift;
	uint32_t flags;
};

struct sir_entry {
	int op;
	long long a;
	long long b;
	long long c;
	long long d;
	long long state;
};

struct sir_log {
	unsigned count;
	struct sir_entry entries[SIR_LOG_MAX];
};

struct sir_world {
	struct obs_core core;
	struct obs_scene_item item;
	struct obs_source source;
	char show;
	char hide;
	char texrenders[2];
	char graphics;
	const struct sir_script *script;
	struct sir_log *log;
	uint32_t reads;
	int marker;
	int matrix;
	bool in_texrender;
	bool linear;
};

static SIR_TLS struct sir_world *sir_current;
static SIR_TLS struct obs_core *rec_obs;

static void record4(int op, long long a, long long b, long long c, long long d)
{
	struct sir_log *log = sir_current->log;
	if (log->count < SIR_LOG_MAX) {
		struct sir_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
		e->c = c;
		e->d = d;
		e->state = (long long)sir_current->marker | ((long long)sir_current->matrix << 4) |
			   ((long long)sir_current->in_texrender << 8) | ((long long)sir_current->linear << 9);
	}
	log->count++;
}

static void record(int op, long long a, long long b)
{
	record4(op, a, b, 0, 0);
}

static long long bits(float f)
{
	uint32_t u;
	memcpy(&u, &f, sizeof(u));
	return (long long)u;
}

static long long pair(float x, float y)
{
	return bits(x) | (bits(y) << 32);
}

static bool flag(uint32_t f)
{
	return (sir_current->script->flags & f) != 0;
}

static long long source_index(const obs_source_t *source)
{
	if (!source)
		return -1;
	if (source == &sir_current->source)
		return 0;
	if (source == (const obs_source_t *)&sir_current->show)
		return 1;
	if (source == (const obs_source_t *)&sir_current->hide)
		return 2;
	return -2;
}

static long long texrender_index(const gs_texrender_t *texrender)
{
	if (!texrender)
		return -1;
	for (long long i = 0; i < 2; i++)
		if (texrender == (const gs_texrender_t *)&sir_current->texrenders[i])
			return i;
	return -2;
}

static void rec_marker_begin(const char *format, const char *name)
{
	record(OP_MARKER_BEGIN, strcmp(format, "Item: %s") == 0, strcmp(name, SIR_NAME) == 0);
	sir_current->marker++;
}

static void rec_marker_end(void)
{
	sir_current->marker--;
	record(OP_MARKER_END, 0, 0);
}

static const char *rec_name(const obs_source_t *source)
{
	record(OP_NAME, source_index(source), 0);
	return SIR_NAME;
}

static enum gs_color_space rec_current_space(void)
{
	record(OP_CURRENT_SPACE, 0, 0);
	return (enum gs_color_space)sir_current->script->current_space;
}

static enum gs_color_space rec_source_space(obs_source_t *source, size_t count,
					    const enum gs_color_space *preferred_spaces)
{
	record4(OP_SOURCE_SPACE, source_index(source), (long long)count,
		preferred_spaces ? (long long)preferred_spaces[0] : -1, 0);
	return (enum gs_color_space)sir_current->script->source_space;
}

/* Distinct from every space, so a format standing for a space shows. */
static enum gs_color_format rec_format(enum gs_color_space space)
{
	record(OP_FORMAT, (long long)space, 0);
	return (enum gs_color_format)(100 + (int)space);
}

static enum gs_color_format rec_texrender_format(const gs_texrender_t *texrender)
{
	record(OP_TEXRENDER_FORMAT, texrender_index(texrender), 0);
	return (enum gs_color_format)sir_current->script->texrender_format;
}

static bool rec_transition_active(obs_source_t *transition)
{
	const long long index = source_index(transition);
	record(OP_ACTIVE, index, 0);
	if (index == 1)
		return flag(F_SHOW_ACTIVE);
	if (index == 2)
		return flag(F_HIDE_ACTIVE);
	return false;
}

static void rec_destroy(gs_texrender_t *texrender)
{
	record(OP_DESTROY, texrender_index(texrender), 0);
}

static gs_texrender_t *rec_create(enum gs_color_format format, enum gs_zstencil_format zsformat)
{
	record(OP_CREATE, (long long)format, (long long)zsformat);
	return flag(F_CREATE_OK) ? (gs_texrender_t *)&sir_current->texrenders[1] : NULL;
}

static uint32_t drifted(uint32_t v)
{
	const uint32_t r = v + sir_current->reads * sir_current->script->drift;
	sir_current->reads++;
	return r;
}

static uint32_t rec_width(const obs_source_t *source)
{
	record(OP_WIDTH, source_index(source), 0);
	return drifted(sir_current->script->width);
}

static uint32_t rec_height(const obs_source_t *source)
{
	record(OP_HEIGHT, source_index(source), 0);
	return drifted(sir_current->script->height);
}

static bool rec_begin(gs_texrender_t *texrender, uint32_t cx, uint32_t cy, enum gs_color_space space)
{
	record4(OP_BEGIN, texrender_index(texrender), (long long)cx, (long long)cy, (long long)space);
	if (!flag(F_BEGIN_OK))
		return false;
	sir_current->in_texrender = true;
	return true;
}

static void rec_clear(uint32_t clear_flags, const struct vec4 *color, float depth, uint8_t stencil)
{
	record4(OP_CLEAR, (long long)clear_flags | ((long long)stencil << 8), pair(color->x, color->y),
		pair(color->z, color->w), bits(depth));
}

static void rec_ortho(float left, float right, float top, float bottom, float znear, float zfar)
{
	record4(OP_ORTHO, pair(left, right), pair(top, bottom), pair(znear, zfar), 0);
}

static void rec_scale(float x, float y, float z)
{
	record(OP_SCALE, pair(x, y), bits(z));
}

static void rec_translate(float x, float y, float z)
{
	record(OP_TRANSLATE, pair(x, y), bits(z));
}

static void rec_set_size(obs_source_t *transition, uint32_t cx, uint32_t cy)
{
	record4(OP_SET_SIZE, source_index(transition), (long long)cx, (long long)cy, 0);
}

static void rec_video_render(obs_source_t *source)
{
	record(OP_RENDER, source_index(source), 0);
	if (flag(F_CLOBBER))
		sir_current->item.item_render = NULL;
}

static void rec_centered(obs_source_t *source, bool centered)
{
	record(OP_CENTERED, source_index(source), centered);
}

static void rec_end(gs_texrender_t *texrender)
{
	record(OP_END, texrender_index(texrender), 0);
	sir_current->in_texrender = false;
}

static bool rec_linear(bool enable)
{
	record(OP_LINEAR, enable, 0);
	const bool previous = sir_current->linear;
	sir_current->linear = enable;
	return previous;
}

static void rec_push(void)
{
	sir_current->matrix++;
	record(OP_PUSH, 0, 0);
}

static void rec_mul(const struct matrix4 *matrix)
{
	record(OP_MUL, matrix == &sir_current->item.draw_transform ? 0 : -2, 0);
}

static void rec_pop(void)
{
	record(OP_POP, 0, 0);
	sir_current->matrix--;
}

static void rec_texture_run(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension, int technique,
			    float multiplier, int blend_row)
{
	record4(OP_TEXTURE, (item == &sir_current->item ? 0 : -2) | ((long long)effect << 8), (long long)technique,
		bits(multiplier),
		(long long)blend_row | ((long long)point_sampler << 32) | ((long long)base_dimension << 33));
}

static void rec_texture_plan(struct obs_scene_item *item, const struct obs_scene_render_item_plan *plan)
{
	rec_texture_run(item, plan->effect.effect, plan->effect.point_sampler, plan->effect.base_dimension,
			plan->technique, plan->multiplier, plan->blend_row);
}

#undef GS_DEBUG_MARKER_BEGIN_FORMAT
#undef GS_DEBUG_MARKER_END
/* libobs builds the markers out (GS_USE_DEBUG_MARKERS is 0, so the colour
 * constants do not exist); both sides still open and close them, so the
 * stand-in records the format and the name and drops the colour. */
#define GS_DEBUG_MARKER_BEGIN_FORMAT(color, format, ...) rec_marker_begin(format, __VA_ARGS__)
#define GS_DEBUG_MARKER_END() rec_marker_end()
#define obs_source_get_name rec_name
#define gs_get_color_space rec_current_space
#define obs_source_get_color_space rec_source_space
#define gs_get_format_from_space rec_format
#define gs_texrender_get_format rec_texrender_format
#define scene_transition_active rec_transition_active
#define gs_texrender_destroy rec_destroy
#define gs_texrender_create rec_create
#define obs_source_get_width rec_width
#define obs_source_get_height rec_height
#define gs_texrender_begin_with_color_space rec_begin
#define gs_clear rec_clear
#define gs_ortho rec_ortho
#define gs_matrix_scale3f rec_scale
#define gs_matrix_translate3f rec_translate
#define obs_transition_set_size rec_set_size
#define obs_source_video_render rec_video_render
#define obs_source_set_texcoords_centered rec_centered
#define gs_texrender_end rec_end
#define gs_set_linear_srgb rec_linear
#define gs_matrix_push rec_push
#define gs_matrix_mul rec_mul
#define gs_matrix_pop rec_pop
#define obs_scene_item_texture_run rec_texture_run
#define render_item_texture rec_texture_plan
#define obs rec_obs

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define render_item fields_render_item
#include "libobs/obs-scenes-item-render-fields.c.h"
#undef render_item

/* The original. */
#include "libobs/obs-scenes-item-render.c.h"

typedef void (*draw_fn)(obs_sceneitem_t *item);

void oracle_scene_item_render(obs_sceneitem_t *item);
void oracle_scene_item_render(obs_sceneitem_t *item)
{
	render_item(item);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_FORMAT_NOT_COMPARED,
	M_SHOW_ASKED_WHEN_HIDDEN,
	M_HIDE_ASKS_SHOW,
	M_PREFERRED_SRGB,
	M_CREATE_CURRENT_FORMAT,
	M_CREATE_WITH_DEPTH,
	M_NO_DESTROY_ON_RECREATE,
	M_HEIGHT_FIRST,
	M_EMPTY_SKIPS_TRANSITION,
	M_EMPTY_FULL_SIZE,
	M_EMPTY_KEEPS_DRAWING,
	M_EMPTY_NO_MARKER_END,
	M_BEGIN_CURRENT_SPACE,
	M_BEGIN_ZERO_SIZE,
	M_CLEAR_ALWAYS_BLACK,
	M_ORTHO_SWAPPED,
	M_SCALE_INVERTED,
	M_TRANSLATE_POSITIVE,
	M_SOURCE_NOT_CENTERED_IN_TEXRENDER,
	M_NO_TEXRENDER_END,
	M_TRANSITION_SIZE_REUSED,
	M_CACHED_TEXRENDER,
	M_LINEAR_ALWAYS_PLAN,
	M_NO_LINEAR_RESTORE,
	M_MUL_BEFORE_PUSH,
	M_CENTERED_FROM_PLAN,
	M_NO_CENTER_RESET,
	M_DIRECT_SHOW_HIDE_SWAPPED,
	M_SDR_DEFAULT_200,
	M_COUNT,
};

static SIR_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_child(struct obs_scene_item *item, enum obs_scene_render_child_id child, uint32_t width,
			 uint32_t height, bool reuse)
{
	obs_source_t *transition = child == OBS_SCENE_RENDER_CHILD_SHOW ? item->show_transition : item->hide_transition;
	const uint32_t cx = reuse ? width : obs_source_get_width(item->source);
	const uint32_t cy = reuse ? height : obs_source_get_height(item->source);
	obs_transition_set_size(transition, cx, cy);
	obs_source_video_render(transition);
}

static void mutant_render_item(struct obs_scene_item *item)
{
	GS_DEBUG_MARKER_BEGIN_FORMAT(GS_DEBUG_COLOR_ITEM, "Item: %s", obs_source_get_name(item->source));

	obs_source_t *const source = item->source;
	const enum gs_color_space current_space = gs_get_color_space();
	const enum gs_color_space srgb = GS_CS_SRGB;
	const enum gs_color_space source_space =
		obs_source_get_color_space(source, 1, MUT(M_PREFERRED_SRGB) ? &srgb : &current_space);
	const enum gs_color_format format = gs_get_format_from_space(source_space);

	const bool has_texrender = item->item_render != NULL;
	const bool format_matches =
		has_texrender && (MUT(M_FORMAT_NOT_COMPARED) || gs_texrender_get_format(item->item_render) == format);
	const bool user_visible = os_atomic_load_bool(&item->user_visible);
	bool show_active;
	bool hide_active;
	if (MUT(M_HIDE_ASKS_SHOW)) {
		show_active = user_visible && scene_transition_active(item->show_transition);
		hide_active = !user_visible && scene_transition_active(item->show_transition);
	} else if (MUT(M_SHOW_ASKED_WHEN_HIDDEN)) {
		show_active = scene_transition_active(item->show_transition) && user_visible;
		hide_active = !user_visible && scene_transition_active(item->hide_transition);
	} else {
		show_active = user_visible && scene_transition_active(item->show_transition);
		hide_active = !user_visible && scene_transition_active(item->hide_transition);
	}

	const float sdr_default = MUT(M_SDR_DEFAULT_200) ? 200.f : 300.f;
	const struct obs_scene_render_item_input input = {
		.triggers =
			{
				.crop_left = item->crop.left,
				.crop_top = item->crop.top,
				.crop_right = item->crop.right,
				.crop_bottom = item->crop.bottom,
				.bounds_crop_left = item->bounds_crop.left,
				.bounds_crop_top = item->bounds_crop.top,
				.bounds_crop_right = item->bounds_crop.right,
				.bounds_crop_bottom = item->bounds_crop.bottom,
				.scale_filter = (int)item->scale_filter,
				.blend_method = (int)item->blend_method,
				.blend_type = (int)item->blend_type,
				.is_scene = source && source->info.type == OBS_SOURCE_TYPE_SCENE,
				.is_group = item->is_group,
			},
		.scale_x = item->output_scale.x,
		.scale_y = item->output_scale.y,
		.sdr_white_level = (obs && obs->video.graphics) ? obs->video.sdr_white_level : sdr_default,
		.current_space = (int)current_space,
		.source_space = (int)source_space,
		.has_texrender = has_texrender,
		.format_matches = format_matches,
		.user_visible = user_visible,
		.show_active = show_active,
		.hide_active = hide_active,
	};
	struct obs_scene_render_item_plan plan;
	obs_scene_render_item_plan(&input, &item->draw_transform, &plan);

	const enum obs_scene_render_texrender action = (enum obs_scene_render_texrender)plan.texrender_action;
	const enum obs_scene_render_child_id child = (enum obs_scene_render_child_id)plan.child;

	if ((action == OBS_SCENE_RENDER_TEXRENDER_DESTROY ||
	     (action == OBS_SCENE_RENDER_TEXRENDER_RECREATE && !MUT(M_NO_DESTROY_ON_RECREATE)))) {
		gs_texrender_destroy(item->item_render);
		item->item_render = NULL;
	}

	if (action == OBS_SCENE_RENDER_TEXRENDER_CREATE || action == OBS_SCENE_RENDER_TEXRENDER_RECREATE) {
		const enum gs_color_format create_format =
			MUT(M_CREATE_CURRENT_FORMAT) ? gs_get_format_from_space(current_space) : format;
		item->item_render =
			gs_texrender_create(create_format, MUT(M_CREATE_WITH_DEPTH) ? GS_Z24_S8 : GS_ZS_NONE);
	}

	const bool cached = item->item_render != NULL;
#define TEXRENDER (MUT(M_CACHED_TEXRENDER) ? cached : item->item_render != NULL)

	if (TEXRENDER) {
		uint32_t width, height;
		if (MUT(M_HEIGHT_FIRST)) {
			height = obs_source_get_height(item->source);
			width = obs_source_get_width(item->source);
		} else {
			width = obs_source_get_width(item->source);
			height = obs_source_get_height(item->source);
		}
		struct obs_scene_render_size_plan size_plan;
		obs_scene_render_texrender_size(&input.triggers, width, height, &size_plan);

		if (size_plan.size_empty && !MUT(M_EMPTY_KEEPS_DRAWING)) {
			if (!MUT(M_EMPTY_SKIPS_TRANSITION)) {
				obs_source_t *transition = child == OBS_SCENE_RENDER_CHILD_SHOW ? item->show_transition
							   : child == OBS_SCENE_RENDER_CHILD_HIDE
								   ? item->hide_transition
								   : NULL;
				if (transition) {
					if (MUT(M_EMPTY_FULL_SIZE))
						obs_transition_set_size(transition, width, height);
					else
						obs_transition_set_size(transition, 0, 0);
					obs_source_video_render(transition);
				}
			}
			if (!MUT(M_EMPTY_NO_MARKER_END))
				GS_DEBUG_MARKER_END();
			return;
		}

		uint32_t cx = size_plan.cx;
		uint32_t cy = size_plan.cy;

		if ((MUT(M_BEGIN_ZERO_SIZE) || (cx && cy)) &&
		    gs_texrender_begin_with_color_space(item->item_render, cx, cy,
							MUT(M_BEGIN_CURRENT_SPACE) ? current_space : source_space)) {
			float cx_scale = MUT(M_SCALE_INVERTED) ? (float)cx / (float)width : (float)width / (float)cx;
			float cy_scale = MUT(M_SCALE_INVERTED) ? (float)cy / (float)height : (float)height / (float)cy;
			struct vec4 clear_color;

			if (plan.clear_white && !MUT(M_CLEAR_ALWAYS_BLACK))
				vec4_set(&clear_color, 1.0f, 1.0f, 1.0f, 1.0f);
			else
				vec4_zero(&clear_color);
			gs_clear(GS_CLEAR_COLOR, &clear_color, 0.0f, 0);
			if (MUT(M_ORTHO_SWAPPED))
				gs_ortho(0.0f, (float)height, 0.0f, (float)width, -100.0f, 100.0f);
			else
				gs_ortho(0.0f, (float)width, 0.0f, (float)height, -100.0f, 100.0f);

			gs_matrix_scale3f(cx_scale, cy_scale, 1.0f);
			if (MUT(M_TRANSLATE_POSITIVE))
				gs_matrix_translate3f(plan.crop_offset_x, plan.crop_offset_y, 0.0f);
			else
				gs_matrix_translate3f(-plan.crop_offset_x, -plan.crop_offset_y, 0.0f);

			switch (child) {
			case OBS_SCENE_RENDER_CHILD_SHOW:
			case OBS_SCENE_RENDER_CHILD_HIDE:
				mutant_child(item, child, width, height, MUT(M_TRANSITION_SIZE_REUSED));
				break;
			case OBS_SCENE_RENDER_CHILD_SOURCE:
				obs_source_set_texcoords_centered(item->source,
								  !MUT(M_SOURCE_NOT_CENTERED_IN_TEXRENDER));
				obs_source_video_render(item->source);
				obs_source_set_texcoords_centered(item->source, false);
				break;
			}

			if (!MUT(M_NO_TEXRENDER_END))
				gs_texrender_end(item->item_render);
		}
	}

	const bool linear_srgb = (TEXRENDER || MUT(M_LINEAR_ALWAYS_PLAN)) ? plan.linear_srgb : true;
	const bool previous = gs_set_linear_srgb(linear_srgb);
	if (MUT(M_MUL_BEFORE_PUSH)) {
		gs_matrix_mul(&item->draw_transform);
		gs_matrix_push();
	} else {
		gs_matrix_push();
		gs_matrix_mul(&item->draw_transform);
	}
	if (TEXRENDER) {
		render_item_texture(item, &plan);
	} else {
		enum obs_scene_render_child_id direct = child;
		if (MUT(M_DIRECT_SHOW_HIDE_SWAPPED) && child != OBS_SCENE_RENDER_CHILD_SOURCE)
			direct = child == OBS_SCENE_RENDER_CHILD_SHOW ? OBS_SCENE_RENDER_CHILD_HIDE
								      : OBS_SCENE_RENDER_CHILD_SHOW;
		switch (direct) {
		case OBS_SCENE_RENDER_CHILD_SHOW:
		case OBS_SCENE_RENDER_CHILD_HIDE:
			mutant_child(item, direct, 0, 0, false);
			break;
		case OBS_SCENE_RENDER_CHILD_SOURCE: {
			const bool centered = (plan.use_texrender && !MUT(M_CENTERED_FROM_PLAN))
						      ? obs_scene_texcoords_centered(&item->draw_transform)
						      : plan.texcoords_centered;
			obs_source_set_texcoords_centered(item->source, centered);
			obs_source_video_render(item->source);
			if (!MUT(M_NO_CENTER_RESET))
				obs_source_set_texcoords_centered(item->source, false);
			break;
		}
		}
	}
#undef TEXRENDER
	gs_matrix_pop();
	if (!MUT(M_NO_LINEAR_RESTORE))
		gs_set_linear_srgb(previous);

	GS_DEBUG_MARKER_END();
}

#undef MUT
#undef obs
#undef render_item_texture
#undef obs_scene_item_texture_run
#undef gs_matrix_pop
#undef gs_matrix_mul
#undef gs_matrix_push
#undef gs_set_linear_srgb
#undef gs_texrender_end
#undef obs_source_set_texcoords_centered
#undef obs_source_video_render
#undef obs_transition_set_size
#undef gs_matrix_translate3f
#undef gs_matrix_scale3f
#undef gs_ortho
#undef gs_clear
#undef gs_texrender_begin_with_color_space
#undef obs_source_get_height
#undef obs_source_get_width
#undef gs_texrender_create
#undef gs_texrender_destroy
#undef scene_transition_active
#undef gs_texrender_get_format
#undef gs_get_format_from_space
#undef obs_source_get_color_space
#undef gs_get_color_space
#undef obs_source_get_name
#undef obs_scene_render_technique
#undef obs_scene_render_multiplier
#undef obs_scene_render_effect
#undef obs_scene_texcoords_centered
#undef obs_scene_render_linear_srgb
#undef obs_scene_render_child
#undef obs_scene_render_blend_row
#undef obs_scene_render_clear_white
#undef obs_scene_render_size_empty
#undef obs_scene_render_texrender_action
#undef obs_scene_render_texture_enabled
#undef obs_scene_render_texrender_size
#undef obs_scene_render_item_plan

unsigned oracle_scene_item_render_probe(draw_fn actual, const struct sir_script *script);
unsigned oracle_scene_item_render_mutants(void);
unsigned oracle_scene_item_render_mutant_probe(unsigned index, const struct sir_script *script);

static void run(struct sir_log *log, draw_fn draw, const struct sir_script *s)
{
	struct sir_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	sir_current = w;
	w->log = log;
	w->script = s;
	rec_obs = (s->flags & F_NO_OBS) ? NULL : &w->core;
	w->core.video.graphics = (s->flags & F_GRAPHICS) ? (graphics_t *)&w->graphics : NULL;
	w->core.video.sdr_white_level = s->sdr_white_level;

	struct obs_scene_item *item = &w->item;
	w->source.info.type = (enum obs_source_type)s->source_type;
	item->source = (s->flags & F_HAS_SOURCE) ? &w->source : NULL;
	item->show_transition = (s->flags & F_HAS_SHOW) ? (obs_source_t *)&w->show : NULL;
	item->hide_transition = (s->flags & F_HAS_HIDE) ? (obs_source_t *)&w->hide : NULL;
	item->item_render = (s->flags & F_HAS_TEXRENDER) ? (gs_texrender_t *)&w->texrenders[0] : NULL;
	item->crop.left = s->crop[0];
	item->crop.top = s->crop[1];
	item->crop.right = s->crop[2];
	item->crop.bottom = s->crop[3];
	item->bounds_crop.left = s->bounds_crop[0];
	item->bounds_crop.top = s->bounds_crop[1];
	item->bounds_crop.right = s->bounds_crop[2];
	item->bounds_crop.bottom = s->bounds_crop[3];
	item->scale_filter = (enum obs_scale_type)s->scale_filter;
	item->blend_method = (enum obs_blending_method)s->blend_method;
	item->blend_type = (enum obs_blending_type)s->blend_type;
	item->is_group = (s->flags & F_IS_GROUP) != 0;
	item->user_visible = (s->flags & F_USER_VISIBLE) != 0;
	item->output_scale.x = s->scale_x;
	item->output_scale.y = s->scale_y;
	memcpy(&item->draw_transform, s->matrix, sizeof(s->matrix));
	w->linear = (s->flags & F_LINEAR) != 0;

	draw(item);

	/* The texrender left on the item and the state the draw leaves. */
	record(OP_FINAL, texrender_index(item->item_render), 0);

	rec_obs = NULL;
	sir_current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sir_log *x, const struct sir_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SIR_LOG_MAX ? x->count : SIR_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sir_entry *a = &x->entries[i];
		const struct sir_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d ||
		    a->state != b->state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(draw_fn expected, draw_fn actual, const struct sir_script *script)
{
	struct sir_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, script);
	run(&logs[1], actual, script);
	unsigned result = 0;
	if (logs[0].count > SIR_LOG_MAX || logs[1].count > SIR_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_scene_item_render_probe(draw_fn actual, const struct sir_script *script)
{
	return compare(oracle_scene_item_render, actual, script);
}

unsigned oracle_scene_item_render_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_item_render_mutant_probe(unsigned index, const struct sir_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_item_render, mutant_render_item, script);
	current_mutant = -1;
	return result;
}
