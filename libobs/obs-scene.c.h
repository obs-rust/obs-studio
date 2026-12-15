/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>
                          Philippe Groarke <philippe.groarke@gmail.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

/* Forward declaration: the definition (with its initializer) is at
 * the bottom of this file. `extern` keeps MSVC from reading this as a
 * tentative definition and warning C4132 "const object should be
 * initialized" at /W4. */
extern const struct obs_source_info group_info;

static void resize_group(obs_sceneitem_t *group, bool scene_resize);
static void resize_scene(obs_scene_t *scene);
static void signal_parent(obs_scene_t *parent, const char *name, calldata_t *params);
static void get_ungrouped_transform(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos, struct vec2 *scale,
				    float *rot);
static void init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name);
static bool obs_sceneitem_hotkey_show(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed);
static bool obs_sceneitem_hotkey_hide(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed);
static void obs_sceneitem_hotkey_renamed(void *param, calldata_t *data);

typedef DARRAY(struct obs_scene_item *) obs_scene_item_ptr_array_t;

/* Defined in obs-scenes-update-transforms.c.h, later in this unity group
 * (#7178). */
static void update_transforms_and_prune_sources(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
						obs_sceneitem_t *group_sceneitem, bool scene_size_changed);

/* NOTE: For proper mutex lock order (preventing mutual cross-locks), never
 * lock the graphics mutex inside either of the scene mutexes.
 *
 * Another thing that must be done to prevent that cross-lock (and improve
 * performance), is to not create/release/update sources within the scene
 * mutexes.
 *
 * It's okay to lock the graphics mutex before locking either of the scene
 * mutexes, but not after.
 */

static inline void signal_item_remove(struct obs_scene *parent, struct obs_scene_item *item)
{
	struct calldata params;
	uint8_t stack[128];

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_ptr(&params, "item", item);

	signal_parent(parent, "item_remove", &params);
}

/* The get_name and create callbacks, in obs-scene-type-create.c.h (#6291). */
const char *scene_getname(void *unused);
const char *group_getname(void *unused);
void *scene_create(obs_data_t *settings, struct obs_source *source);

static inline uint32_t scene_load_cx(const struct obs_scene *scene)
{
	return (uint32_t)os_atomic_load_long(&scene->cx);
}

static inline uint32_t scene_load_cy(const struct obs_scene *scene)
{
	return (uint32_t)os_atomic_load_long(&scene->cy);
}

static inline void scene_store_size(struct obs_scene *scene, uint32_t cx, uint32_t cy)
{
	os_atomic_store_long(&scene->cx, (long)cx);
	os_atomic_store_long(&scene->cy, (long)cy);
}

#define audio_lock(scene) pthread_mutex_lock(&scene->audio_mutex)
#define video_lock(scene) pthread_mutex_lock(&scene->video_mutex)
#define audio_unlock(scene) pthread_mutex_unlock(&scene->audio_mutex)
#define video_unlock(scene) pthread_mutex_unlock(&scene->video_mutex)

static inline void full_lock(struct obs_scene *scene)
{
	video_lock(scene);
	audio_lock(scene);
}

static inline void full_unlock(struct obs_scene *scene)
{
	audio_unlock(scene);
	video_unlock(scene);
}

/* Private boundary for the extracted atomic update callback. */
void obs_scene_atomic_full_lock(obs_scene_t *scene);
void obs_scene_atomic_full_unlock(obs_scene_t *scene);

void obs_scene_atomic_full_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_atomic_full_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

/* The transform fields of an item: the render path reads them under the
 * parent's video lock, so a setter or getter on another thread takes it too.
 * Hold it only for the fields: no signal, and no call into a plugin (#3569). */
static inline obs_scene_t *item_fields_lock(const obs_sceneitem_t *item)
{
	obs_scene_t *scene = item->parent;
	if (scene)
		video_lock(scene);
	return scene;
}

static inline void item_fields_unlock(obs_scene_t *scene)
{
	if (scene)
		video_unlock(scene);
}

/* Private C mutex boundary for the Rust field getters. Keep parent capture,
 * locking and unlocking in the exact helpers used by the remaining C users. */
obs_scene_t *obs_sceneitem_fields_lock(const obs_sceneitem_t *item);
void obs_sceneitem_fields_unlock(obs_scene_t *scene);

obs_scene_t *obs_sceneitem_fields_lock(const obs_sceneitem_t *item)
{
	return item_fields_lock(item);
}

void obs_sceneitem_fields_unlock(obs_scene_t *scene)
{
	item_fields_unlock(scene);
}

static void obs_sceneitem_remove_internal(obs_sceneitem_t *item);

/* In obs-scenes-remove-all-items.c.h, later in this unity group (#7184). */
static void remove_all_items(struct obs_scene *scene);

static void scene_destroy(void *data)
{
	struct obs_scene *scene = data;

	remove_all_items(scene);

	pthread_mutex_destroy(&scene->video_mutex);
	pthread_mutex_destroy(&scene->audio_mutex);
	bfree(scene);
}

static inline bool scene_transition_active(obs_source_t *transition)
{
	return transition && (os_atomic_load_bool(&transition->transitioning_audio) ||
			      os_atomic_load_bool(&transition->transitioning_video));
}

static inline void detach_sceneitem(struct obs_scene_item *item)
{
	if (item->prev)
		item->prev->next = item->next;
	else
		item->parent->first_item = item->next;

	if (item->next)
		item->next->prev = item->prev;

	item->parent = NULL;
}

static inline void attach_sceneitem(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev)
{
	item->prev = prev;
	item->parent = parent;

	if (prev) {
		item->next = prev->next;
		if (prev->next)
			prev->next->prev = item;
		prev->next = item;
	} else {
		item->next = parent->first_item;
		if (parent->first_item)
			parent->first_item->prev = item;
		parent->first_item = item;
	}
}

/* The get_width and get_height callbacks, in obs-scene-size.c.h (#6289). */
uint32_t scene_getwidth(void *data);
uint32_t scene_getheight(void *data);
static uint32_t canvas_getwidth(obs_weak_canvas_t *weak);
static uint32_t canvas_getheight(obs_weak_canvas_t *weak);

