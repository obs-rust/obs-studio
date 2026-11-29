#include "libobs/build/libobs.pch.h"

/* update_async_textures() and update_async_texture() (declared in
 * obs-internal.h without EXPORT; obs_source_update_async_video(), the
 * deinterlace update, obs_source_set_video_frame_internal() and
 * obs_source_show_preloaded_video() run them to upload an async frame into
 * the source's textures) and their steps update_async_texrender(),
 * upload_raw_frame(), select_conversion_technique(), need_linear_output()
 * and set_eparam(), moved verbatim out of obs-source.c.h (#5948). The
 * upload decisions are in obs-source-async-upload.c and the conversion plan
 * in obs-source-conversion-plan.c; this keeps the source's fields, the
 * frame's planes and colour data, and the graphics calls.
 *
 * get_convert_type() and enum convert_type are obs-source.c.h's, which
 * comes later in the group (set_async_texture_size() and
 * init_gpu_conversion() there still use them): a file-local copy of the
 * function, and the enum's tag and names spelled as the
 * obs-source-conversion-plan.h values they are equal to, so the moved
 * bodies stay as they were. */

static inline enum obs_source_convert_type async_textures_get_convert_type(enum video_format format, bool full_range,
									   uint8_t trc)
{
	struct obs_source_conversion_plan plan;
	obs_source_conversion_plan_fill((int)format, full_range, trc, 0, 0, &plan);
	return (enum obs_source_convert_type)plan.convert_type;
}

#define get_convert_type async_textures_get_convert_type
#define convert_type obs_source_convert_type
#define CONVERT_NONE OBS_SOURCE_CONVERT_NONE
#define CONVERT_NV12 OBS_SOURCE_CONVERT_NV12
#define CONVERT_420 OBS_SOURCE_CONVERT_420
#define CONVERT_420_PQ OBS_SOURCE_CONVERT_420_PQ
#define CONVERT_420_A OBS_SOURCE_CONVERT_420_A
#define CONVERT_422 OBS_SOURCE_CONVERT_422
#define CONVERT_422P10LE OBS_SOURCE_CONVERT_422P10LE
#define CONVERT_422_A OBS_SOURCE_CONVERT_422_A
#define CONVERT_422_PACK OBS_SOURCE_CONVERT_422_PACK
#define CONVERT_444 OBS_SOURCE_CONVERT_444
#define CONVERT_444P12LE OBS_SOURCE_CONVERT_444P12LE
#define CONVERT_444_A OBS_SOURCE_CONVERT_444_A
#define CONVERT_444P12LE_A OBS_SOURCE_CONVERT_444P12LE_A
#define CONVERT_444_A_PACK OBS_SOURCE_CONVERT_444_A_PACK
#define CONVERT_800 OBS_SOURCE_CONVERT_800
#define CONVERT_RGB_LIMITED OBS_SOURCE_CONVERT_RGB_LIMITED
#define CONVERT_BGR3 OBS_SOURCE_CONVERT_BGR3
#define CONVERT_I010 OBS_SOURCE_CONVERT_I010
#define CONVERT_P010 OBS_SOURCE_CONVERT_P010
#define CONVERT_V210 OBS_SOURCE_CONVERT_V210
#define CONVERT_R10L OBS_SOURCE_CONVERT_R10L

static void upload_raw_frame(gs_texture_t *tex[MAX_AV_PLANES], const struct obs_source_frame *frame)
{
	switch (get_convert_type(frame->format, frame->full_range, frame->trc)) {
	case CONVERT_422_PACK:
	case CONVERT_800:
	case CONVERT_RGB_LIMITED:
	case CONVERT_BGR3:
	case CONVERT_420:
	case CONVERT_420_PQ:
	case CONVERT_422:
	case CONVERT_422P10LE:
	case CONVERT_NV12:
	case CONVERT_444:
	case CONVERT_444P12LE:
	case CONVERT_420_A:
	case CONVERT_422_A:
	case CONVERT_444_A:
	case CONVERT_444P12LE_A:
	case CONVERT_444_A_PACK:
	case CONVERT_I010:
	case CONVERT_P010:
	case CONVERT_V210:
	case CONVERT_R10L:
		for (size_t c = 0; c < MAX_AV_PLANES; c++) {
			if (tex[c])
				gs_texture_set_image(tex[c], frame->data[c], frame->linesize[c], false);
		}
		break;

	case CONVERT_NONE:
		assert(false && "No conversion requested");
		break;
	}
}

