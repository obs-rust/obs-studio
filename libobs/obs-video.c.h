/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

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

static uint64_t tick_sources(uint64_t cur_time, uint64_t last_time)
{
	return obs_video_tick_sources(&obs->data, cur_time, last_time, obs->video.video_frame_interval_ns);
}

/* in obs-display.c */
extern void render_display(struct obs_display *display);

static inline void render_displays(void)
{
	struct obs_display *display;

	if (!obs->data.valid)
		return;

	gs_enter_context(obs->video.graphics);
	source_profiler_stage_begin(SOURCE_PROFILER_STAGE_DISPLAY_RENDER);

	/* render extra displays/swaps */
	pthread_mutex_lock(&obs->data.displays_mutex);

	display = obs->data.first_display;
	while (display) {
		render_display(display);
		display = display->next;
	}

	pthread_mutex_unlock(&obs->data.displays_mutex);

	source_profiler_stage_end();
	gs_leave_context();
}

/* A copy of the canvas, made while it stays the bound target: no shader
 * pass and no render target switch (#7451). Keep one texture per mix,
 * never a result per source or per frame, and make it again only when the
 * canvas size changes. */
static gs_texture_t *snapshot_backdrop(struct obs_core_video_mix *mix, uint32_t width, uint32_t height)
{
	gs_texture_t *copy = mix->backdrop_texture;
	if (copy && (gs_texture_get_width(copy) != width || gs_texture_get_height(copy) != height)) {
		gs_texture_destroy(copy);
		copy = NULL;
	}
	if (!copy)
		copy = gs_texture_create(width, height, GS_BGRA, 1, NULL, 0);
	mix->backdrop_texture = copy;
	if (copy)
		gs_copy_texture(copy, mix->render_texture);
	return copy;
}

static void draw_backdrop(struct obs_core_video_mix *mix, obs_sceneitem_t *item, float crop_x, float crop_y)
{
	const uint32_t width = mix->ovi.base_width;
	const uint32_t height = mix->ovi.base_height;
	if (gs_get_effect() || gs_get_color_space() != GS_CS_SRGB || gs_get_render_target() != mix->render_texture ||
	    gs_texture_get_color_format(mix->render_texture) != GS_BGRA)
		return;
	struct gs_rect viewport;
	gs_get_viewport(&viewport);
	if (viewport.x || viewport.y || viewport.cx != (int)width || viewport.cy != (int)height)
		return;

	gs_texture_t *foreground = item->item_render ? gs_texrender_get_texture(item->item_render) : NULL;
	if (item->item_render && !foreground)
		return;
	const uint32_t cx = foreground ? gs_texture_get_width(foreground) : item->last_width;
	const uint32_t cy = foreground ? gs_texture_get_height(foreground) : item->last_height;
	if (!cx || !cy)
		return;

	const bool srgb = gs_framebuffer_srgb_enabled();
	gs_texture_t *texture = snapshot_backdrop(mix, width, height);
	if (!texture)
		return;

	struct matrix4 transform;
	gs_matrix_get(&transform);
	uint8_t stack[512];
	calldata_t args;
	calldata_init_fixed(&args, stack, sizeof(stack));
	calldata_set_ptr(&args, "texture", texture);
	calldata_set_ptr(&args, "transform", &transform);
	calldata_set_float(&args, "crop_x", (double)crop_x);
	calldata_set_float(&args, "crop_y", (double)crop_y);
	calldata_set_int(&args, "width", width);
	calldata_set_int(&args, "height", height);
	calldata_set_int(&args, "item_width", cx);
	calldata_set_int(&args, "item_height", cy);

	const struct obs_backdrop_pass *pass = obs->video.backdrop_pass;
	obs->video.backdrop_pass = NULL;
	const bool linear = gs_get_linear_srgb();
	gs_matrix_push();
	gs_projection_push();
	gs_viewport_push();
	gs_blend_state_push();
	proc_handler_call(item->source->context.procs, "obs_rust_draw_backdrop_v1", &args);
	gs_blend_state_pop();
	gs_viewport_pop();
	gs_projection_pop();
	gs_matrix_pop();
	gs_set_linear_srgb(linear);
	gs_enable_framebuffer_srgb(srgb);
	obs->video.backdrop_pass = pass;
}