static inline void get_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y)
{
	obs_scene_t *parent = item->parent;
	if (!parent || (parent->is_group && !parent->source->canvas)) {
		/* The main canvas has no mix until the first obs_reset_video()
		 * (#2253): 0x0 then, as scene_getwidth() and scene_getheight()
		 * answer for a scene. */
		const obs_canvas_t *canvas = obs->data.main_canvas;
		const struct obs_core_video_mix *mix = canvas ? canvas->mix : NULL;
		*x = mix ? (float)mix->ovi.base_width : 0.0f;
		*y = mix ? (float)mix->ovi.base_height : 0.0f;
	} else if (parent->is_group) {
		*x = (float)canvas_getwidth(parent->source->canvas);
		*y = (float)canvas_getheight(parent->source->canvas);
	} else {
		*x = (float)scene_getwidth(parent);
		*y = (float)scene_getheight(parent);
	}
}

/* The conversion itself is obs-scene-coords.c.h. The scene still reads the
 * canvas and still decides nudge and keep-scale. */

static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_pos_from_absolute(dst, v, x, y);
}

static inline void pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_pos_to_absolute(dst, v, x, y,
				  obs_scene_coords_nudge(item->is_group, item->parent && item->parent->is_group));
}

static inline void size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_size_from_absolute(dst, v, y);
}

static inline void size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_size_to_absolute(dst, v, y,
				   obs_scene_coords_nudge(item->is_group, item->parent && item->parent->is_group));
}

/* Return item's scale value scaled from original to current canvas size. */
static inline void item_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item)
{
	/* Groups will themselves resize so their items do not need to be
	 * rescaled manually. Nested scenes will use the updated canvas
	 * resolution, so they also don't need manual adjustment. */
	if (obs_scene_coords_keep_scale(item->is_group, item->is_scene)) {
		vec2_copy(dst, &item->scale);
		return;
	}

	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_item_canvas_scale(dst, &item->scale, y, item->scale_ref.y);
}

/* Private conversion boundary: preserve the scene/canvas dimension path. */
void obs_sceneitem_scale_canvas_read(struct vec2 *dst, const obs_sceneitem_t *item);
void obs_sceneitem_scale_canvas_read(struct vec2 *dst, const obs_sceneitem_t *item)
{
	item_canvas_scale(dst, item);
}

