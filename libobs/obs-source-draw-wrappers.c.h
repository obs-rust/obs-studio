#include "libobs/build/libobs.pch.h"

/* C reference of the Rust exports the skip routes draw through (#5605):
 * obs_source_skip_video_filter.c.h declares them, its fields adapters call
 * them, and in the hybrid libobs the obs-source crate's #[no_mangle]
 * functions are the one definition. Declared without EXPORT, so they stay
 * hidden (libobs/cmake/rust-hidden.d). */

void obs_source_video_render_main_render(obs_source_t *source);
void obs_source_render_async_video(obs_source_t *source);

void obs_source_skip_video_filter_main_render(obs_source_t *source);
void obs_source_skip_video_filter_main_render(obs_source_t *source)
{
	obs_source_video_render_main_render(source);
}

void obs_source_skip_video_filter_async_video(obs_source_t *source);
void obs_source_skip_video_filter_async_video(obs_source_t *source)
{
	obs_source_render_async_video(source);
}
