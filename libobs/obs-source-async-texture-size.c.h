#include "libobs/build/libobs.pch.h"

/* set_async_texture_size() (declared in obs-internal.h without EXPORT;
 * async_tick(), the deinterlace path, obs_source_set_video_frame_internal()
 * and obs_source_show_preloaded_video() run it to decide whether an async
 * frame needs new textures, and rebuild them) and its step
 * init_gpu_conversion(), with get_convert_type() and enum convert_type
 * (nothing else in obs-source.c.h uses them), moved verbatim out of
 * obs-source.c.h (#5951). The upload decisions are in
 * obs-source-async-upload.c and the conversion plan in
 * obs-source-conversion-plan.c; this keeps the source's fields and the
 * graphics calls.
 *
 * deinterlacing_enabled() is obs-source.c.h's, which comes later in the
 * group: a file-local copy under the original name, scoped to this file. */

static inline bool async_texture_size_deinterlacing_enabled(const struct obs_source *source)
{
	return os_atomic_load_long(&source->deinterlace_mode) != OBS_DEINTERLACE_MODE_DISABLE;
}
#define deinterlacing_enabled async_texture_size_deinterlacing_enabled

/* The conversion plan is obs-source-conversion-plan.c's: it gets the frame's
 * format, range, transfer and size, and the stores into the source happen
 * here. */
_Static_assert(sizeof(enum video_format) == sizeof(int), "enum video_format is passed as int");
_Static_assert(sizeof(enum gs_color_format) == sizeof(int), "enum gs_color_format is passed as int");
_Static_assert(OBS_SOURCE_CONVERSION_PLAN_PLANES <= MAX_AV_PLANES, "the plan's planes fit the source's");

enum convert_type {
	CONVERT_NONE = OBS_SOURCE_CONVERT_NONE,
	CONVERT_NV12 = OBS_SOURCE_CONVERT_NV12,
	CONVERT_420 = OBS_SOURCE_CONVERT_420,
	CONVERT_420_PQ = OBS_SOURCE_CONVERT_420_PQ,
	CONVERT_420_A = OBS_SOURCE_CONVERT_420_A,
	CONVERT_422 = OBS_SOURCE_CONVERT_422,
	CONVERT_422P10LE = OBS_SOURCE_CONVERT_422P10LE,
	CONVERT_422_A = OBS_SOURCE_CONVERT_422_A,
	CONVERT_422_PACK = OBS_SOURCE_CONVERT_422_PACK,
	CONVERT_444 = OBS_SOURCE_CONVERT_444,
	CONVERT_444P12LE = OBS_SOURCE_CONVERT_444P12LE,
	CONVERT_444_A = OBS_SOURCE_CONVERT_444_A,
	CONVERT_444P12LE_A = OBS_SOURCE_CONVERT_444P12LE_A,
	CONVERT_444_A_PACK = OBS_SOURCE_CONVERT_444_A_PACK,
	CONVERT_800 = OBS_SOURCE_CONVERT_800,
	CONVERT_RGB_LIMITED = OBS_SOURCE_CONVERT_RGB_LIMITED,
	CONVERT_BGR3 = OBS_SOURCE_CONVERT_BGR3,
	CONVERT_I010 = OBS_SOURCE_CONVERT_I010,
	CONVERT_P010 = OBS_SOURCE_CONVERT_P010,
	CONVERT_V210 = OBS_SOURCE_CONVERT_V210,
	CONVERT_R10L = OBS_SOURCE_CONVERT_R10L,
};

static inline enum convert_type get_convert_type(enum video_format format, bool full_range, uint8_t trc)
{
	struct obs_source_conversion_plan plan;
	obs_source_conversion_plan_fill((int)format, full_range, trc, 0, 0, &plan);
	return (enum convert_type)plan.convert_type;
}

static inline bool init_gpu_conversion(struct obs_source *source, const struct obs_source_frame *frame)
{
	struct obs_source_conversion_plan plan;
	obs_source_conversion_plan_fill((int)frame->format, frame->full_range, frame->trc, frame->width, frame->height,
					&plan);

	if (plan.convert_type == CONVERT_NONE) {
		assert(false && "No conversion requested");
		return false;
	}

	for (int c = 0; c < plan.channel_count; c++)
		source->async_convert_width[c] = plan.width[c];
	for (int c = 0; c < plan.channel_count; c++)
		source->async_convert_height[c] = plan.height[c];
	for (int c = 0; c < plan.channel_count; c++)
		source->async_texture_formats[c] = (enum gs_color_format)plan.format[c];
	source->async_channel_count = plan.channel_count;
	return true;
}

/* The upload decisions and shader parameter values are
 * obs-source-async-upload.c's: the fields, the levels and every gs_* call
 * stay here, read and made where they were. */
bool set_async_texture_size(struct obs_source *source, const struct obs_source_frame *frame)
{
	enum convert_type cur = get_convert_type(frame->format, frame->full_range, frame->trc);

	const struct obs_source_async_upload_format cur_format = {
		.width = source->async_width,
		.height = source->async_height,
		.format = (int)source->async_format,
		.full_range = source->async_full_range,
		.trc = source->async_trc,
	};
	const struct obs_source_async_upload_format frame_format = {
		.width = frame->width,
		.height = frame->height,
		.format = (int)frame->format,
		.full_range = frame->full_range,
		.trc = frame->trc,
	};
	if (!obs_source_async_upload_texture_changed(cur_format, frame_format))
		return true;

	source->async_width = frame->width;
	source->async_height = frame->height;
	source->async_format = frame->format;
	source->async_full_range = frame->full_range;
	source->async_trc = frame->trc;

	gs_enter_context(obs->video.graphics);

	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		gs_texture_destroy(source->async_textures[c]);
		source->async_textures[c] = NULL;
		gs_texture_destroy(source->async_prev_textures[c]);
		source->async_prev_textures[c] = NULL;
	}

	gs_texrender_destroy(source->async_texrender);
	gs_texrender_destroy(source->async_prev_texrender);
	source->async_texrender = NULL;
	source->async_prev_texrender = NULL;

	const enum gs_color_format format = convert_video_format(frame->format, frame->trc);
	const bool async_gpu_conversion = obs_source_async_upload_tries_gpu((int)cur) &&
					  init_gpu_conversion(source, frame);
	source->async_gpu_conversion = async_gpu_conversion;
	if (async_gpu_conversion) {
		source->async_texrender = gs_texrender_create(format, GS_ZS_NONE);

		for (int c = 0; c < source->async_channel_count; ++c)
			source->async_textures[c] =
				gs_texture_create(source->async_convert_width[c], source->async_convert_height[c],
						  source->async_texture_formats[c], 1, NULL, GS_DYNAMIC);
	} else {
		source->async_textures[0] = gs_texture_create(frame->width, frame->height, format, 1, NULL, GS_DYNAMIC);
	}

	if (deinterlacing_enabled(source))
		set_deinterlace_texture_size(source);

	gs_leave_context();

	return source->async_textures[0] != NULL;
}

#undef deinterlacing_enabled
