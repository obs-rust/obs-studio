#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust obs_source_video_render() (obs.h, EXPORT;
 * obs-source::ffi::source_video_render, #5962), each one access of
 * obs-source-video-render.c.h: the validity check, the reference,
 * info.type, info.output_flags, filter_parent, the skip, rendering_filter,
 * the deinterlace mode, the two async updates, context.data, enabled,
 * filters.num, info.video_render, filter_target, the five draws and the
 * debug marker. The filter and main draws are static in obs-source.c.h and
 * reached through its hidden wrappers; the async update and draw are
 * declared there, later in the group. Rust decides what runs, and in what
 * order. The caller passes a live source (the validity check takes NULL)
 * and runs in the graphics context the render holds. */

void obs_source_update_async_video(obs_source_t *source);
void obs_source_render_async_video(obs_source_t *source);
void obs_source_video_render_render_filters(obs_source_t *source);
void obs_source_video_render_main_render(obs_source_t *source);

/* obs-source::video_render::DEBUG_MARKERS mirrors it. */
_Static_assert(!GS_USE_DEBUG_MARKERS, "GS_USE_DEBUG_MARKERS is obs-source::video_render::DEBUG_MARKERS");
_Static_assert(sizeof(enum obs_source_type) == sizeof(int), "enum obs_source_type is passed as int");

bool obs_source_video_render_valid(const obs_source_t *source);
bool obs_source_video_render_valid(const obs_source_t *source)
{
	return obs_source_valid(source, "obs_source_video_render");
}

obs_source_t *obs_source_video_render_get_ref(obs_source_t *source);
obs_source_t *obs_source_video_render_get_ref(obs_source_t *source)
{
	return obs_source_get_ref(source);
}

void obs_source_video_render_release(obs_source_t *source);
void obs_source_video_render_release(obs_source_t *source)
{
	obs_source_release(source);
}

int obs_source_video_render_type(const obs_source_t *source);
int obs_source_video_render_type(const obs_source_t *source)
{
	return (int)source->info.type;
}

uint32_t obs_source_video_render_flags(const obs_source_t *source);
uint32_t obs_source_video_render_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

bool obs_source_video_render_has_filter_parent(const obs_source_t *source);
bool obs_source_video_render_has_filter_parent(const obs_source_t *source)
{
	return obs_filter_link_load(&source->filter_parent) != NULL;
}

void obs_source_video_render_skip(obs_source_t *source);
void obs_source_video_render_skip(obs_source_t *source)
{
	obs_source_skip_video_filter(source);
}

bool obs_source_video_render_rendering_filter(const obs_source_t *source);
bool obs_source_video_render_rendering_filter(const obs_source_t *source)
{
	return source->rendering_filter;
}

bool obs_source_video_render_deinterlacing(const obs_source_t *source);
bool obs_source_video_render_deinterlacing(const obs_source_t *source)
{
	return os_atomic_load_long(&source->deinterlace_mode) != OBS_DEINTERLACE_MODE_DISABLE;
}

void obs_source_video_render_deinterlace_update(obs_source_t *source);
void obs_source_video_render_deinterlace_update(obs_source_t *source)
{
	deinterlace_update_async_video(source);
}

void obs_source_video_render_update_async(obs_source_t *source);
void obs_source_video_render_update_async(obs_source_t *source)
{
	obs_source_update_async_video(source);
}

bool obs_source_video_render_has_data(const obs_source_t *source);
bool obs_source_video_render_has_data(const obs_source_t *source)
{
	return source->context.data != NULL;
}

bool obs_source_video_render_enabled(const obs_source_t *source);
bool obs_source_video_render_enabled(const obs_source_t *source)
{
	return source->enabled;
}

bool obs_source_video_render_has_filters(const obs_source_t *source);
bool obs_source_video_render_has_filters(const obs_source_t *source)
{
	return obs_source_has_filters(source);
}

bool obs_source_video_render_has_video_render(const obs_source_t *source);
bool obs_source_video_render_has_video_render(const obs_source_t *source)
{
	return source->info.video_render != NULL;
}

obs_source_t *obs_source_video_render_filter_target(const obs_source_t *source);
obs_source_t *obs_source_video_render_filter_target(const obs_source_t *source)
{
	return obs_filter_link_load(&source->filter_target);
}

obs_source_t *obs_source_video_render_filter_target_ref(obs_source_t *source);
obs_source_t *obs_source_video_render_filter_target_ref(obs_source_t *source)
{
	return obs_filter_get_target_ref(source);
}

void obs_source_video_render_draw_filters(obs_source_t *source);
void obs_source_video_render_draw_filters(obs_source_t *source)
{
	obs_source_video_render_render_filters(source);
}

void obs_source_video_render_draw_main(obs_source_t *source);
void obs_source_video_render_draw_main(obs_source_t *source)
{
	obs_source_video_render_main_render(source);
}

void obs_source_video_render_draw_deinterlace(obs_source_t *source);
void obs_source_video_render_draw_deinterlace(obs_source_t *source)
{
	deinterlace_render(source);
}

void obs_source_video_render_draw_async(obs_source_t *source);
void obs_source_video_render_draw_async(obs_source_t *source)
{
	obs_source_render_async_video(source);
}

void obs_source_video_render_marker_begin(const char *format, obs_source_t *source);
void obs_source_video_render_marker_begin(const char *format, obs_source_t *source)
{
	GS_DEBUG_MARKER_BEGIN_FORMAT(GS_DEBUG_COLOR_SOURCE, format, obs_source_get_name(source));
	UNUSED_PARAMETER(format);
	UNUSED_PARAMETER(source);
}

void obs_source_video_render_marker_end(void);
void obs_source_video_render_marker_end(void)
{
	GS_DEBUG_MARKER_END();
}