static const char *select_conversion_technique(enum video_format format, bool full_range, uint8_t trc)
{
	struct obs_source_conversion_plan plan;
	obs_source_conversion_plan_fill((int)format, full_range, trc, 0, 0, &plan);

	switch (format) {
	case VIDEO_FORMAT_BGRA:
	case VIDEO_FORMAT_BGRX:
	case VIDEO_FORMAT_RGBA:
	case VIDEO_FORMAT_NONE:
		if (full_range)
			assert(false && "No conversion requested");
		break;
	default:
		break;
	}
	return plan.technique;
}

static bool need_linear_output(enum video_format format)
{
	struct obs_source_conversion_plan plan;
	obs_source_conversion_plan_fill((int)format, false, 0, 0, 0, &plan);
	return plan.linear;
}

static inline void set_eparam(gs_effect_t *effect, const char *name, float val)
{
	gs_eparam_t *param = gs_effect_get_param_by_name(effect, name);
	gs_effect_set_float(param, val);
}

static bool update_async_texrender(struct obs_source *source, const struct obs_source_frame *frame,
				   gs_texture_t *tex[MAX_AV_PLANES], gs_texrender_t *texrender)
{
	GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_CONVERT_FORMAT, "Convert Format");

	gs_texrender_reset(texrender);

	upload_raw_frame(tex, frame);

	uint32_t cx = source->async_width;
	uint32_t cy = source->async_height;

	const char *tech_name = select_conversion_technique(frame->format, frame->full_range, frame->trc);
	gs_effect_t *conv = obs->video.conversion_effect;
	gs_technique_t *tech = gs_effect_get_technique(conv, tech_name);
	const bool linear = need_linear_output(frame->format);

	const bool success = gs_texrender_begin(texrender, cx, cy);

	if (success) {
		const bool previous = gs_framebuffer_srgb_enabled();
		gs_enable_framebuffer_srgb(linear);

		gs_enable_blending(false);

		gs_technique_begin(tech);
		gs_technique_begin_pass(tech, 0);

		if (tex[0])
			gs_effect_set_texture(gs_effect_get_param_by_name(conv, "image"), tex[0]);
		if (tex[1])
			gs_effect_set_texture(gs_effect_get_param_by_name(conv, "image1"), tex[1]);
		if (tex[2])
			gs_effect_set_texture(gs_effect_get_param_by_name(conv, "image2"), tex[2]);
		if (tex[3])
			gs_effect_set_texture(gs_effect_get_param_by_name(conv, "image3"), tex[3]);
		const struct obs_source_async_upload_size size = obs_source_async_upload_size_uniforms(cx, cy);
		set_eparam(conv, "width", size.width);
		set_eparam(conv, "height", size.height);
		set_eparam(conv, "width_d2", size.width_d2);
		set_eparam(conv, "height_d2", size.height_d2);
		set_eparam(conv, "width_x2_i", size.width_x2_i);
		set_eparam(conv, "height_x2_i", size.height_x2_i);

		/* BT.2408 says higher than 1000 isn't comfortable */
		const float hlg_peak_level = obs_source_async_upload_hlg_peak(obs->video.hdr_nominal_peak_level);

		const float maximum_nits = obs_source_async_upload_maximum_nits(frame->trc, hlg_peak_level);
		set_eparam(conv, "maximum_over_sdr_white_nits",
			   obs_source_async_upload_over_sdr_white(maximum_nits, obs_get_video_sdr_white_level()));
		const float hlg_exponent = 0.2f + (0.42f * log10f(hlg_peak_level / 1000.f));
		set_eparam(conv, "hlg_exponent", hlg_exponent);
		set_eparam(conv, "hdr_lw", obs_source_async_upload_hdr_lw(frame->max_luminance));
		set_eparam(conv, "hdr_lmax", obs_get_video_hdr_nominal_peak_level());

		struct vec4 vec0, vec1, vec2;
		vec4_set(&vec0, frame->color_matrix[0], frame->color_matrix[1], frame->color_matrix[2],
			 frame->color_matrix[3]);
		vec4_set(&vec1, frame->color_matrix[4], frame->color_matrix[5], frame->color_matrix[6],
			 frame->color_matrix[7]);
		vec4_set(&vec2, frame->color_matrix[8], frame->color_matrix[9], frame->color_matrix[10],
			 frame->color_matrix[11]);
		gs_effect_set_vec4(gs_effect_get_param_by_name(conv, "color_vec0"), &vec0);
		gs_effect_set_vec4(gs_effect_get_param_by_name(conv, "color_vec1"), &vec1);
		gs_effect_set_vec4(gs_effect_get_param_by_name(conv, "color_vec2"), &vec2);
		if (obs_source_async_upload_sets_range(frame->full_range)) {
			gs_eparam_t *min_param = gs_effect_get_param_by_name(conv, "color_range_min");
			gs_effect_set_val(min_param, frame->color_range_min, sizeof(float) * 3);
			gs_eparam_t *max_param = gs_effect_get_param_by_name(conv, "color_range_max");
			gs_effect_set_val(max_param, frame->color_range_max, sizeof(float) * 3);
		}

		gs_draw(GS_TRIS, 0, 3);

		gs_technique_end_pass(tech);
		gs_technique_end(tech);

		gs_enable_blending(true);

		gs_enable_framebuffer_srgb(previous);

		gs_texrender_end(texrender);
	}

	GS_DEBUG_MARKER_END();
	return success;
}