/* Private conversion boundaries: preserve the scene/canvas dimension path. */
void obs_sceneitem_pos_canvas_read(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_sceneitem_pos_canvas_read(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	pos_to_absolute(dst, v, item);
}

void obs_sceneitem_size_canvas_read(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_sceneitem_size_canvas_read(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	size_to_absolute(dst, v, item);
}

/* Return scale value scaled to original canvas size. */
static inline void item_relative_scale(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	if (obs_scene_coords_keep_scale(item->is_group, item->is_scene)) {
		vec2_copy(dst, v);
		return;
	}

	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_item_relative_scale(dst, v, y, item->scale_ref.y);
}

/* obs-scene-render-plan.h mirrors these values, so it needs no core header. */
_Static_assert(OBS_SCENE_RENDER_SCALE_DISABLE == OBS_SCALE_DISABLE, "OBS_SCALE_DISABLE");
_Static_assert(OBS_SCENE_RENDER_SCALE_POINT == OBS_SCALE_POINT, "OBS_SCALE_POINT");
_Static_assert(OBS_SCENE_RENDER_SCALE_BICUBIC == OBS_SCALE_BICUBIC, "OBS_SCALE_BICUBIC");
_Static_assert(OBS_SCENE_RENDER_SCALE_LANCZOS == OBS_SCALE_LANCZOS, "OBS_SCALE_LANCZOS");
_Static_assert(OBS_SCENE_RENDER_SCALE_AREA == OBS_SCALE_AREA, "OBS_SCALE_AREA");
_Static_assert(OBS_SCENE_RENDER_BLEND_METHOD_SRGB_OFF == OBS_BLEND_METHOD_SRGB_OFF, "OBS_BLEND_METHOD_SRGB_OFF");
_Static_assert(OBS_SCENE_RENDER_BLEND_NORMAL == OBS_BLEND_NORMAL, "OBS_BLEND_NORMAL");
_Static_assert(OBS_SCENE_RENDER_BLEND_DARKEN == OBS_BLEND_DARKEN, "OBS_BLEND_DARKEN");
_Static_assert(OBS_SCENE_RENDER_CS_SRGB == GS_CS_SRGB, "GS_CS_SRGB");
_Static_assert(OBS_SCENE_RENDER_CS_SRGB_16F == GS_CS_SRGB_16F, "GS_CS_SRGB_16F");
_Static_assert(OBS_SCENE_RENDER_CS_709_EXTENDED == GS_CS_709_EXTENDED, "GS_CS_709_EXTENDED");
_Static_assert(OBS_SCENE_RENDER_CS_709_SCRGB == GS_CS_709_SCRGB, "GS_CS_709_SCRGB");
_Static_assert(sizeof(enum obs_scale_type) == sizeof(int), "enum obs_scale_type is int-sized");
_Static_assert(sizeof(enum obs_blending_method) == sizeof(int), "enum obs_blending_method is int-sized");
_Static_assert(sizeof(enum obs_blending_type) == sizeof(int), "enum obs_blending_type is int-sized");
_Static_assert(sizeof(enum gs_color_space) == sizeof(int), "enum gs_color_space is int-sized");

/* obs-scene-item-names.h mirrors these values, so it needs no core header. */
_Static_assert(OBS_SCENE_ITEM_SCALE_DISABLE == OBS_SCALE_DISABLE, "OBS_SCALE_DISABLE");
_Static_assert(OBS_SCENE_ITEM_SCALE_POINT == OBS_SCALE_POINT, "OBS_SCALE_POINT");
_Static_assert(OBS_SCENE_ITEM_SCALE_BICUBIC == OBS_SCALE_BICUBIC, "OBS_SCALE_BICUBIC");
_Static_assert(OBS_SCENE_ITEM_SCALE_BILINEAR == OBS_SCALE_BILINEAR, "OBS_SCALE_BILINEAR");
_Static_assert(OBS_SCENE_ITEM_SCALE_LANCZOS == OBS_SCALE_LANCZOS, "OBS_SCALE_LANCZOS");
_Static_assert(OBS_SCENE_ITEM_SCALE_AREA == OBS_SCALE_AREA, "OBS_SCALE_AREA");
_Static_assert(OBS_SCENE_ITEM_BLEND_METHOD_DEFAULT == OBS_BLEND_METHOD_DEFAULT, "OBS_BLEND_METHOD_DEFAULT");
_Static_assert(OBS_SCENE_ITEM_BLEND_METHOD_SRGB_OFF == OBS_BLEND_METHOD_SRGB_OFF, "OBS_BLEND_METHOD_SRGB_OFF");
_Static_assert(OBS_SCENE_ITEM_BLEND_NORMAL == OBS_BLEND_NORMAL, "OBS_BLEND_NORMAL");
_Static_assert(OBS_SCENE_ITEM_BLEND_ADDITIVE == OBS_BLEND_ADDITIVE, "OBS_BLEND_ADDITIVE");
_Static_assert(OBS_SCENE_ITEM_BLEND_SUBTRACT == OBS_BLEND_SUBTRACT, "OBS_BLEND_SUBTRACT");
_Static_assert(OBS_SCENE_ITEM_BLEND_SCREEN == OBS_BLEND_SCREEN, "OBS_BLEND_SCREEN");
_Static_assert(OBS_SCENE_ITEM_BLEND_MULTIPLY == OBS_BLEND_MULTIPLY, "OBS_BLEND_MULTIPLY");
_Static_assert(OBS_SCENE_ITEM_BLEND_LIGHTEN == OBS_BLEND_LIGHTEN, "OBS_BLEND_LIGHTEN");
_Static_assert(OBS_SCENE_ITEM_BLEND_DARKEN == OBS_BLEND_DARKEN, "OBS_BLEND_DARKEN");

static gs_effect_t *render_effect(int effect)
{
	switch (effect) {
	case OBS_SCENE_RENDER_EFFECT_BILINEAR_LOWRES:
		return obs->video.bilinear_lowres_effect;
	case OBS_SCENE_RENDER_EFFECT_BICUBIC:
		return obs->video.bicubic_effect;
	case OBS_SCENE_RENDER_EFFECT_LANCZOS:
		return obs->video.lanczos_effect;
	case OBS_SCENE_RENDER_EFFECT_AREA:
		return obs->video.area_effect;
	}
	return obs->video.default_effect;
}

static const char *render_technique_name(enum obs_scene_render_technique_id tech)
{
	switch (tech) {
	case OBS_SCENE_RENDER_TECH_DRAW:
		return "Draw";
	case OBS_SCENE_RENDER_TECH_DRAW_MULTIPLY:
		return "DrawMultiply";
	case OBS_SCENE_RENDER_TECH_DRAW_TONEMAP:
		return "DrawTonemap";
	case OBS_SCENE_RENDER_TECH_DRAW_MULTIPLY_TONEMAP:
		return "DrawMultiplyTonemap";
	case OBS_SCENE_RENDER_TECH_DRAW_UPSCALE:
		return "DrawUpscale";
	case OBS_SCENE_RENDER_TECH_DRAW_UPSCALE_MULTIPLY:
		return "DrawUpscaleMultiply";
	case OBS_SCENE_RENDER_TECH_DRAW_UPSCALE_TONEMAP:
		return "DrawUpscaleTonemap";
	case OBS_SCENE_RENDER_TECH_DRAW_UPSCALE_MULTIPLY_TONEMAP:
		return "DrawUpscaleMultiplyTonemap";
	}
	return "Draw";
}

static void render_item_texture(struct obs_scene_item *item, const struct obs_scene_render_item_plan *plan)
{
	gs_texture_t *tex = gs_texrender_get_texture(item->item_render);
	if (!tex) {
		return;
	}

	GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_ITEM_TEXTURE, "render_item_texture");

	uint32_t cx = gs_texture_get_width(tex);
	uint32_t cy = gs_texture_get_height(tex);

	gs_effect_t *effect = render_effect(plan->effect.effect);

	if (plan->effect.point_sampler) {
		gs_eparam_t *image = gs_effect_get_param_by_name(effect, "image");
		gs_effect_set_next_sampler(image, obs->video.point_sampler);
	}

	if (plan->effect.base_dimension) {
		gs_eparam_t *const scale_param = gs_effect_get_param_by_name(effect, "base_dimension");
		if (scale_param) {
			struct vec2 base_res = {(float)cx, (float)cy};

			gs_effect_set_vec2(scale_param, &base_res);
		}

		gs_eparam_t *const scale_i_param = gs_effect_get_param_by_name(effect, "base_dimension_i");
		if (scale_i_param) {
			struct vec2 base_res_i = {1.0f / (float)cx, 1.0f / (float)cy};

			gs_effect_set_vec2(scale_i_param, &base_res_i);
		}
	}

	const char *tech_name = render_technique_name((enum obs_scene_render_technique_id)plan->technique);

	gs_eparam_t *const multiplier_param = gs_effect_get_param_by_name(effect, "multiplier");
	if (multiplier_param)
		gs_effect_set_float(multiplier_param, plan->multiplier);

	gs_blend_state_push();

	/* The row: obs_scene_render_blend_row(), Normal for a mode outside the
	 * table (#6770). */
	const struct obs_blend_mode_param *blend = &obs_blend_mode_params[plan->blend_row];
	gs_blend_function_separate(blend->src_color, blend->dst_color, blend->src_alpha, blend->dst_alpha);
	gs_blend_op(blend->op);

	while (gs_effect_loop(effect, tech_name))
		obs_source_draw(tex, 0, 0, 0, 0, 0);

	gs_blend_state_pop();

	GS_DEBUG_MARKER_END();
}

/* An item's show/hide transition only runs out, and releases the item's
 * source, when it is rendered. An item drawn through a texture is skipped
 * while its source has no size (a Media Source that cleared its frame at the
 * end), so render the running transition anyway: with no size it draws
 * nothing, as for an item drawn directly. */
static void render_empty_item_transition(struct obs_scene_item *item, enum obs_scene_render_child_id child)
{
	obs_source_t *transition = NULL;

	switch (child) {
	case OBS_SCENE_RENDER_CHILD_SHOW:
		transition = item->show_transition;
		break;
	case OBS_SCENE_RENDER_CHILD_HIDE:
		transition = item->hide_transition;
		break;
	case OBS_SCENE_RENDER_CHILD_SOURCE:
		break;
	}

	if (!transition)
		return;

	obs_transition_set_size(transition, 0, 0);
	obs_source_video_render(transition);
}

static inline void render_item(struct obs_scene_item *item)
{
	GS_DEBUG_MARKER_BEGIN_FORMAT(GS_DEBUG_COLOR_ITEM, "Item: %s", obs_source_get_name(item->source));

	obs_source_t *const source = item->source;
	const enum gs_color_space current_space = gs_get_color_space();
	const enum gs_color_space source_space = obs_source_get_color_space(source, 1, &current_space);
	const enum gs_color_format format = gs_get_format_from_space(source_space);

	const bool has_texrender = item->item_render != NULL;
	const bool format_matches = has_texrender && (gs_texrender_get_format(item->item_render) == format);
	const bool user_visible = os_atomic_load_bool(&item->user_visible);
	const bool show_active = user_visible && scene_transition_active(item->show_transition);
	const bool hide_active = !user_visible && scene_transition_active(item->hide_transition);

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
		.sdr_white_level = (obs && obs->video.graphics) ? obs->video.sdr_white_level : 300.f,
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

	if (action == OBS_SCENE_RENDER_TEXRENDER_DESTROY || action == OBS_SCENE_RENDER_TEXRENDER_RECREATE) {
		gs_texrender_destroy(item->item_render);
		item->item_render = NULL;
	}

	if (action == OBS_SCENE_RENDER_TEXRENDER_CREATE || action == OBS_SCENE_RENDER_TEXRENDER_RECREATE) {
		item->item_render = gs_texrender_create(format, GS_ZS_NONE);
	}

	if (item->item_render) {
		uint32_t width = obs_source_get_width(item->source);
		uint32_t height = obs_source_get_height(item->source);
		struct obs_scene_render_size_plan size_plan;
		obs_scene_render_texrender_size(&input.triggers, width, height, &size_plan);

		if (size_plan.size_empty) {
			render_empty_item_transition(item, child);
			goto cleanup;
		}

		uint32_t cx = size_plan.cx;
		uint32_t cy = size_plan.cy;

		if (cx && cy && gs_texrender_begin_with_color_space(item->item_render, cx, cy, source_space)) {
			float cx_scale = (float)width / (float)cx;
			float cy_scale = (float)height / (float)cy;
			struct vec4 clear_color;

			/* White for Darken (#1406), see
			 * obs_scene_render_clear_white(). */
			if (plan.clear_white)
				vec4_set(&clear_color, 1.0f, 1.0f, 1.0f, 1.0f);
			else
				vec4_zero(&clear_color);
			gs_clear(GS_CLEAR_COLOR, &clear_color, 0.0f, 0);
			gs_ortho(0.0f, (float)width, 0.0f, (float)height, -100.0f, 100.0f);

			gs_matrix_scale3f(cx_scale, cy_scale, 1.0f);
			gs_matrix_translate3f(-plan.crop_offset_x, -plan.crop_offset_y, 0.0f);

			switch (child) {
			case OBS_SCENE_RENDER_CHILD_SHOW: {
				const uint32_t show_cx = obs_source_get_width(item->source);
				const uint32_t show_cy = obs_source_get_height(item->source);
				obs_transition_set_size(item->show_transition, show_cx, show_cy);
				obs_source_video_render(item->show_transition);
				break;
			}
			case OBS_SCENE_RENDER_CHILD_HIDE: {
				const uint32_t hide_cx = obs_source_get_width(item->source);
				const uint32_t hide_cy = obs_source_get_height(item->source);
				obs_transition_set_size(item->hide_transition, hide_cx, hide_cy);
				obs_source_video_render(item->hide_transition);
				break;
			}
			case OBS_SCENE_RENDER_CHILD_SOURCE:
				obs_source_set_texcoords_centered(item->source, true);
				obs_source_video_render(item->source);
				obs_source_set_texcoords_centered(item->source, false);
				break;
			}

			gs_texrender_end(item->item_render);
		}
	}

	const bool linear_srgb = item->item_render ? plan.linear_srgb : true;
	const bool previous = gs_set_linear_srgb(linear_srgb);
	gs_matrix_push();
	gs_matrix_mul(&item->draw_transform);
	if (item->item_render) {
		render_item_texture(item, &plan);
	} else {
		switch (child) {
		case OBS_SCENE_RENDER_CHILD_SHOW: {
			const uint32_t cx = obs_source_get_width(item->source);
			const uint32_t cy = obs_source_get_height(item->source);
			obs_transition_set_size(item->show_transition, cx, cy);
			obs_source_video_render(item->show_transition);
			break;
		}
		case OBS_SCENE_RENDER_CHILD_HIDE: {
			const uint32_t cx = obs_source_get_width(item->source);
			const uint32_t cy = obs_source_get_height(item->source);
			obs_transition_set_size(item->hide_transition, cx, cy);
			obs_source_video_render(item->hide_transition);
			break;
		}
		case OBS_SCENE_RENDER_CHILD_SOURCE: {
			const bool centered = plan.use_texrender ? obs_scene_texcoords_centered(&item->draw_transform)
								 : plan.texcoords_centered;
			obs_source_set_texcoords_centered(item->source, centered);
			obs_source_video_render(item->source);
			obs_source_set_texcoords_centered(item->source, false);
			break;
		}
		}
	}
	gs_matrix_pop();
	gs_set_linear_srgb(previous);

cleanup:
	GS_DEBUG_MARKER_END();
}

static void scene_video_render(void *data, gs_effect_t *effect)
{
	obs_scene_item_ptr_array_t remove_items;
	struct obs_scene *scene = data;
	struct obs_scene_item *item;

	da_init(remove_items);

	video_lock(scene);

	if (!scene->is_group) {
		bool size_changed = scene_size_changed(scene);
		update_transforms_and_prune_sources(scene, &remove_items, NULL, size_changed);
	}

	gs_blend_state_push();
	gs_reset_blend_state();

	item = scene->first_item;
	while (item) {
		if (os_atomic_load_bool(&item->user_visible) || scene_transition_active(item->hide_transition))
			render_item(item);

		item = item->next;
	}

	gs_blend_state_pop();

	video_unlock(scene);

	for (size_t i = 0; i < remove_items.num; i++)
		obs_sceneitem_release(remove_items.array[i]);
	da_free(remove_items);

	UNUSED_PARAMETER(effect);
}

static obs_sceneitem_t *obs_scene_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					       int64_t id);

