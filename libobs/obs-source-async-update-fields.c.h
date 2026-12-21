#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust obs_source_update_async_video() (declared in
 * obs-source.c.h, no EXPORT; obs-source::ffi::source_async_update, #5938),
 * each one access of obs-source-async-update.c.h: async_rendered, the calls
 * of obs_source_get_frame() and obs_source_release_frame(), the first
 * texture's format and size, its destroy and create, a frame's format and
 * timestamp, async_decoupled, async_unbuffered, audio_buf_mutex, the canvas
 * frame time, timing_adjust, timing_set, async_update_texture, the calls of
 * set_async_texture_size() and update_async_textures(), async_textures_stale
 * and async_last_rendered_ts.
 * The callers pass a live source and the frame obs_source_get_frame()
 * returned; the texture calls run in the graphics context the render holds. */

bool obs_source_async_update_rendered(const obs_source_t *source);
bool obs_source_async_update_rendered(const obs_source_t *source)
{
	return source->async_rendered;
}

void obs_source_async_update_set_rendered(obs_source_t *source, bool rendered);
void obs_source_async_update_set_rendered(obs_source_t *source, bool rendered)
{
	source->async_rendered = rendered;
}

int obs_source_async_update_texture_format(const obs_source_t *source);
int obs_source_async_update_texture_format(const obs_source_t *source)
{
	return (int)gs_texture_get_color_format(source->async_textures[0]);
}

uint32_t obs_source_async_update_texture_width(const obs_source_t *source);
uint32_t obs_source_async_update_texture_width(const obs_source_t *source)
{
	return gs_texture_get_width(source->async_textures[0]);
}

uint32_t obs_source_async_update_texture_height(const obs_source_t *source);
uint32_t obs_source_async_update_texture_height(const obs_source_t *source)
{
	return gs_texture_get_height(source->async_textures[0]);
}

void obs_source_async_update_destroy_texture(obs_source_t *source);
void obs_source_async_update_destroy_texture(obs_source_t *source)
{
	gs_texture_destroy(source->async_textures[0]);
}

void obs_source_async_update_create_texture(obs_source_t *source, uint32_t cx, uint32_t cy, int format);
void obs_source_async_update_create_texture(obs_source_t *source, uint32_t cx, uint32_t cy, int format)
{
	source->async_textures[0] = gs_texture_create(cx, cy, (enum gs_color_format)format, 1, NULL, GS_DYNAMIC);
}

int obs_source_async_update_frame_format(const struct obs_source_frame *frame);
int obs_source_async_update_frame_format(const struct obs_source_frame *frame)
{
	return (int)frame->format;
}

uint64_t obs_source_async_update_timestamp(const struct obs_source_frame *frame);
uint64_t obs_source_async_update_timestamp(const struct obs_source_frame *frame)
{
	return frame->timestamp;
}

bool obs_source_async_update_decoupled(const obs_source_t *source);
bool obs_source_async_update_decoupled(const obs_source_t *source)
{
	return source->async_decoupled;
}

bool obs_source_async_update_unbuffered(const obs_source_t *source);
bool obs_source_async_update_unbuffered(const obs_source_t *source)
{
	return source->async_unbuffered;
}

void obs_source_async_update_lock_audio(obs_source_t *source);
void obs_source_async_update_lock_audio(obs_source_t *source)
{
	pthread_mutex_lock(&source->audio_buf_mutex);
}

void obs_source_async_update_unlock_audio(obs_source_t *source);
void obs_source_async_update_unlock_audio(obs_source_t *source)
{
	pthread_mutex_unlock(&source->audio_buf_mutex);
}

uint64_t obs_source_async_update_frame_time(void);
uint64_t obs_source_async_update_frame_time(void)
{
	return obs_video_stats_frame_time(&obs->video.stats);
}

void obs_source_async_update_set_timing_adjust(obs_source_t *source, uint64_t adjust);
void obs_source_async_update_set_timing_adjust(obs_source_t *source, uint64_t adjust)
{
	source->timing_adjust = adjust;
}

void obs_source_async_update_set_timing_set(obs_source_t *source, bool set);
void obs_source_async_update_set_timing_set(obs_source_t *source, bool set)
{
	source->timing_set = set;
}

bool obs_source_async_update_update_texture(const obs_source_t *source);
bool obs_source_async_update_update_texture(const obs_source_t *source)
{
	return source->async_update_texture;
}

void obs_source_async_update_set_update_texture(obs_source_t *source, bool update);
void obs_source_async_update_set_update_texture(obs_source_t *source, bool update)
{
	source->async_update_texture = update;
}

bool obs_source_async_update_fit_textures(obs_source_t *source, const struct obs_source_frame *frame);
bool obs_source_async_update_fit_textures(obs_source_t *source, const struct obs_source_frame *frame)
{
	return set_async_texture_size(source, frame);
}

void obs_source_async_update_upload(obs_source_t *source, const struct obs_source_frame *frame);
void obs_source_async_update_upload(obs_source_t *source, const struct obs_source_frame *frame)
{
	update_async_textures(source, frame, source->async_textures, source->async_texrender);
}

void obs_source_async_update_set_stale(obs_source_t *source, bool stale);
void obs_source_async_update_set_stale(obs_source_t *source, bool stale)
{
	os_atomic_set_bool(&source->async_textures_stale, stale);
}

void obs_source_async_update_set_last_rendered_ts(obs_source_t *source, uint64_t ts);
void obs_source_async_update_set_last_rendered_ts(obs_source_t *source, uint64_t ts)
{
	source->async_last_rendered_ts = ts;
}

struct obs_source_frame *obs_source_async_update_get_frame(obs_source_t *source);
struct obs_source_frame *obs_source_async_update_get_frame(obs_source_t *source)
{
	return obs_source_get_frame(source);
}

void obs_source_async_update_release_frame(obs_source_t *source, struct obs_source_frame *frame);
void obs_source_async_update_release_frame(obs_source_t *source, struct obs_source_frame *frame)
{
	obs_source_release_frame(source, frame);
}
