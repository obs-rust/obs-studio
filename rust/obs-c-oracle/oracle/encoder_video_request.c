/* The production adapter of the Rust owner of the video that an encoder asks for
 * (libobs/obs-encoder-video-request-fields.c.h, #7706), compiled here once for
 * every test binary, and a test encoder that C fills and reads. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

/* The Rust owner reads the enums as 32-bit integers. */
_Static_assert(sizeof(enum obs_encoder_type) == 4, "obs_encoder_type");
_Static_assert(sizeof(enum obs_scale_type) == 4, "obs_scale_type");
_Static_assert(sizeof(enum video_format) == 4, "video_format");
_Static_assert(sizeof(enum video_colorspace) == 4, "video_colorspace");
_Static_assert(sizeof(enum video_range_type) == 4, "video_range_type");

struct oracle_video_request {
	int type;
	uint32_t scaled_width;
	uint32_t scaled_height;
	int gpu_scale_type;
	uint32_t format;
	uint32_t space;
	uint32_t range;
};

struct obs_encoder *oracle_encoder_video_request_new(const struct oracle_video_request *request);
void oracle_encoder_video_request_read(const struct obs_encoder *encoder, struct oracle_video_request *request);
void oracle_encoder_video_request_delete(struct obs_encoder *encoder);

struct obs_encoder *oracle_encoder_video_request_new(const struct oracle_video_request *request)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder)
		abort();
	encoder->info.type = (enum obs_encoder_type)request->type;
	encoder->scaled_width = request->scaled_width;
	encoder->scaled_height = request->scaled_height;
	encoder->gpu_scale_type = (enum obs_scale_type)request->gpu_scale_type;
	encoder->preferred_format = (enum video_format)request->format;
	encoder->preferred_space = (enum video_colorspace)request->space;
	encoder->preferred_range = (enum video_range_type)request->range;
	return encoder;
}

void oracle_encoder_video_request_read(const struct obs_encoder *encoder, struct oracle_video_request *request)
{
	request->type = (int)encoder->info.type;
	request->scaled_width = encoder->scaled_width;
	request->scaled_height = encoder->scaled_height;
	request->gpu_scale_type = (int)encoder->gpu_scale_type;
	request->format = (uint32_t)encoder->preferred_format;
	request->space = (uint32_t)encoder->preferred_space;
	request->range = (uint32_t)encoder->preferred_range;
}

void oracle_encoder_video_request_delete(struct obs_encoder *encoder)
{
	free(encoder);
}

#include "encoder_video_request_fields.inc"
