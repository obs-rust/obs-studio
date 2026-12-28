#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust set_async_texture_size() (declared in
 * obs-internal.h, no EXPORT; obs-source::ffi::source_async_texture_size,
 * #5951), each one access of obs-source-async-texture-size.c.h: the
 * frame's width, height, format, range and transfer, the source's
 * async_width, async_height, async_format, async_full_range and async_trc
 * and their stores, the graphics context (obs->video.graphics), the async
 * textures and previous textures, both texrenders, their destroys and
 * creates, convert_video_format(), async_convert_width,
 * async_convert_height, async_texture_formats and async_channel_count and
 * their stores, async_gpu_conversion, deinterlacing_enabled() and
 * set_deinterlace_texture_size(). The callers pass a live source and frame;
 * plane and channel are 0 to MAX_AV_PLANES - 1. */

/* The values the Rust core passes as numbers. */
_Static_assert(GS_ZS_NONE == 0, "GS_ZS_NONE");
_Static_assert(GS_DYNAMIC == 2, "GS_DYNAMIC");
_Static_assert(sizeof(enum video_format) == sizeof(int), "enum video_format is passed as int");
_Static_assert(sizeof(enum gs_color_format) == sizeof(int), "enum gs_color_format is passed as int");
_Static_assert(sizeof(enum gs_zstencil_format) == sizeof(int), "enum gs_zstencil_format is passed as int");
_Static_assert(MAX_AV_PLANES == 8, "the Rust core rebuilds eight slots");

uint32_t obs_source_async_texture_size_frame_width(const struct obs_source_frame *frame);
uint32_t obs_source_async_texture_size_frame_width(const struct obs_source_frame *frame)
{
	return frame->width;
}

uint32_t obs_source_async_texture_size_frame_height(const struct obs_source_frame *frame);
uint32_t obs_source_async_texture_size_frame_height(const struct obs_source_frame *frame)
{
	return frame->height;
}

int obs_source_async_texture_size_frame_format(const struct obs_source_frame *frame);
int obs_source_async_texture_size_frame_format(const struct obs_source_frame *frame)
{
	return (int)frame->format;
}

bool obs_source_async_texture_size_frame_full_range(const struct obs_source_frame *frame);
bool obs_source_async_texture_size_frame_full_range(const struct obs_source_frame *frame)
{
	return frame->full_range;
}

uint8_t obs_source_async_texture_size_frame_trc(const struct obs_source_frame *frame);
uint8_t obs_source_async_texture_size_frame_trc(const struct obs_source_frame *frame)
{
	return frame->trc;
}

uint32_t obs_source_async_texture_size_width(const obs_source_t *source);
uint32_t obs_source_async_texture_size_width(const obs_source_t *source)
{
	return source->async_width;
}

uint32_t obs_source_async_texture_size_height(const obs_source_t *source);
uint32_t obs_source_async_texture_size_height(const obs_source_t *source)
{
	return source->async_height;
}

int obs_source_async_texture_size_format(const obs_source_t *source);
int obs_source_async_texture_size_format(const obs_source_t *source)
{
	return (int)source->async_format;
}

bool obs_source_async_texture_size_full_range(const obs_source_t *source);
bool obs_source_async_texture_size_full_range(const obs_source_t *source)
{
	return source->async_full_range;
}

uint8_t obs_source_async_texture_size_trc(const obs_source_t *source);
uint8_t obs_source_async_texture_size_trc(const obs_source_t *source)
{
	return source->async_trc;
}

/* The addresses of async_width and async_height. obs_source_get_width()
 * and obs_source_get_height() read them on other threads while the graphics
 * thread stores a new frame size (#8140), so Rust stores and loads them
 * atomically at these addresses: util/threading.h has no 32-bit atomics. */
uint32_t *obs_source_async_texture_size_width_field(obs_source_t *source);
uint32_t *obs_source_async_texture_size_width_field(obs_source_t *source)
{
	return &source->async_width;
}

uint32_t *obs_source_async_texture_size_height_field(obs_source_t *source);
uint32_t *obs_source_async_texture_size_height_field(obs_source_t *source)
{
	return &source->async_height;
}

void obs_source_async_texture_size_set_format(obs_source_t *source, int format);
void obs_source_async_texture_size_set_format(obs_source_t *source, int format)
{
	source->async_format = (enum video_format)format;
}

void obs_source_async_texture_size_set_full_range(obs_source_t *source, bool full_range);
void obs_source_async_texture_size_set_full_range(obs_source_t *source, bool full_range)
{
	source->async_full_range = full_range;
}

void obs_source_async_texture_size_set_trc(obs_source_t *source, uint8_t trc);
void obs_source_async_texture_size_set_trc(obs_source_t *source, uint8_t trc)
{
	source->async_trc = trc;
}

void obs_source_async_texture_size_enter_context(void);
void obs_source_async_texture_size_enter_context(void)
{
	gs_enter_context(obs->video.graphics);
}

void obs_source_async_texture_size_leave_context(void);
void obs_source_async_texture_size_leave_context(void)
{
	gs_leave_context();
}

gs_texture_t *obs_source_async_texture_size_texture(const obs_source_t *source, size_t plane);
gs_texture_t *obs_source_async_texture_size_texture(const obs_source_t *source, size_t plane)
{
	return source->async_textures[plane];
}

void obs_source_async_texture_size_set_texture(obs_source_t *source, size_t plane, gs_texture_t *tex);
void obs_source_async_texture_size_set_texture(obs_source_t *source, size_t plane, gs_texture_t *tex)
{
	source->async_textures[plane] = tex;
}