/* Private immediate reconciliation; supplied by the C reference or Rust. */
void obs_sceneitem_set_visibility(struct obs_scene_item *item, bool vis);

static uint32_t canvas_getwidth(obs_weak_canvas_t *weak)
{
	uint32_t width = 0;

	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(weak);
	if (canvas) {
		width = canvas->ovi.base_width;
		obs_canvas_release(canvas);
	}

	return width;
}

static uint32_t canvas_getheight(obs_weak_canvas_t *weak)
{
	uint32_t height = 0;

	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(weak);
	if (canvas) {
		height = canvas->ovi.base_height;
		obs_canvas_release(canvas);
	}

	return height;
}

/* apply_scene_item_audio_actions(), apply_scene_item_volume() and
 * process_all_audio_actions() are in obs-scene-item-audio-actions.c. */

/* mix_audio_with_buf() and scene_mix_audio() are
 * obs_scene_audio_mix_with_buf() and obs_scene_audio_mix_add() in
 * obs-scene-audio-mix.c. */

/* The window decisions are obs-scene-audio-window.c.h. The scene still takes
 * audio_lock, calls apply_scene_item_volume() and
 * process_all_audio_actions(), asks the sources for their pending state,
 * timestamp and mix, and mixes. It reads each item and source field only
 * where the old expressions read it, in their order. */

