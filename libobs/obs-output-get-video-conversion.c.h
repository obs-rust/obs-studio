#include "libobs/build/libobs.pch.h"

const struct video_scale_info *obs_output_get_video_conversion(struct obs_output *output)
{
	if (log_flag_encoded(output, __func__, true) || !log_flag_video(output, __func__))
		return NULL;

	struct obs_output_conversion_sizes sizes = {
		.set = output->video_conversion_set,
		.set_width = output->video_conversion.width,
		.set_height = output->video_conversion.height,
		.scaled_width = output->scaled_width,
		.scaled_height = output->scaled_height,
		.video_width = video_output_get_width(output->video),
		.video_height = video_output_get_height(output->video),
	};
	struct obs_output_conversion_choice plan = obs_output_conversion_plan(&sizes);

	if (plan.kind == OBS_OUTPUT_CONVERSION_SET) {
		output->video_conversion.width = plan.width;
		output->video_conversion.height = plan.height;
		return &output->video_conversion;

	} else if (plan.kind == OBS_OUTPUT_CONVERSION_SCALED) {
		const struct video_output_info *info = video_output_get_info(output->video);

		/* A scaled size but no video (obs_output_set_media() with NULL
		 * video): nothing to convert from. */
		if (!info)
			return NULL;

		output->video_conversion.format = info->format;
		output->video_conversion.colorspace = VIDEO_CS_DEFAULT;
		output->video_conversion.range = VIDEO_RANGE_DEFAULT;
		output->video_conversion.width = plan.width;
		output->video_conversion.height = plan.height;
		return &output->video_conversion;
	}

	return NULL;
}
