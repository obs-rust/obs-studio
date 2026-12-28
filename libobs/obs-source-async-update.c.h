#include "libobs/build/libobs.pch.h"

/* obs_source_update_async_video() (no EXPORT; source_render_video() runs it
 * once per render for an async source before it draws) and its two steps,
 * check_to_swap_bgrx_bgra() and recreate_async_texture(), moved verbatim out
 * of obs-source.c.h (#5938). The BGRX/BGRA swap and the timing re-anchor
 * are decided in obs-source-async-upload.c; this keeps the source's fields,
 * audio_buf_mutex, the first texture and the frame. */

static void recreate_async_texture(obs_source_t *source, enum gs_color_format format)
{
	uint32_t cx = gs_texture_get_width(source->async_textures[0]);
	uint32_t cy = gs_texture_get_height(source->async_textures[0]);
	gs_texture_destroy(source->async_textures[0]);
	source->async_textures[0] = gs_texture_create(cx, cy, format, 1, NULL, GS_DYNAMIC);
}

static inline void check_to_swap_bgrx_bgra(obs_source_t *source, struct obs_source_frame *frame)
{
	enum gs_color_format format = gs_texture_get_color_format(source->async_textures[0]);
	const int swap = obs_source_async_upload_bgr_swap((int)format, (int)frame->format);
	if (swap != GS_UNKNOWN)
		recreate_async_texture(source, (enum gs_color_format)swap);
}

void obs_source_update_async_video(obs_source_t *source);
void obs_source_update_async_video(obs_source_t *source)
{
	if (!source->async_rendered) {
		source->async_rendered = true;

		/* The frame and its async_update_texture together: async_tick()
		 * sets both under async_mutex, so a frame it brings while this
		 * one is drawn keeps its own flag (#7690). */
		pthread_mutex_lock(&source->async_mutex);
		struct obs_source_frame *frame = obs_source_get_frame(source);
		const bool update_texture = frame && source->async_update_texture;
		if (update_texture)
			source->async_update_texture = false;
		pthread_mutex_unlock(&source->async_mutex);

		if (frame) {
			check_to_swap_bgrx_bgra(source, frame);

			/* async_unbuffered is set without a lock: read it only
			 * where it was, for a decoupled source */
			const bool decoupled = source->async_decoupled;
			const bool unbuffered = obs_source_async_upload_reanchor_reads_unbuffered(decoupled) &&
						source->async_unbuffered;
			if (obs_source_async_upload_reanchor(decoupled, unbuffered)) {
				pthread_mutex_lock(&source->audio_buf_mutex);
				source->timing_adjust =
					obs_video_stats_frame_time(&obs->video.stats) - frame->timestamp;
				source->timing_set = true;
				pthread_mutex_unlock(&source->audio_buf_mutex);
			}

			if (update_texture) {
				/* obs_source_show_preloaded_video() can remake the
				 * textures for another frame between async_tick() and
				 * this render: fit them to this frame before the
				 * upload reads it (obs-rust/obs-studio#7435). */
				if (set_async_texture_size(source, frame))
					update_async_textures(source, frame, source->async_textures,
							      source->async_texrender);
				os_atomic_set_bool(&source->async_textures_stale, false);
			}

			source->async_last_rendered_ts = frame->timestamp;
			obs_source_release_frame(source, frame);
		}
	}
}