static const char *render_main_texture_name = "render_main_texture";
static inline gs_texture_t *render_main_texture(struct obs_core_video_mix *video)
{
	/* Encoder-only mixes have no canvas readers. Borrow only for this output_frame:
	 * mixes_mutex keeps the earlier mix alive, callbacks need their own target,
	 * and matching texture formats preserve staging and conversion parity. */
	size_t reuse_idx;
	if (video->encoder_only_mix && obs_video_can_reuse_mix_texture(video, &reuse_idx)) {
		gs_texture_t *const reused = obs->video.mixes.array[reuse_idx]->render_texture;
		if (reused && video->render_texture &&
		    gs_texture_get_color_format(reused) == gs_texture_get_color_format(video->render_texture)) {
			pthread_mutex_lock(&obs->data.draw_callbacks_mutex);
			const bool have_callbacks = obs->data.draw_callbacks.num || obs->data.rendered_callbacks.num;
			pthread_mutex_unlock(&obs->data.draw_callbacks_mutex);
			if (!have_callbacks) {
				/* Do not advertise the untouched owned texture to later mixes. */
				os_atomic_store_bool(&video->texture_rendered, false);
				return reused;
			}
		}
	}

	uint32_t base_width = video->ovi.base_width;
	uint32_t base_height = video->ovi.base_height;

	profile_start(render_main_texture_name);
	source_profiler_stage_begin(SOURCE_PROFILER_STAGE_CANVAS_COMPOSITE);
	GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_MAIN_TEXTURE, render_main_texture_name);

	struct vec4 clear_color;
	vec4_set(&clear_color, 0.0f, 0.0f, 0.0f, 0.0f);

	gs_set_render_target_with_color_space(video->render_texture, NULL, video->render_space);
	gs_clear(GS_CLEAR_COLOR, &clear_color, 1.0f, 0);

	set_render_size(base_width, base_height);

	pthread_mutex_lock(&obs->data.draw_callbacks_mutex);

	for (size_t i = obs->data.draw_callbacks.num; i > 0; i--) {
		struct draw_callback *const callback = obs->data.draw_callbacks.array + (i - 1);
		callback->draw(callback->param, base_width, base_height);
	}

	pthread_mutex_unlock(&obs->data.draw_callbacks_mutex);

	/* In some cases we can reuse a previous mix's texture and save re-rendering everything */
	if (obs_video_can_reuse_mix_texture(video, &reuse_idx))
		draw_mix_texture(reuse_idx);
	else
		obs_view_render(video->view);

	os_atomic_store_bool(&video->texture_rendered, true);

	pthread_mutex_lock(&obs->data.draw_callbacks_mutex);

	for (size_t i = 0; i < obs->data.rendered_callbacks.num; ++i) {
		struct rendered_callback *const callback = &obs->data.rendered_callbacks.array[i];
		callback->rendered(callback->param);
	}

	pthread_mutex_unlock(&obs->data.draw_callbacks_mutex);

	GS_DEBUG_MARKER_END();
	source_profiler_stage_end();
	profile_end(render_main_texture_name);
	return video->render_texture;
}

/* The scale types obs-video-copy-plan.h copies. */
_Static_assert(OBS_VIDEO_COPY_SCALE_DISABLE == OBS_SCALE_DISABLE, "OBS_SCALE_DISABLE");
_Static_assert(OBS_VIDEO_COPY_SCALE_POINT == OBS_SCALE_POINT, "OBS_SCALE_POINT");
_Static_assert(OBS_VIDEO_COPY_SCALE_BICUBIC == OBS_SCALE_BICUBIC, "OBS_SCALE_BICUBIC");
_Static_assert(OBS_VIDEO_COPY_SCALE_BILINEAR == OBS_SCALE_BILINEAR, "OBS_SCALE_BILINEAR");
_Static_assert(OBS_VIDEO_COPY_SCALE_LANCZOS == OBS_SCALE_LANCZOS, "OBS_SCALE_LANCZOS");
_Static_assert(OBS_VIDEO_COPY_SCALE_AREA == OBS_SCALE_AREA, "OBS_SCALE_AREA");
_Static_assert(OBS_VIDEO_COPY_MAX == NUM_CHANNELS, "NUM_CHANNELS");

uint32_t obs_video_loaded_scale_effects(const struct obs_core_video *video);
gs_effect_t *obs_video_scale_effect_pointer(const struct obs_core_video *video, enum obs_video_scale_effect effect);

static inline gs_effect_t *get_scale_effect(struct obs_core_video_mix *mix, uint32_t width, uint32_t height)
{
	struct obs_core_video *video = &obs->video;
	struct obs_video_scale_input input = {
		.base_width = mix->ovi.base_width,
		.base_height = mix->ovi.base_height,
		.target_width = width,
		.target_height = height,
		.scale_type = (int)mix->ovi.scale_type,
		.loaded = obs_video_loaded_scale_effects(video),
	};

	/* The output's size is only read when the target is not close to the
	 * base size, as before. */
	if (!obs_video_scale_resolution_close(input.base_width, input.base_height, width, height)) {
		const struct video_output_info *info = video_output_get_info(mix->video);
		input.output_width = info->width;
		input.output_height = info->height;
	}

	return obs_video_scale_effect_pointer(video, obs_video_scale_effect_choice(&input));
}

static inline struct obs_video_scale_cache *obs_video_scale_effect_cache(struct obs_core_video_mix *mix,
									 gs_effect_t *effect)
{
	struct obs_video_scale_cache *cache = &mix->scale_effect_cache;

	if (cache->ready && cache->effect == effect)
		return cache;

	memset(cache, 0, sizeof(*cache));
	cache->effect = effect;
	cache->ready = true;
	if (effect) {
		cache->image = gs_effect_get_param_by_name(effect, "image");
		cache->base_dimension = gs_effect_get_param_by_name(effect, "base_dimension");
		cache->base_dimension_i = gs_effect_get_param_by_name(effect, "base_dimension_i");
		cache->draw = gs_effect_get_technique(effect, "Draw");
		cache->draw_horizontal = gs_effect_get_technique(effect, "DrawHorizontal");
		cache->draw_vertical = gs_effect_get_technique(effect, "DrawVertical");
	}
	return cache;
}