gs_texture_t *obs_source_async_texture_size_prev_texture(const obs_source_t *source, size_t plane);
gs_texture_t *obs_source_async_texture_size_prev_texture(const obs_source_t *source, size_t plane)
{
	return source->async_prev_textures[plane];
}

void obs_source_async_texture_size_set_prev_texture(obs_source_t *source, size_t plane, gs_texture_t *tex);
void obs_source_async_texture_size_set_prev_texture(obs_source_t *source, size_t plane, gs_texture_t *tex)
{
	source->async_prev_textures[plane] = tex;
}

void obs_source_async_texture_size_texture_destroy(gs_texture_t *tex);
void obs_source_async_texture_size_texture_destroy(gs_texture_t *tex)
{
	gs_texture_destroy(tex);
}

gs_texrender_t *obs_source_async_texture_size_texrender(const obs_source_t *source);
gs_texrender_t *obs_source_async_texture_size_texrender(const obs_source_t *source)
{
	return source->async_texrender;
}

gs_texrender_t *obs_source_async_texture_size_prev_texrender(const obs_source_t *source);
gs_texrender_t *obs_source_async_texture_size_prev_texrender(const obs_source_t *source)
{
	return source->async_prev_texrender;
}

void obs_source_async_texture_size_set_texrender(obs_source_t *source, gs_texrender_t *texrender);
void obs_source_async_texture_size_set_texrender(obs_source_t *source, gs_texrender_t *texrender)
{
	source->async_texrender = texrender;
}

void obs_source_async_texture_size_set_prev_texrender(obs_source_t *source, gs_texrender_t *texrender);
void obs_source_async_texture_size_set_prev_texrender(obs_source_t *source, gs_texrender_t *texrender)
{
	source->async_prev_texrender = texrender;
}

void obs_source_async_texture_size_texrender_destroy(gs_texrender_t *texrender);
void obs_source_async_texture_size_texrender_destroy(gs_texrender_t *texrender)
{
	gs_texrender_destroy(texrender);
}

/* trc is a frame's uint8_t, as the C passed frame->trc. */
int obs_source_async_texture_size_convert_video_format(int format, uint8_t trc);
int obs_source_async_texture_size_convert_video_format(int format, uint8_t trc)
{
	return (int)convert_video_format((enum video_format)format, trc);
}

void obs_source_async_texture_size_set_convert_width(obs_source_t *source, size_t channel, uint32_t width);
void obs_source_async_texture_size_set_convert_width(obs_source_t *source, size_t channel, uint32_t width)
{
	source->async_convert_width[channel] = width;
}

void obs_source_async_texture_size_set_convert_height(obs_source_t *source, size_t channel, uint32_t height);
void obs_source_async_texture_size_set_convert_height(obs_source_t *source, size_t channel, uint32_t height)
{
	source->async_convert_height[channel] = height;
}

void obs_source_async_texture_size_set_texture_format(obs_source_t *source, size_t channel, int format);
void obs_source_async_texture_size_set_texture_format(obs_source_t *source, size_t channel, int format)
{
	source->async_texture_formats[channel] = (enum gs_color_format)format;
}

void obs_source_async_texture_size_set_channel_count(obs_source_t *source, int count);
void obs_source_async_texture_size_set_channel_count(obs_source_t *source, int count)
{
	source->async_channel_count = count;
}

int obs_source_async_texture_size_channel_count(const obs_source_t *source);
int obs_source_async_texture_size_channel_count(const obs_source_t *source)
{
	return source->async_channel_count;
}

uint32_t obs_source_async_texture_size_convert_width(const obs_source_t *source, size_t channel);
uint32_t obs_source_async_texture_size_convert_width(const obs_source_t *source, size_t channel)
{
	return source->async_convert_width[channel];
}

uint32_t obs_source_async_texture_size_convert_height(const obs_source_t *source, size_t channel);
uint32_t obs_source_async_texture_size_convert_height(const obs_source_t *source, size_t channel)
{
	return source->async_convert_height[channel];
}

int obs_source_async_texture_size_texture_format(const obs_source_t *source, size_t channel);
int obs_source_async_texture_size_texture_format(const obs_source_t *source, size_t channel)
{
	return (int)source->async_texture_formats[channel];
}

void obs_source_async_texture_size_set_gpu_conversion(obs_source_t *source, bool gpu_conversion);
void obs_source_async_texture_size_set_gpu_conversion(obs_source_t *source, bool gpu_conversion)
{
	source->async_gpu_conversion = gpu_conversion;
}

gs_texrender_t *obs_source_async_texture_size_texrender_create(int format, int zsformat);
gs_texrender_t *obs_source_async_texture_size_texrender_create(int format, int zsformat)
{
	return gs_texrender_create((enum gs_color_format)format, (enum gs_zstencil_format)zsformat);
}

gs_texture_t *obs_source_async_texture_size_texture_create(uint32_t width, uint32_t height, int format, uint32_t levels,
							   uint32_t flags);
gs_texture_t *obs_source_async_texture_size_texture_create(uint32_t width, uint32_t height, int format, uint32_t levels,
							   uint32_t flags)
{
	return gs_texture_create(width, height, (enum gs_color_format)format, levels, NULL, flags);
}

/* obs-source.c.h's deinterlacing_enabled(), which comes later in the group. */
bool obs_source_async_texture_size_deinterlacing_enabled(const obs_source_t *source);
bool obs_source_async_texture_size_deinterlacing_enabled(const obs_source_t *source)
{
	return os_atomic_load_long(&source->deinterlace_mode) != OBS_DEINTERLACE_MODE_DISABLE;
}

void obs_source_async_texture_size_deinterlace_texture_size(obs_source_t *source);
void obs_source_async_texture_size_deinterlace_texture_size(obs_source_t *source)
{
	set_deinterlace_texture_size(source);
}
