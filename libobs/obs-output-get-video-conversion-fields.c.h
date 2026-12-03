#include "libobs/build/libobs.pch.h"

/* Private output layout for obs_output_get_video_conversion()
 * (obs-output::video_conversion): the flag reads and their warnings, the
 * stored and scaled sizes, the video and its info, and every write to
 * video_conversion stay in C. Rust decides and orders them, and takes the
 * field's own address for the answer. */

/* Defined later by obs-output.c.h in the core-output unity group; the
 * isolated C reference and oracle supply their own copies. */
static inline bool log_flag_encoded(const struct obs_output *output, const char *func_name, bool inverse_log);
static inline bool log_flag_video(const struct obs_output *output, const char *func_name);

bool obs_output_get_video_conversion_log_encoded(const obs_output_t *output, const char *func_name);
bool obs_output_get_video_conversion_log_encoded(const obs_output_t *output, const char *func_name)
{
	return log_flag_encoded(output, func_name, true);
}

bool obs_output_get_video_conversion_log_video(const obs_output_t *output, const char *func_name);
bool obs_output_get_video_conversion_log_video(const obs_output_t *output, const char *func_name)
{
	return log_flag_video(output, func_name);
}

bool obs_output_get_video_conversion_set(const obs_output_t *output);
bool obs_output_get_video_conversion_set(const obs_output_t *output)
{
	return output->video_conversion_set;
}

uint32_t obs_output_get_video_conversion_width(const obs_output_t *output);
uint32_t obs_output_get_video_conversion_width(const obs_output_t *output)
{
	return output->video_conversion.width;
}

uint32_t obs_output_get_video_conversion_height(const obs_output_t *output);
uint32_t obs_output_get_video_conversion_height(const obs_output_t *output)
{
	return output->video_conversion.height;
}

uint32_t obs_output_get_video_conversion_scaled_width(const obs_output_t *output);
uint32_t obs_output_get_video_conversion_scaled_width(const obs_output_t *output)
{
	return output->scaled_width;
}

uint32_t obs_output_get_video_conversion_scaled_height(const obs_output_t *output);
uint32_t obs_output_get_video_conversion_scaled_height(const obs_output_t *output)
{
	return output->scaled_height;
}

video_t *obs_output_get_video_conversion_video(const obs_output_t *output);
video_t *obs_output_get_video_conversion_video(const obs_output_t *output)
{
	return output->video;
}

void obs_output_get_video_conversion_write_set(obs_output_t *output, uint32_t width, uint32_t height);
void obs_output_get_video_conversion_write_set(obs_output_t *output, uint32_t width, uint32_t height)
{
	output->video_conversion.width = width;
	output->video_conversion.height = height;
}

void obs_output_get_video_conversion_write_scaled(obs_output_t *output, int format, int colorspace, int range,
						  uint32_t width, uint32_t height);
void obs_output_get_video_conversion_write_scaled(obs_output_t *output, int format, int colorspace, int range,
						  uint32_t width, uint32_t height)
{
	output->video_conversion.format = (enum video_format)format;
	output->video_conversion.colorspace = (enum video_colorspace)colorspace;
	output->video_conversion.range = (enum video_range_type)range;
	output->video_conversion.width = width;
	output->video_conversion.height = height;
}

struct video_scale_info *obs_output_get_video_conversion_address(obs_output_t *output);
struct video_scale_info *obs_output_get_video_conversion_address(obs_output_t *output)
{
	return &output->video_conversion;
}