/* Collects the inputs for obs_scene_audio_window_pick_batch() with the exact
 * short-circuit reads of the original `visible && active(show) ? show :
 * !visible && active(hide) ? hide : source`. */
static inline struct obs_scene_audio_window_pick_input audio_window_pick_collect(const struct obs_scene_item *item)
{
	struct obs_scene_audio_window_pick_input in = {0};

	in.visible = os_atomic_load_bool(&item->visible);
	if (in.visible)
		in.show_active = scene_transition_active(item->show_transition);
	if (!in.show_active) {
		in.visible = os_atomic_load_bool(&item->visible);
		if (!in.visible)
			in.hide_active = scene_transition_active(item->hide_transition);
	}
	return in;
}

static inline struct obs_source *audio_window_child_source(const struct obs_scene_item *item, int child)
{
	switch (child) {
	case OBS_SCENE_AUDIO_WINDOW_SHOW:
		return item->show_transition;
	case OBS_SCENE_AUDIO_WINDOW_HIDE:
		return item->hide_transition;
	case OBS_SCENE_AUDIO_WINDOW_SOURCE:
	default:
		return item->source;
	}
}

/* The reads of the old `item->visible || active(hide)`: visible, and the
 * hide transition only when not visible. */
static inline void audio_window_heard(const struct obs_scene_item *item, bool *visible, bool *hide_active)
{
	*visible = os_atomic_load_bool(&item->visible);
	if (!*visible)
		*hide_active = scene_transition_active(item->hide_transition);
}

static bool scene_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio_output, uint32_t mixers,
			       size_t channels, size_t sample_rate)
{
	enum { SCENE_AUDIO_BATCH_SIZE = 64 };
	uint64_t timestamp = 0;
	bool silent = true;
	float buf[AUDIO_OUTPUT_FRAMES];
	struct obs_source_audio_mix child_audio;
	struct obs_scene *scene = data;
	struct obs_scene_item *item;
	struct obs_scene_item *batch_items[SCENE_AUDIO_BATCH_SIZE];
	struct obs_source *batch_sources[SCENE_AUDIO_BATCH_SIZE];
	struct obs_scene_audio_window_pick_input pick_inputs[SCENE_AUDIO_BATCH_SIZE];
	struct obs_scene_audio_window_count_input count_inputs[SCENE_AUDIO_BATCH_SIZE];
	int children[SCENE_AUDIO_BATCH_SIZE];
	bool counted[SCENE_AUDIO_BATCH_SIZE];
	uint64_t ts_batch[SCENE_AUDIO_BATCH_SIZE];

	audio_lock(scene);

	item = scene->first_item;
	while (item) {
		size_t n = 0;
		while (item && n < SCENE_AUDIO_BATCH_SIZE) {
			batch_items[n] = item;
			pick_inputs[n] = audio_window_pick_collect(item);
			n++;
			item = item->next;
		}

		obs_scene_audio_window_pick_batch(pick_inputs, children, n);

		for (size_t i = 0; i < n; i++) {
			struct obs_source *source = audio_window_child_source(batch_items[i], children[i]);
			const bool pending = obs_source_audio_pending(source);
			bool visible = false;
			bool hide_active = false;

			if (!pending)
				audio_window_heard(batch_items[i], &visible, &hide_active);

			batch_sources[i] = source;
			count_inputs[i].pending = pending;
			count_inputs[i].visible = visible;
			count_inputs[i].hide_active = hide_active;
		}

		obs_scene_audio_window_counts_batch(count_inputs, counted, n);

		size_t ts_count = 0;
		for (size_t i = 0; i < n; i++) {
			if (counted[i])
				ts_batch[ts_count++] = obs_source_get_audio_timestamp(batch_sources[i]);
		}
		if (ts_count > 0)
			timestamp = obs_scene_audio_window_earliest_batch(timestamp, ts_batch, ts_count, &silent);
	}

	if (silent) {
		/* just process all pending audio actions if no audio playing,
		 * otherwise audio actions will just never be processed */
		item = scene->first_item;
		while (item) {
			process_all_audio_actions(item, sample_rate);
			item = item->next;
		}

		audio_unlock(scene);
		return false;
	}

	item = scene->first_item;
	while (item) {
		size_t n = 0;
		while (item && n < SCENE_AUDIO_BATCH_SIZE) {
			batch_items[n] = item;
			pick_inputs[n] = audio_window_pick_collect(item);
			n++;
			item = item->next;
		}

		obs_scene_audio_window_pick_batch(pick_inputs, children, n);

		for (size_t i = 0; i < n; i++) {
			struct obs_scene_item *cur = batch_items[i];
			struct obs_source *source = audio_window_child_source(cur, children[i]);
			struct obs_scene_audio_window window;
			uint64_t source_ts = 0;
			bool apply_buf;
			bool pending;
			bool visible = false;
			bool hide_active = false;

			apply_buf = apply_scene_item_volume(cur, buf, timestamp, sample_rate);

			pending = obs_source_audio_pending(source);
			if (!pending)
				source_ts = obs_source_get_audio_timestamp(source);

			if (!pending && !apply_buf)
				audio_window_heard(cur, &visible, &hide_active);

			window = obs_scene_audio_window_item_mix(pending, source_ts, timestamp, sample_rate, apply_buf,
								 visible, hide_active);
			if (!window.mix)
				continue;

			obs_source_get_audio_mix(source, &child_audio);

			float *out_planes[MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS];
			const float *in_planes[MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS];
			size_t plane_count = 0;
			for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
				if ((mixers & (1u << mix)) == 0)
					continue;

				for (size_t ch = 0; ch < channels; ch++) {
					out_planes[plane_count] = audio_output->output[mix].data[ch];
					in_planes[plane_count] = child_audio.output[mix].data[ch];
					plane_count++;
					if (plane_count == MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS) {
						obs_scene_audio_mix_planes(out_planes, in_planes, plane_count,
									   apply_buf ? buf : NULL, window.pos,
									   window.count, source->audio_is_duplicated);
						plane_count = 0;
					}
				}
			}
			if (plane_count > 0) {
				obs_scene_audio_mix_planes(out_planes, in_planes, plane_count, apply_buf ? buf : NULL,
							   window.pos, window.count, source->audio_is_duplicated);
			}
		}
	}

	*ts_out = timestamp;
	audio_unlock(scene);

	return true;
}