static inline struct obs_video_conversion_cache *obs_video_conversion_effect_cache(struct obs_core_video *video,
										   gs_effect_t *effect)
{
	struct obs_video_conversion_cache *cache = &video->conversion_effect_cache;

	if (cache->ready && cache->effect == effect)
		return cache;

	memset(cache, 0, sizeof(*cache));
	cache->effect = effect;
	cache->ready = true;
	if (effect) {
		cache->color_vec0 = gs_effect_get_param_by_name(effect, "color_vec0");
		cache->color_vec1 = gs_effect_get_param_by_name(effect, "color_vec1");
		cache->color_vec2 = gs_effect_get_param_by_name(effect, "color_vec2");
		cache->image = gs_effect_get_param_by_name(effect, "image");
		cache->width_i = gs_effect_get_param_by_name(effect, "width_i");
		cache->height_i = gs_effect_get_param_by_name(effect, "height_i");
		cache->sdr_white_nits_over_maximum = gs_effect_get_param_by_name(effect, "sdr_white_nits_over_maximum");
		cache->hdr_lw = gs_effect_get_param_by_name(effect, "hdr_lw");
	}
	return cache;
}

static inline void obs_video_draw_scale_pass(gs_technique_t *tech, gs_eparam_t *image, gs_eparam_t *bres,
					     gs_eparam_t *bres_i, gs_texture_t *src, gs_texture_t *dst,
					     uint32_t src_width, uint32_t src_height, uint32_t dst_width,
					     uint32_t dst_height, bool src_srgb, bool dst_srgb)
{
	gs_set_render_target(dst, NULL);
	set_render_size(dst_width, dst_height);

	if (bres) {
		struct vec2 base;
		vec2_set(&base, (float)src_width, (float)src_height);
		gs_effect_set_vec2(bres, &base);
	}

	if (bres_i) {
		struct vec2 base_i;
		vec2_set(&base_i, 1.0f / (float)src_width, 1.0f / (float)src_height);
		gs_effect_set_vec2(bres_i, &base_i);
	}

	if (src_srgb)
		gs_effect_set_texture_srgb(image, src);
	else
		gs_effect_set_texture(image, src);

	gs_enable_framebuffer_srgb(dst_srgb);
	gs_enable_blending(false);

	const size_t passes = gs_technique_begin(tech);
	for (size_t i = 0; i < passes; i++) {
		gs_technique_begin_pass(tech, i);
		gs_draw_sprite(src, 0, dst_width, dst_height);
		gs_technique_end_pass(tech);
	}
	gs_technique_end(tech);
}

static inline bool render_output_texture_lanczos(struct obs_core_video_mix *mix, gs_texture_t *texture,
						 gs_texture_t *target, gs_effect_t *effect, uint32_t width,
						 uint32_t height)
{
	const uint32_t base_width = mix->ovi.base_width;
	const uint32_t base_height = mix->ovi.base_height;
	struct obs_video_scale_cache *cache = obs_video_scale_effect_cache(mix, effect);

	if (height == base_height) {
		gs_technique_t *tech_h = cache->draw_horizontal;
		if (!tech_h)
			return false;
		obs_video_draw_scale_pass(tech_h, cache->image, cache->base_dimension, cache->base_dimension_i, texture,
					  target, base_width, base_height, width, height, true, true);
		gs_enable_blending(true);
		gs_enable_framebuffer_srgb(false);
		return true;
	}

	if (width == base_width) {
		gs_technique_t *tech_v = cache->draw_vertical;
		if (!tech_v)
			return false;
		obs_video_draw_scale_pass(tech_v, cache->image, cache->base_dimension, cache->base_dimension_i, texture,
					  target, base_width, base_height, width, height, true, true);
		gs_enable_blending(true);
		gs_enable_framebuffer_srgb(false);
		return true;
	}

	gs_technique_t *tech_h = cache->draw_horizontal;
	gs_technique_t *tech_v = cache->draw_vertical;
	if (!tech_h || !tech_v)
		return false;

	const uint64_t hv_pixels = (uint64_t)width * (uint64_t)base_height;
	const uint64_t vh_pixels = (uint64_t)base_width * (uint64_t)height;
	const bool h_first = hv_pixels <= vh_pixels;
	const uint32_t mid_width = h_first ? width : base_width;
	const uint32_t mid_height = h_first ? base_height : height;

	gs_texture_t *temp = mix->lanczos_temp_texture;
	if (!temp || gs_texture_get_width(temp) != mid_width || gs_texture_get_height(temp) != mid_height) {
		gs_texture_destroy(temp);
		temp = gs_texture_create(mid_width, mid_height, GS_RGBA16F, 1, NULL, GS_RENDER_TARGET);
		mix->lanczos_temp_texture = temp;
	}
	if (!temp)
		return false;

	gs_technique_t *pass1_tech = h_first ? tech_h : tech_v;
	gs_technique_t *pass2_tech = h_first ? tech_v : tech_h;

	/* Pass 1 outputs linear signed RGBA16F so negative Lanczos lobes and
	 * overshoot are preserved without 8-bit UNORM clamping or quantization. */
	obs_video_draw_scale_pass(pass1_tech, cache->image, cache->base_dimension, cache->base_dimension_i, texture,
				  temp, base_width, base_height, mid_width, mid_height, true, false);
	obs_video_draw_scale_pass(pass2_tech, cache->image, cache->base_dimension, cache->base_dimension_i, temp,
				  target, mid_width, mid_height, width, height, false, true);

	gs_enable_blending(true);
	gs_enable_framebuffer_srgb(false);
	return true;
}

