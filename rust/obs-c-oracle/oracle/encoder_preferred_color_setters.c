/* Original extracted C setters and real private-layout adapter. No exclusions. */
#include <stddef.h>
#include <string.h>
#define obs_encoder_set_preferred_color_space oracle_obs_encoder_set_preferred_color_space
#define obs_encoder_set_preferred_range oracle_obs_encoder_set_preferred_range
#include "obs-encoder-preferred-color-setters.c.h"
#undef obs_encoder_set_preferred_range
#undef obs_encoder_set_preferred_color_space

extern void obs_encoder_set_preferred_color_space(obs_encoder_t *encoder, enum video_colorspace space);
extern void obs_encoder_set_preferred_range(obs_encoder_t *encoder, enum video_range_type range);

bool oracle_encoder_preferred_color_setters_check(int kind, uint32_t space, uint32_t range, const uint32_t *values,
						  const bool *range_writes, size_t count);
bool oracle_encoder_preferred_color_setters_check(int kind, uint32_t space, uint32_t range, const uint32_t *values,
						  const bool *range_writes, size_t count)
{
	struct obs_encoder original = {0}, replacement, expected;
	original.info.type = (enum obs_encoder_type)kind;
	original.orig_info.type = kind == OBS_ENCODER_VIDEO ? OBS_ENCODER_AUDIO : OBS_ENCODER_VIDEO;
	original.preferred_format = VIDEO_FORMAT_NV12;
	original.preferred_space = (enum video_colorspace)space;
	original.preferred_range = (enum video_range_type)range;
	memcpy(&replacement, &original, sizeof(original));
	memcpy(&expected, &original, sizeof(original));
	for (size_t i = 0; i < count; i++) {
		if (kind == OBS_ENCODER_VIDEO) {
			if (range_writes[i])
				expected.preferred_range = (enum video_range_type)values[i];
			else
				expected.preferred_space = (enum video_colorspace)values[i];
		}
		for (size_t repeat = 0; repeat < 2; repeat++) {
			if (range_writes[i]) {
				oracle_obs_encoder_set_preferred_range(&original, (enum video_range_type)values[i]);
				obs_encoder_set_preferred_range(&replacement, (enum video_range_type)values[i]);
			} else {
				oracle_obs_encoder_set_preferred_color_space(&original,
									     (enum video_colorspace)values[i]);
				obs_encoder_set_preferred_color_space(&replacement, (enum video_colorspace)values[i]);
			}
			if (memcmp(&original, &replacement, sizeof(original)) != 0 ||
			    memcmp(&replacement, &expected, sizeof(expected)) != 0)
				return false;
		}
	}
	return true;
}