/* The enum_active_sources and enum_all_sources callbacks, in
 * obs-scene-enum-sources.c.h (#6071). */
void scene_enum_active_sources(void *data, obs_source_enum_proc_t enum_callback, void *param);
void scene_enum_all_sources(void *data, obs_source_enum_proc_t enum_callback, void *param);
enum gs_color_space scene_video_get_color_space(void *data, size_t count, const enum gs_color_space *preferred_spaces);

const struct obs_source_info scene_info = {
	.id = "scene",
	.type = OBS_SOURCE_TYPE_SCENE,
	.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW | OBS_SOURCE_COMPOSITE | OBS_SOURCE_DO_NOT_DUPLICATE |
			OBS_SOURCE_SRGB | OBS_SOURCE_REQUIRES_CANVAS,
	.get_name = scene_getname,
	.create = scene_create,
	.destroy = scene_destroy,
	.video_tick = scene_video_tick,
	.video_render = scene_video_render,
	.audio_render = scene_audio_render,
	.get_width = scene_getwidth,
	.get_height = scene_getheight,
	.load = scene_load,
	.save = scene_save,
	.enum_active_sources = scene_enum_active_sources,
	.enum_all_sources = scene_enum_all_sources,
	.video_get_color_space = scene_video_get_color_space,
};

const struct obs_source_info group_info = {
	.id = "group",
	.type = OBS_SOURCE_TYPE_SCENE,
	.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW | OBS_SOURCE_COMPOSITE | OBS_SOURCE_SRGB |
			OBS_SOURCE_REQUIRES_CANVAS,
	.get_name = group_getname,
	.create = scene_create,
	.destroy = scene_destroy,
	.video_tick = scene_video_tick,
	.video_render = scene_video_render,
	.audio_render = scene_audio_render,
	.get_width = scene_getwidth,
	.get_height = scene_getheight,
	.load = scene_load,
	.save = scene_save,
	.enum_active_sources = scene_enum_active_sources,
	.enum_all_sources = scene_enum_all_sources,
	.video_get_color_space = scene_video_get_color_space,
};

static inline obs_scene_t *create_id(obs_canvas_t *canvas, const char *id, const char *name)
{
	struct obs_source *source = obs_source_create_canvas(canvas, id, name, NULL, NULL);
	return source->context.data;
}

static inline obs_scene_t *create_private_id(obs_canvas_t *canvas, const char *id, const char *name)
{
	struct obs_source *source = obs_source_create_private_with_canvas(canvas, id, name, NULL);
	return source->context.data;
}

static inline void duplicate_item_data(struct obs_scene_item *dst, struct obs_scene_item *src,
				       bool defer_texture_update, bool duplicate_hotkeys)
{
	struct obs_scene *dst_scene = dst->parent;

	if (!os_atomic_load_bool(&src->user_visible))
		obs_sceneitem_set_visibility(dst, false);

	dst->selected = src->selected;
	dst->pos = src->pos;
	dst->rot = src->rot;
	dst->scale = src->scale;
	/* The scale is relative to the canvas size it was set at. */
	dst->scale_ref = src->scale_ref;
	dst->align = src->align;
	dst->last_width = src->last_width;
	dst->last_height = src->last_height;
	dst->output_scale = src->output_scale;
	dst->scale_filter = src->scale_filter;
	dst->blend_method = src->blend_method;
	dst->blend_type = src->blend_type;
	dst->box_transform = src->box_transform;
	dst->box_scale = src->box_scale;
	dst->draw_transform = src->draw_transform;
	dst->bounds_type = src->bounds_type;
	dst->bounds_align = src->bounds_align;
	dst->bounds = src->bounds;
	dst->crop_to_bounds = src->crop_to_bounds;
	dst->bounds_crop = src->bounds_crop;

	if (src->show_transition) {
		obs_source_t *transition =
			obs_source_duplicate(src->show_transition, obs_source_get_name(src->show_transition), true);
		obs_sceneitem_set_transition(dst, true, transition);
		obs_source_release(transition);
	}
	if (src->hide_transition) {
		obs_source_t *transition =
			obs_source_duplicate(src->hide_transition, obs_source_get_name(src->hide_transition), true);
		obs_sceneitem_set_transition(dst, false, transition);
		obs_source_release(transition);
	}
	dst->show_transition_duration = src->show_transition_duration;
	dst->hide_transition_duration = src->hide_transition_duration;

	if (duplicate_hotkeys && !dst_scene->source->context.private) {
		struct dstr show = {0};
		struct dstr hide = {0};
		obs_data_array_t *data0 = NULL;
		obs_data_array_t *data1 = NULL;

		obs_hotkey_pair_save(src->toggle_visibility, &data0, &data1);
		obs_hotkey_pair_load(dst->toggle_visibility, data0, data1);

		/* Fix scene item ID */
		dstr_printf(&show, "libobs.show_scene_item.%" PRIi64, dst->id);
		dstr_printf(&hide, "libobs.hide_scene_item.%" PRIi64, dst->id);
		obs_hotkey_pair_set_names(dst->toggle_visibility, show.array, hide.array);

		obs_data_array_release(data0);
		obs_data_array_release(data1);
		dstr_free(&show);
		dstr_free(&hide);
	}

	obs_sceneitem_set_crop(dst, &src->crop);
	obs_sceneitem_set_locked(dst, src->locked);

	if (defer_texture_update) {
		os_atomic_set_bool(&dst->update_transform, true);
	}

	obs_data_apply(dst->private_settings, src->private_settings);
}

static inline void obs_scene_addref(obs_scene_t *scene)
{
	if (scene)
		obs_source_addref(scene->source);
}