static const char *render_output_texture_name = "render_output_texture";
static inline gs_texture_t *render_output_texture(struct obs_core_video_mix *mix, gs_texture_t *texture)
{
	struct obs_video_info *const ovi = &mix->ovi;
	gs_texture_t *target = mix->output_texture;
	const uint32_t width = gs_texture_get_width(target);
	const uint32_t height = gs_texture_get_height(target);
	if ((width == ovi->base_width) && (height == ovi->base_height))
		return texture;

	profile_start(render_output_texture_name);
	source_profiler_stage_begin(SOURCE_PROFILER_STAGE_OUTPUT_SCALE);

	gs_effect_t *effect = get_scale_effect(mix, width, height);
	if (effect && effect == obs->video.lanczos_effect &&
	    render_output_texture_lanczos(mix, texture, target, effect, width, height)) {
		source_profiler_stage_end();
		profile_end(render_output_texture_name);
		return target;
	}

	struct obs_video_scale_cache *cache = obs_video_scale_effect_cache(mix, effect);
	gs_technique_t *tech = cache->draw;
	gs_eparam_t *image = cache->image;
	gs_eparam_t *bres = cache->base_dimension;
	gs_eparam_t *bres_i = cache->base_dimension_i;
	size_t passes, i;

	gs_set_render_target(target, NULL);
	set_render_size(width, height);

	if (bres) {
		struct vec2 base;
		vec2_set(&base, (float)mix->ovi.base_width, (float)mix->ovi.base_height);
		gs_effect_set_vec2(bres, &base);
	}

	if (bres_i) {
		struct vec2 base_i;
		vec2_set(&base_i, 1.0f / (float)mix->ovi.base_width, 1.0f / (float)mix->ovi.base_height);
		gs_effect_set_vec2(bres_i, &base_i);
	}

	gs_effect_set_texture_srgb(image, texture);

	gs_enable_framebuffer_srgb(true);
	gs_enable_blending(false);
	passes = gs_technique_begin(tech);
	for (i = 0; i < passes; i++) {
		gs_technique_begin_pass(tech, i);
		gs_draw_sprite(texture, 0, width, height);
		gs_technique_end_pass(tech);
	}
	gs_technique_end(tech);
	gs_enable_blending(true);
	gs_enable_framebuffer_srgb(false);

	source_profiler_stage_end();
	profile_end(render_output_texture_name);

	return target;
}

static const char *render_convert_texture_name = "render_convert_texture";
static void render_convert_texture(struct obs_core_video_mix *video, gs_texture_t *const *const convert_textures,
				   gs_texture_t *texture)
{
	profile_start(render_convert_texture_name);
	source_profiler_stage_begin(SOURCE_PROFILER_STAGE_COLOR_CONVERT);

	gs_effect_t *effect = obs->video.conversion_effect;
	struct obs_video_conversion_cache *cache = obs_video_conversion_effect_cache(&obs->video, effect);
	gs_eparam_t *color_vec0 = cache->color_vec0;
	gs_eparam_t *color_vec1 = cache->color_vec1;
	gs_eparam_t *color_vec2 = cache->color_vec2;
	gs_eparam_t *image = cache->image;
	gs_eparam_t *width_i = cache->width_i;
	gs_eparam_t *height_i = cache->height_i;
	gs_eparam_t *sdr_white_nits_over_maximum = cache->sdr_white_nits_over_maximum;
	gs_eparam_t *hdr_lw = cache->hdr_lw;

	struct vec4 vec0, vec1, vec2;
	vec4_set(&vec0, video->color_matrix[4], video->color_matrix[5], video->color_matrix[6], video->color_matrix[7]);
	vec4_set(&vec1, video->color_matrix[0], video->color_matrix[1], video->color_matrix[2], video->color_matrix[3]);
	vec4_set(&vec2, video->color_matrix[8], video->color_matrix[9], video->color_matrix[10],
		 video->color_matrix[11]);

	gs_enable_blending(false);

	if (convert_textures[0]) {
		const float hdr_nominal_peak_level = obs->video.hdr_nominal_peak_level;
		const float multiplier = obs_get_video_sdr_white_level() / 10000.f;
		gs_effect_set_texture(image, texture);
		gs_effect_set_vec4(color_vec0, &vec0);
		gs_effect_set_float(sdr_white_nits_over_maximum, multiplier);
		gs_effect_set_float(hdr_lw, hdr_nominal_peak_level);
		render_convert_plane(effect, convert_textures[0], video->conversion_techs[0]);

		if (convert_textures[1]) {
			gs_effect_set_texture(image, texture);
			gs_effect_set_vec4(color_vec1, &vec1);
			if (!convert_textures[2])
				gs_effect_set_vec4(color_vec2, &vec2);
			gs_effect_set_float(width_i, video->conversion_width_i);
			gs_effect_set_float(height_i, video->conversion_height_i);
			gs_effect_set_float(sdr_white_nits_over_maximum, multiplier);
			gs_effect_set_float(hdr_lw, hdr_nominal_peak_level);
			render_convert_plane(effect, convert_textures[1], video->conversion_techs[1]);

			if (convert_textures[2]) {
				gs_effect_set_texture(image, texture);
				gs_effect_set_vec4(color_vec2, &vec2);
				gs_effect_set_float(width_i, video->conversion_width_i);
				gs_effect_set_float(height_i, video->conversion_height_i);
				gs_effect_set_float(sdr_white_nits_over_maximum, multiplier);
				gs_effect_set_float(hdr_lw, hdr_nominal_peak_level);
				render_convert_plane(effect, convert_textures[2], video->conversion_techs[2]);
			}
		}
	}

	gs_enable_blending(true);

	video->texture_converted = true;

	source_profiler_stage_end();
	profile_end(render_convert_texture_name);
}