bool update_async_texture(struct obs_source *source, const struct obs_source_frame *frame, gs_texture_t *tex,
			  gs_texrender_t *texrender)
{
	gs_texture_t *tex3[MAX_AV_PLANES] = {tex, NULL, NULL, NULL, NULL, NULL, NULL, NULL};
	return update_async_textures(source, frame, tex3, texrender);
}

bool update_async_textures(struct obs_source *source, const struct obs_source_frame *frame,
			   gs_texture_t *tex[MAX_AV_PLANES], gs_texrender_t *texrender)
{
	enum convert_type type;

	source->async_flip = frame->flip;
	source->async_linear_alpha = obs_source_async_upload_linear_alpha(frame->flags);

	if (obs_source_async_upload_uses_texrender(source->async_gpu_conversion, texrender != NULL))
		return update_async_texrender(source, frame, tex, texrender);

	type = get_convert_type(frame->format, frame->full_range, frame->trc);
	if (obs_source_async_upload_plain((int)type)) {
		gs_texture_set_image(tex[0], frame->data[0], frame->linesize[0], false);
		return true;
	}

	return false;
}

#undef CONVERT_R10L
#undef CONVERT_V210
#undef CONVERT_P010
#undef CONVERT_I010
#undef CONVERT_BGR3
#undef CONVERT_RGB_LIMITED
#undef CONVERT_800
#undef CONVERT_444_A_PACK
#undef CONVERT_444P12LE_A
#undef CONVERT_444_A
#undef CONVERT_444P12LE
#undef CONVERT_444
#undef CONVERT_422_PACK
#undef CONVERT_422_A
#undef CONVERT_422P10LE
#undef CONVERT_422
#undef CONVERT_420_A
#undef CONVERT_420_PQ
#undef CONVERT_420
#undef CONVERT_NV12
#undef CONVERT_NONE
#undef convert_type
#undef get_convert_type