static void init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	struct obs_data_array *hotkey_array;
	obs_data_t *hotkey_data = scene->source->context.hotkey_data;

	struct dstr show = {0};
	struct dstr hide = {0};
	struct dstr legacy = {0};
	struct dstr show_desc = {0};
	struct dstr hide_desc = {0};

	dstr_printf(&show, "libobs.show_scene_item.%" PRIi64, item->id);
	dstr_printf(&hide, "libobs.hide_scene_item.%" PRIi64, item->id);

	dstr_copy(&show_desc, obs->hotkeys.sceneitem_show);
	dstr_replace(&show_desc, "%1", name);
	dstr_copy(&hide_desc, obs->hotkeys.sceneitem_hide);
	dstr_replace(&hide_desc, "%1", name);

	/* Check if legacy keys exists, migrate if necessary */
	dstr_printf(&legacy, "libobs.show_scene_item.%s", name);
	hotkey_array = obs_data_get_array(hotkey_data, legacy.array);
	if (hotkey_array) {
		obs_data_set_array(hotkey_data, show.array, hotkey_array);
		obs_data_array_release(hotkey_array);
	}

	dstr_printf(&legacy, "libobs.hide_scene_item.%s", name);
	hotkey_array = obs_data_get_array(hotkey_data, legacy.array);
	if (hotkey_array) {
		obs_data_set_array(hotkey_data, hide.array, hotkey_array);
		obs_data_array_release(hotkey_array);
	}

	item->toggle_visibility =
		obs_hotkey_pair_register_source(scene->source, show.array, show_desc.array, hide.array, hide_desc.array,
						obs_sceneitem_hotkey_show, obs_sceneitem_hotkey_hide, item, item);

	dstr_free(&show);
	dstr_free(&hide);
	dstr_free(&legacy);
	dstr_free(&show_desc);
	dstr_free(&hide_desc);
}

static inline bool source_has_audio(obs_source_t *source)
{
	return (source->info.output_flags & (OBS_SOURCE_AUDIO | OBS_SOURCE_COMPOSITE)) != 0;
}

static obs_sceneitem_t *obs_scene_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					       int64_t id)
{
	struct obs_scene_item *last;
	struct obs_scene_item *item;
	pthread_mutex_t mutex;

	struct item_action action = {.visible = true, .timestamp = os_gettime_ns()};

	if (!scene)
		return NULL;

	source = obs_source_get_ref(source);
	if (!source) {
		blog(LOG_ERROR, "Tried to add a NULL source to a scene");
		return NULL;
	}

	if (os_atomic_load_bool(&source->removed)) {
		blog(LOG_WARNING, "Tried to add a removed source to a scene");
		goto release_source_and_fail;
	}

	if (pthread_mutex_init(&mutex, NULL) != 0) {
		blog(LOG_WARNING, "Failed to create scene item mutex");
		goto release_source_and_fail;
	}

	if (!obs_source_add_active_child(scene->source, source)) {
		blog(LOG_WARNING, "Failed to add source to scene due to "
				  "infinite source recursion");
		pthread_mutex_destroy(&mutex);
		goto release_source_and_fail;
	}

	item = bzalloc(sizeof(struct obs_scene_item));
	item->source = source;
	item->id = id ? id : ++scene->id_counter;
	item->parent = scene;
	item->ref = 1;
	item->align = OBS_ALIGN_TOP | OBS_ALIGN_LEFT;
	item->actions_mutex = mutex;
	os_atomic_set_bool(&item->user_visible, true);
	item->locked = false;
	item->is_group = strcmp(source->info.id, group_info.id) == 0;
	item->is_scene = strcmp(source->info.id, scene_info.id) == 0;
	item->private_settings = obs_data_create();
	item->toggle_visibility = OBS_INVALID_HOTKEY_PAIR_ID;
	item->absolute_coordinates = scene->absolute_coordinates;
	os_atomic_set_long(&item->active_refs, 1);
	vec2_set(&item->scale, 1.0f, 1.0f);
	get_scene_dimensions(item, &item->scale_ref.x, &item->scale_ref.y);
	matrix4_identity(&item->draw_transform);
	matrix4_identity(&item->box_transform);

	/* Ensure initial position is still top-left corner in relative mode. */
	if (!item->absolute_coordinates)
		pos_from_absolute(&item->pos, &item->pos, item);

	if (source_has_audio(source)) {
		os_atomic_set_bool(&item->visible, false);
		da_push_back(item->audio_actions, &action);
	} else {
		os_atomic_set_bool(&item->visible, true);
	}

	full_lock(scene);

	if (insert_after) {
		obs_sceneitem_t *next = insert_after->next;
		if (next)
			next->prev = item;
		item->next = insert_after->next;
		item->prev = insert_after;
		insert_after->next = item;
	} else {
		last = scene->first_item;
		if (!last) {
			scene->first_item = item;
		} else {
			while (last->next)
				last = last->next;

			last->next = item;
			item->prev = last;
		}
	}

	full_unlock(scene);

	if (!scene->source->context.private)
		init_hotkeys(scene, item, obs_source_get_name(source));

	signal_handler_connect(obs_source_get_signal_handler(source), "rename", obs_sceneitem_hotkey_renamed, item);

	return item;

release_source_and_fail:
	obs_source_release(source);
	return NULL;
}

static void obs_sceneitem_remove_internal(obs_sceneitem_t *item)
{
	obs_scene_t *parent = item->parent;
	item->removed = true;

	obs_sceneitem_select(item, false);
	obs_sceneitem_set_visibility(item, false);

	detach_sceneitem(item);
	signal_item_remove(parent, item);

	obs_sceneitem_set_transition(item, true, NULL);
	obs_sceneitem_set_transition(item, false, NULL);
}

static void signal_parent(obs_scene_t *parent, const char *command, calldata_t *params)
{
	calldata_set_ptr(params, "scene", parent);
	signal_handler_signal(parent->source->context.signals, command, params);
}

#define do_update_transform(item)                                          \
	do {                                                               \
		if (!item->parent || item->parent->is_group)               \
			os_atomic_set_bool(&item->update_transform, true); \
		else                                                       \
			update_item_transform(item, false);                \
	} while (false)

/* Dependency of the extracted bounds setters; keep update dispatch here. */
static void scene_item_bounds_update_transform(obs_sceneitem_t *item)
{
	do_update_transform(item);
}

static inline void signal_reorder(struct obs_scene_item *item)
{
	const char *command = NULL;
	struct calldata params;
	uint8_t stack[128];

	command = "reorder";

	calldata_init_fixed(&params, stack, sizeof(stack));
	signal_parent(item->parent, command, &params);
}

static inline void signal_refresh(obs_scene_t *scene)
{
	const char *command = NULL;
	struct calldata params;
	uint8_t stack[128];

	command = "refresh";

	calldata_init_fixed(&params, stack, sizeof(stack));
	signal_parent(scene, command, &params);
}

/* rust/obs-scene's item_order mirrors these values and the pair layout. */
_Static_assert(OBS_ORDER_MOVE_UP == 0, "OBS_ORDER_MOVE_UP");
_Static_assert(OBS_ORDER_MOVE_DOWN == 1, "OBS_ORDER_MOVE_DOWN");
_Static_assert(OBS_ORDER_MOVE_TOP == 2, "OBS_ORDER_MOVE_TOP");
_Static_assert(OBS_ORDER_MOVE_BOTTOM == 3, "OBS_ORDER_MOVE_BOTTOM");
_Static_assert(sizeof(struct obs_sceneitem_order_info) == 2 * sizeof(void *), "struct obs_sceneitem_order_info");