/* The texture ring and channel counts obs-video-output-step.h copies. */
_Static_assert(OBS_VIDEO_STEP_TEXTURES == NUM_TEXTURES, "NUM_TEXTURES");
_Static_assert(OBS_VIDEO_STEP_CHANNELS == NUM_CHANNELS, "NUM_CHANNELS");

static const char *stage_output_texture_name = "stage_output_texture";
static inline void stage_output_texture(struct obs_core_video_mix *video, int cur_texture,
					gs_texture_t *const *const convert_textures, gs_texture_t *output_texture,
					gs_stagesurf_t *const *const copy_surfaces, size_t channel_count)
{
	profile_start(stage_output_texture_name);
	source_profiler_stage_begin(SOURCE_PROFILER_STAGE_STAGE_READBACK);

	unmap_last_surface(video);

	const struct obs_video_step_stage stage =
		obs_video_step_stage(video->gpu_conversion, video->texture_converted, channel_count);

	if (stage.staged) {
		for (size_t i = 0; i < stage.channels; i++) {
			gs_stagesurf_t *copy = copy_surfaces[i];
			if (copy)
				gs_stage_texture(copy, stage.from_output ? output_texture : convert_textures[i]);
			video->active_copy_surfaces[cur_texture][i] = copy;
		}

		for (size_t i = stage.channels; i < NUM_CHANNELS; ++i)
			video->active_copy_surfaces[cur_texture][i] = NULL;

		video->textures_copied[cur_texture] = true;
	}

	source_profiler_stage_end();
	profile_end(stage_output_texture_name);
}

static inline bool queue_frame(struct obs_core_video_mix *video, bool raw_active, struct obs_vframe_info *vframe_info)
{
	const enum obs_video_step_queue_action action = obs_video_step_queue(
		video->gpu_encoder_avail_queue.size, video->gpu_encoder_queue.size, vframe_info->count, raw_active);

	if (action == OBS_VIDEO_STEP_QUEUE_DUPLICATE) {
		struct obs_tex_frame *tf =
			deque_data(&video->gpu_encoder_queue, video->gpu_encoder_queue.size - sizeof(*tf));

		/* texture-based encoding is stopping */
		if (!tf) {
			return false;
		}

		tf->count++;
		video->gpu_encode_pending_posts++;
		goto finish;
	}

	struct obs_tex_frame tf;
	deque_pop_front(&video->gpu_encoder_avail_queue, &tf, sizeof(tf));

	if (tf.released) {
		obs_host_tex_frame_acquire(&tf);
		tf.released = false;
	}

	if (action == OBS_VIDEO_STEP_QUEUE_COPY) {
		gs_copy_texture(tf.tex, video->convert_textures_encode[0]);
		if (obs_video_step_queue_copy_uv(obs_host_nv12_planes_share_texture()))
			gs_copy_texture(tf.tex_uv, video->convert_textures_encode[1]);
	} else {
		gs_texture_t *tex = video->convert_textures_encode[0];
		gs_texture_t *tex_uv = video->convert_textures_encode[1];

		video->convert_textures_encode[0] = tf.tex;
		video->convert_textures_encode[1] = tf.tex_uv;

		tf.tex = tex;
		tf.tex_uv = tex_uv;
	}

	tf.count = 1;
	tf.timestamp = vframe_info->timestamp;
	tf.released = true;
	obs_host_tex_frame_release(&tf);
	deque_push_back(&video->gpu_encoder_queue, &tf, sizeof(tf));

	/* posted by output_frame() after gs_flush() (#6573) */
	video->gpu_encode_pending_posts++;

finish:
	vframe_info->count = obs_video_step_queue_count(vframe_info->count);
	return vframe_info->count;
}

