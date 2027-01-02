/* The original version checks, crop, rotation and flip, colour mapping and
 * size getters of plugins/linux-pipewire/pipewire.c.h
 * (legacy/linux-pipewire-video-view.h), run on a stream a test describes.
 *
 * This is built where PipeWire's headers are not installed, so it declares
 * the struct fields and enums they read. They are PipeWire's ABI and do not
 * change. The matrix calls are stand-ins that record what a draw would do. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include "obs.h"

/* spa/buffer/meta.h */
enum spa_meta_videotransform_value {
	SPA_META_TRANSFORMATION_None = 0,
	SPA_META_TRANSFORMATION_90,
	SPA_META_TRANSFORMATION_180,
	SPA_META_TRANSFORMATION_270,
	SPA_META_TRANSFORMATION_Flipped,
	SPA_META_TRANSFORMATION_Flipped90,
	SPA_META_TRANSFORMATION_Flipped180,
	SPA_META_TRANSFORMATION_Flipped270,
};

/* spa/param/video/color.h */
enum spa_video_color_range {
	SPA_VIDEO_COLOR_RANGE_UNKNOWN = 0,
	SPA_VIDEO_COLOR_RANGE_0_255,
	SPA_VIDEO_COLOR_RANGE_16_235,
};

enum spa_video_color_matrix {
	SPA_VIDEO_COLOR_MATRIX_UNKNOWN = 0,
	SPA_VIDEO_COLOR_MATRIX_RGB,
	SPA_VIDEO_COLOR_MATRIX_FCC,
	SPA_VIDEO_COLOR_MATRIX_BT709,
	SPA_VIDEO_COLOR_MATRIX_BT601,
	SPA_VIDEO_COLOR_MATRIX_SMPTE240M,
	SPA_VIDEO_COLOR_MATRIX_BT2020,
};

/* The fields of pipewire.c.h's structs that the original reads. */
struct obs_pw_version {
	int major;
	int minor;
	int micro;
};

struct obs_pw_crop {
	bool valid;
	int x, y;
	uint32_t width, height;
};

typedef struct {
	bool negotiated;
	enum spa_meta_videotransform_value transform;
	struct obs_pw_crop crop;
	struct {
		struct {
			struct {
				struct {
					uint32_t width, height;
				} size;
			} raw;
		} info;
	} format;
} obs_pipewire_stream;

/* What a draw would do to the matrix. */
struct oracle_pw_rotation {
	bool pushed;
	float angle;
	float offset_x;
	float offset_y;
};

static struct oracle_pw_rotation *oracle_pw_rot;

static void oracle_pw_matrix_push(void)
{
	oracle_pw_rot->pushed = true;
}

static void oracle_pw_matrix_rotaa4f(float x, float y, float z, float angle)
{
	(void)x;
	(void)y;
	(void)z;
	oracle_pw_rot->angle = angle;
}

static void oracle_pw_matrix_translate3f(float x, float y, float z)
{
	(void)z;
	oracle_pw_rot->offset_x = x;
	oracle_pw_rot->offset_y = y;
}

#define gs_matrix_push oracle_pw_matrix_push
#define gs_matrix_rotaa4f oracle_pw_matrix_rotaa4f
#define gs_matrix_translate3f oracle_pw_matrix_translate3f
/* The angle is recorded in degrees. */
#undef RAD
#define RAD(val) (val)
#define obs_pipewire_stream_get_width oracle_pw_legacy_get_width
#define obs_pipewire_stream_get_height oracle_pw_legacy_get_height

uint32_t obs_pipewire_stream_get_width(obs_pipewire_stream *obs_pw_stream);
uint32_t obs_pipewire_stream_get_height(obs_pipewire_stream *obs_pw_stream);
#include "../legacy/linux-pipewire-video-view.h"

/* A stream as pipewire-helpers.h's struct obs_pipewire_video_view describes
 * it. */
struct oracle_pw_view {
	uint32_t width;
	uint32_t height;
	uint32_t transform;
	bool crop_valid;
	int32_t crop_x;
	int32_t crop_y;
	uint32_t crop_width;
	uint32_t crop_height;
};

struct oracle_pw_view_out {
	bool has_crop;
	uint32_t width;
	uint32_t height;
	int flip;
	bool rotated;
	struct oracle_pw_rotation rotation;
};

void oracle_pipewire_video_view(const struct oracle_pw_view *in, struct oracle_pw_view_out *out);
void oracle_pipewire_video_view(const struct oracle_pw_view *in, struct oracle_pw_view_out *out)
{
	obs_pipewire_stream stream = {0};

	stream.negotiated = true;
	stream.transform = (enum spa_meta_videotransform_value)in->transform;
	stream.crop.valid = in->crop_valid;
	stream.crop.x = in->crop_x;
	stream.crop.y = in->crop_y;
	stream.crop.width = in->crop_width;
	stream.crop.height = in->crop_height;
	stream.format.info.raw.size.width = in->width;
	stream.format.info.raw.size.height = in->height;

	*out = (struct oracle_pw_view_out){0};
	oracle_pw_rot = &out->rotation;
	out->has_crop = has_effective_crop(&stream);
	out->width = obs_pipewire_stream_get_width(&stream);
	out->height = obs_pipewire_stream_get_height(&stream);
	out->flip = get_buffer_flip(&stream);
	out->rotated = push_rotation(&stream);
	oracle_pw_rot = NULL;
}

int oracle_pipewire_video_colorspace(uint32_t matrix);
int oracle_pipewire_video_colorspace(uint32_t matrix)
{
	return (int)video_colorspace_from_spa_color_matrix((enum spa_video_color_matrix)matrix);
}

int oracle_pipewire_video_range(uint32_t range);
int oracle_pipewire_video_range(uint32_t range)
{
	return (int)video_color_range_from_spa_color_range((enum spa_video_color_range)range);
}

bool oracle_pipewire_version_parse(const char *text, struct obs_pw_version *version);
bool oracle_pipewire_version_parse(const char *text, struct obs_pw_version *version)
{
	return parse_pw_version(version, text);
}

bool oracle_pipewire_version_at_least(const struct obs_pw_version *version, int major, int minor, int micro);
bool oracle_pipewire_version_at_least(const struct obs_pw_version *version, int major, int minor, int micro)
{
	return check_pw_version(version, major, minor, micro);
}