/* The matrix math is obs-scene-group-transform.c.h. The scene still reads
 * the item, still converts absolute and relative coordinates, and still
 * decides whether to invert the group's draw transform. */

static void get_ungrouped_transform(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos, struct vec2 *scale,
				    float *rot)
{
	struct vec2 scale_abs;
	struct vec2 pos_abs;

	if (item->absolute_coordinates) {
		vec2_copy(&scale_abs, scale);
		vec2_copy(&pos_abs, pos);
	} else {
		size_to_absolute(&scale_abs, scale, item);
		pos_to_absolute(&pos_abs, pos, item);
	}

	obs_scene_group_transform(&group->draw_transform, &pos_abs, &scale_abs, rot, group->rot);

	if (item->absolute_coordinates) {
		vec2_copy(scale, &scale_abs);
		vec2_copy(pos, &pos_abs);
	} else {
		size_from_absolute(scale, &scale_abs, item);
		pos_from_absolute(pos, &pos_abs, item);
	}
}

/* A visible item's source is an active child of the scene that holds it.
 * When an item moves to another scene (into or out of a group), move that
 * relationship along, or activation and deactivation walk different trees and
 * the source's activate/show counts drift (obsproject/obs-studio#9961).
 * Add before removing so a source that stays on screen never drops to zero. */
struct contains_source_info {
	obs_source_t *target;
	bool found;
};

static void contains_source_cb(obs_source_t *parent, obs_source_t *child, void *param)
{
	struct contains_source_info *info = param;
	UNUSED_PARAMETER(parent);
	if (child == info->target)
		info->found = true;
}

/* Whether moving `item` into `to` would make a scene contain itself: `to` is
 * the item's own source or somewhere inside it (obsproject/obs-studio#10466). */
static bool move_would_recurse(obs_scene_t *to, obs_sceneitem_t *item)
{
	if (item->source == to->source)
		return true;

	struct contains_source_info info = {to->source, false};
	obs_source_enum_full_tree(item->source, contains_source_cb, &info);
	return info.found;
}

static void move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	if (!obs_scene_item_order_moves_scene(from, to))
		return;

	if (!obs_scene_item_order_item_active(os_atomic_load_long(&item->active_refs)))
		return;

	if (to)
		obs_source_add_active_child(to->source, item->source);
	if (from)
		obs_source_remove_active_child(from->source, item->source);
}

static void remove_group_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	obs_scene_t *parent = item->parent;
	if (!parent || !group)
		return;

	get_ungrouped_transform(group, item, &item->pos, &item->scale, &item->rot);

	update_item_transform(item, false);
}

static void apply_group_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	struct matrix4 transform;
	struct vec2 scale_abs;
	struct vec2 pos_abs;
	float rot;

	if (item->absolute_coordinates) {
		vec2_copy(&scale_abs, &item->scale);
		vec2_copy(&pos_abs, &item->pos);
	} else {
		size_to_absolute(&scale_abs, &item->scale, item);
		pos_to_absolute(&pos_abs, &item->pos, item);
	}

	matrix4_inv(&transform, &group->draw_transform);

	rot = item->rot;
	obs_scene_group_transform(&transform, &pos_abs, &scale_abs, &rot, -group->rot);

	if (item->absolute_coordinates) {
		vec2_copy(&item->scale, &scale_abs);
		vec2_copy(&item->pos, &pos_abs);
	} else {
		size_from_absolute(&item->scale, &scale_abs, item);
		pos_from_absolute(&item->pos, &pos_abs, item);
	}
	item->rot = rot;

	update_item_transform(item, false);
}

static void build_current_order_info(obs_scene_t *scene, struct obs_sceneitem_order_info **items_out, size_t *size_out)
{
	DARRAY(struct obs_sceneitem_order_info) items;
	da_init(items);

	obs_sceneitem_t *item = scene->first_item;
	while (item) {
		struct obs_sceneitem_order_info info = {0};
		info.item = item;
		da_push_back(items, &info);

		if (item->is_group) {
			obs_scene_t *sub_scene = item->source->context.data;

			full_lock(sub_scene);

			obs_sceneitem_t *sub_item = sub_scene->first_item;

			while (sub_item) {
				info.group = item;
				info.item = sub_item;
				da_push_back(items, &info);

				sub_item = sub_item->next;
			}

			full_unlock(sub_scene);
		}

		item = item->next;
	}

	*items_out = items.array;
	*size_out = items.num;
}

/* An enum obs_scene_item_order_check value (obs_scene_item_order_reorder_check()). */
static int sceneitems_check2(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size)
{
	struct obs_sceneitem_order_info *cur_items;
	size_t cur_size;

	build_current_order_info(scene, &cur_items, &cur_size);
	int check = obs_scene_item_order_reorder_check(cur_items, cur_size, items, size);
	bfree(cur_items);
	return check;
}

static obs_sceneitem_t *get_sceneitem_parent_group(obs_scene_t *scene, obs_sceneitem_t *group_subitem)
{
	if (group_subitem->is_group)
		return NULL;

	obs_sceneitem_t *item = scene->first_item;
	while (item) {
		if (item->is_group && item->source->context.data == group_subitem->parent)
			return item;
		item = item->next;
	}

	return NULL;
}

/* Private callable seam: the shared walk stays here for reorder callers. */
obs_sceneitem_t *obs_sceneitem_parent_group_lookup(obs_scene_t *scene, obs_sceneitem_t *group_subitem);

obs_sceneitem_t *obs_sceneitem_parent_group_lookup(obs_scene_t *scene, obs_sceneitem_t *group_subitem)
{
	return get_sceneitem_parent_group(scene, group_subitem);
}

static void obs_sceneitem_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item)
{
	obs_data_array_t *data0 = NULL;
	obs_data_array_t *data1 = NULL;

	obs_hotkey_pair_save(item->toggle_visibility, &data0, &data1);
	obs_hotkey_pair_unregister(item->toggle_visibility);

	init_hotkeys(parent, item, obs_source_get_name(item->source));
	obs_hotkey_pair_load(item->toggle_visibility, data0, data1);

	obs_data_array_release(data0);
	obs_data_array_release(data1);
}

/* stop_item_transition() and obs_sceneitem_do_transition() are in
 * obs-sceneitem-do-transition.c.h (#6037). */

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef audio_lock
#undef video_lock
#undef audio_unlock
#undef video_unlock
#undef do_update_transform