extern void full_stop(struct obs_encoder *encoder);

static inline void encode_gpu(struct obs_core_video_mix *video, bool raw_active, struct obs_vframe_info *vframe_info)
{
	while (queue_frame(video, raw_active, vframe_info))
		;
}

static const char *output_gpu_encoders_name = "output_gpu_encoders";
static void output_gpu_encoders(struct obs_core_video_mix *video, bool raw_active)
{
	profile_start(output_gpu_encoders_name);
	source_profiler_stage_begin(SOURCE_PROFILER_STAGE_GPU_ENCODE_COPY);

	if (!video->texture_converted)
		goto end;
	if (!video->vframe_info_buffer_gpu.size)
		goto end;

	struct obs_vframe_info vframe_info;
	deque_pop_front(&video->vframe_info_buffer_gpu, &vframe_info, sizeof(vframe_info));

	pthread_mutex_lock(&video->gpu_encoder_mutex);
	encode_gpu(video, raw_active, &vframe_info);
	pthread_mutex_unlock(&video->gpu_encoder_mutex);

end:
	source_profiler_stage_end();
	profile_end(output_gpu_encoders_name);
}

static inline void render_video(struct obs_core_video_mix *video, bool raw_active, const bool gpu_active,
				int cur_texture)
{
	gs_begin_scene();

	gs_enable_depth_test(false);
	gs_set_cull_mode(GS_NEITHER);

	/* Scope the borrowed pass to canvas composition. Scaling, conversion
	 * and standalone previews must never participate. */
	const struct obs_backdrop_pass pass = {video, draw_backdrop};
	obs->video.backdrop_pass = video->render_space == GS_CS_SRGB ? &pass : NULL;
	gs_texture_t *const main_texture = render_main_texture(video);
	obs->video.backdrop_pass = NULL;

	const struct obs_video_step_render_targets targets = obs_video_step_render_targets(raw_active, gpu_active);
	if (targets.outputs) {
		gs_texture_t *const *convert_textures = video->convert_textures;
		gs_stagesurf_t *const *copy_surfaces = video->copy_surfaces[cur_texture];
		size_t channel_count = NUM_CHANNELS;
		gs_texture_t *output_texture = render_output_texture(video, main_texture);

		if (targets.encode) {
			convert_textures = video->convert_textures_encode;
			obs_host_gpu_encode_surfaces(video, &copy_surfaces, &channel_count);
		}

		const struct obs_video_step_render step =
			obs_video_step_render(raw_active, gpu_active, video->gpu_conversion);

		if (step.convert) {
			render_convert_texture(video, convert_textures, output_texture);
		}

		if (step.encode) {
			output_gpu_encoders(video, raw_active);
		}

		if (step.stage) {
			stage_output_texture(video, cur_texture, convert_textures, output_texture, copy_surfaces,
					     channel_count);
		}
	}

	gs_set_render_target(NULL, NULL);
	gs_enable_blending(true);

	gs_end_scene();
}

static inline bool download_frame(struct obs_core_video_mix *video, int prev_texture, struct video_data *frame)
{
	if (!video->textures_copied[prev_texture])
		return false;

	for (int channel = 0; channel < NUM_CHANNELS; ++channel) {
		gs_stagesurf_t *surface = video->active_copy_surfaces[prev_texture][channel];
		if (surface) {
			if (!gs_stagesurface_map(surface, &frame->data[channel], &frame->linesize[channel]))
				return false;

			video->mapped_surfaces[channel] = surface;
		}
	}
	return true;
}

static inline void output_video_data(struct obs_core_video_mix *video, struct video_data *input_frame, int count)
{
	const struct video_output_info *info;
	struct video_frame output_frame;
	bool locked;

	info = video_output_get_info(video->video);

	locked = video_output_lock_frame(video->video, &output_frame, count, input_frame->timestamp);
	if (locked) {
		if (video->gpu_conversion) {
			obs_video_set_gpu_converted_data(&output_frame, input_frame, info);
		} else {
			obs_video_copy_rgbx_frame(&output_frame, input_frame, info);
		}

		video_output_unlock_frame(video->video);
	}
}

static inline void video_sleep(struct obs_core_video *video, uint64_t interval_ns)
{
	struct obs_vframe_info vframe_info;
	uint64_t cur_time = obs_video_stats_frame_time(&video->stats);
	uint64_t t = cur_time + interval_ns;

	const bool slept = os_sleepto_ns(t);
	const struct obs_video_pacing_step step =
		obs_video_pacing_step(cur_time, interval_ns, slept, slept ? 0 : os_gettime_ns());
	const int count = step.count;
	obs_video_stats_set_frame_time(&video->stats, step.frame_time);

	obs_video_stats_add_frames(&video->stats, (uint32_t)count, (uint32_t)(count - 1));

	vframe_info.timestamp = cur_time;
	vframe_info.count = count;

	obs_video_start_ready_encoder_groups(video, step.frame_time);

	pthread_mutex_lock(&obs->video.mixes_mutex);
	for (size_t i = 0, num = obs->video.mixes.num; i < num; i++) {
		struct obs_core_video_mix *mix = obs->video.mixes.array[i];
		bool raw_active = mix->raw_was_active;
		bool gpu_active = mix->gpu_was_active;

		if (raw_active)
			deque_push_back(&mix->vframe_info_buffer, &vframe_info, sizeof(vframe_info));
		if (gpu_active)
			deque_push_back(&mix->vframe_info_buffer_gpu, &vframe_info, sizeof(vframe_info));
	}
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

static const char *output_frame_gs_context_name = "gs_context(video->graphics)";
static const char *output_frame_render_video_name = "render_video";
static const char *output_frame_download_frame_name = "download_frame";
static const char *output_frame_gs_flush_name = "gs_flush";
static const char *output_frame_output_video_data_name = "output_video_data";
static inline void output_frame(struct obs_core_video_mix *video, const struct obs_video_idle_frame_state *idle_state)
{
	const bool raw_active = video->raw_was_active;
	const bool gpu_active = video->gpu_was_active;
	/* Any mix but the main canvas's is read only through
	 * obs_render_canvas_texture*() and its outputs; take the ask the draws
	 * left since the last frame (#7455). */
	const bool canvas_mix = !obs->data.main_canvas || obs->data.main_canvas->mix != video;
	const bool texture_requested = os_atomic_exchange_bool(&video->texture_requested, false);

	const struct obs_video_idle_skip_input idle_input = {
		.raw_active = raw_active,
		.gpu_active = gpu_active,
		.display_managed = idle_state ? idle_state->display_managed : false,
		.enabled_displays = idle_state ? idle_state->enabled_displays : 0,
		.draw_callbacks = idle_state ? idle_state->draw_callbacks : 0,
		.rendered_callbacks = idle_state ? idle_state->rendered_callbacks : 0,
		.pending_frames = video->gpu_encode_pending_posts > 0 ? (size_t)video->gpu_encode_pending_posts : 0,
		.encoder_only_mix = video->encoder_only_mix,
		.canvas_mix = canvas_mix,
		.texture_requested = texture_requested,
	};
	if (obs_video_can_skip_idle_render(&idle_input)) {
		os_atomic_store_bool(&video->texture_rendered, false);
		return;
	}

	int cur_texture = video->cur_texture;
	int prev_texture = obs_video_step_ring(cur_texture).prev;
	struct video_data frame;
	bool frame_ready = 0;

	memset(&frame, 0, sizeof(struct video_data));

	profile_start(output_frame_gs_context_name);
	gs_enter_context(obs->video.graphics);

	profile_start(output_frame_render_video_name);
	GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_RENDER_VIDEO, output_frame_render_video_name);
	render_video(video, raw_active, gpu_active, cur_texture);
	GS_DEBUG_MARKER_END();
	profile_end(output_frame_render_video_name);

	if (obs_video_step_download(raw_active)) {
		profile_start(output_frame_download_frame_name);
		frame_ready = download_frame(video, prev_texture, &frame);
		profile_end(output_frame_download_frame_name);
	}

	profile_start(output_frame_gs_flush_name);
	gs_flush();
	profile_end(output_frame_gs_flush_name);

	/* The copies are submitted now, so the encode thread can take the
	 * frame at once: no start-up frame is held back (#6573). */
	for (; video->gpu_encode_pending_posts > 0; video->gpu_encode_pending_posts--)
		os_sem_post(video->gpu_encode_semaphore);

	gs_leave_context();
	profile_end(output_frame_gs_context_name);

	if (obs_video_step_output(raw_active, frame_ready)) {
		struct obs_vframe_info vframe_info;
		deque_pop_front(&video->vframe_info_buffer, &vframe_info, sizeof(vframe_info));

		frame.timestamp = vframe_info.timestamp;
		profile_start(output_frame_output_video_data_name);
		output_video_data(video, &frame, vframe_info.count);
		profile_end(output_frame_output_video_data_name);
	}

	video->cur_texture = obs_video_step_ring(video->cur_texture).next;
}

extern void stop_gpu_encoding_thread(struct obs_core_video_mix *video);
extern void free_gpu_encoding(struct obs_core_video_mix *video);

/* #7707: obs_view_remove() detaches a texture encoder that is still active
 * from the view's video_t, so its later stop no longer finds this mix and
 * the mix's GPU encode thread kept waiting on its semaphore forever, with the
 * encode pool. Stop the thread and free the pool before the mix is freed, as
 * the last stop_gpu_encode() would have; nothing is locked here. */
static void free_removed_mix_gpu_encoding(struct obs_core_video_mix *mix)
{
	stop_gpu_encoding_thread(mix);

	gs_enter_context(obs->video.graphics);
	pthread_mutex_lock(&mix->gpu_encoder_mutex);
	free_gpu_encoding(mix);
	pthread_mutex_unlock(&mix->gpu_encoder_mutex);
	gs_leave_context();
}

static inline void output_frames(bool *saw_display)
{
	DARRAY(struct obs_core_video_mix *) removed;
	da_init(removed);

	/* Snapshot display and callback state before taking mixes_mutex so
	 * displays_mutex is never nested inside mixes_mutex. */
	const struct obs_video_idle_frame_state idle_state = obs_video_query_idle_frame_state(saw_display);

	pthread_mutex_lock(&obs->video.mixes_mutex);
	for (size_t i = 0, num = obs->video.mixes.num; i < num; i++) {
		struct obs_core_video_mix *mix = obs->video.mixes.array[i];
		if (mix->view) {
			output_frame(mix, &idle_state);
		} else {
			obs->video.mixes.array[i] = NULL;
			da_push_back(removed, &mix);
			da_erase(obs->video.mixes, i);
			i--;
			num--;
		}
	}
	pthread_mutex_unlock(&obs->video.mixes_mutex);

	if (removed.num > 0) {
		for (size_t i = 0; i < removed.num; i++) {
			free_removed_mix_gpu_encoding(removed.array[i]);
			obs_free_video_mix(removed.array[i]);
		}
	}
	da_free(removed);
}

#define NBSP "\xC2\xA0"

extern THREAD_LOCAL bool is_graphics_thread;

static const char *tick_sources_name = "tick_sources";
static const char *render_displays_name = "render_displays";
static const char *output_frame_name = "output_frame";

bool obs_graphics_thread_loop(struct obs_graphics_context *context)
{
	uint64_t frame_start = os_gettime_ns();
	uint64_t frame_time_ns;

	obs_video_active_states_update();

	profile_start(context->video_thread_name);
	source_profiler_frame_begin();

	gs_enter_context(obs->video.graphics);
	gs_begin_frame();
	gs_leave_context();

	profile_start(tick_sources_name);
	context->last_time = tick_sources(obs_video_stats_frame_time(&obs->video.stats), context->last_time);
	profile_end(tick_sources_name);

	obs_host_pump_messages();

	source_profiler_render_begin();
	profile_start(output_frame_name);
	output_frames(&context->saw_display);
	profile_end(output_frame_name);

	profile_start(render_displays_name);
	render_displays();
	profile_end(render_displays_name);
	source_profiler_render_end();

	execute_graphics_tasks();

	frame_time_ns = os_gettime_ns() - frame_start;

	source_profiler_frame_collect();
	profile_end(context->video_thread_name);

	profile_reenable_thread();

	video_sleep(&obs->video, context->interval);

	const struct obs_video_frame_sums sums = {
		.frame_time_total_ns = context->frame_time_total_ns,
		.fps_total_ns = context->fps_total_ns,
		.fps_total_frames = context->fps_total_frames,
	};
	const struct obs_video_frame_stats stats = obs_video_frame_timing_stats(
		sums, frame_time_ns, obs_video_stats_frame_time(&obs->video.stats), context->last_time);
	if (stats.report)
		obs_video_stats_set_timing(&obs->video.stats, stats.fps, stats.avg_frame_time_ns);

	context->frame_time_total_ns = stats.sums.frame_time_total_ns;
	context->fps_total_ns = stats.sums.fps_total_ns;
	context->fps_total_frames = stats.sums.fps_total_frames;

	return !stop_requested();
}

void obs_run_remaining_graphics_tasks(void)
{
	is_graphics_thread = true;
	execute_graphics_tasks();
	is_graphics_thread = false;
}

/* Runs the last tasks. From then on one that waits is refused, in the same
 * lock that finds the queue empty, so no caller waits for a task that nothing
 * runs (#7995). */
void obs_close_graphics_tasks(void)
{
	struct obs_core_video *video = &obs->video;
	bool closed;

	do {
		obs_run_remaining_graphics_tasks();
		pthread_mutex_lock(&video->task_mutex);
		closed = video->tasks.size == 0;
		video->tasks_closed = closed;
		pthread_mutex_unlock(&video->task_mutex);
	} while (!closed);
}

void *obs_graphics_thread(void *param)
{
	obs_host_graphics_thread_begin();

	is_graphics_thread = true;

	const uint64_t interval = obs->video.video_frame_interval_ns;

	obs_video_stats_set_frame_time(&obs->video.stats, os_gettime_ns());

	os_set_thread_name("libobs: graphics thread");

	const char *video_thread_name = profile_store_name(
		obs_get_profiler_name_store(), "obs_graphics_thread(%g" NBSP "ms)", (double)interval / 1000000.);
	profile_register_root(video_thread_name, interval);

	srand((unsigned int)time(NULL));

	struct obs_graphics_context context;
	context.interval = interval;
	context.frame_time_total_ns = 0;
	context.fps_total_ns = 0;
	context.fps_total_frames = 0;
	context.last_time = 0;
	context.video_thread_name = video_thread_name;
	context.saw_display = false;

	while (obs_host_graphics_thread_loop(&context))
		;

	obs_host_graphics_thread_end();

	UNUSED_PARAMETER(param);
	return NULL;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef NBSP
