#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_audio_render_run(), which the static
 * scene_audio_render() of obs-scenes-audio-render-fields.c.h calls: the
 * original static of obs-scenes-audio-render.c.h, later in this group
 * (#7333). The hybrid's is the Rust one; the context is the hybrid's
 * volume buffer and output, unused here (the original keeps its own).
 *
 * The original names scene_transition_active(), a static of obs-scene.c.h,
 * which is in another group: this group forwards it to
 * obs_sceneitem_do_transition_running() of
 * obs-sceneitem-do-transition-fields.c.h, which calls it, so the original
 * runs the same code as before. */
struct obs_scene_audio_render_ctx;

bool obs_scene_audio_render_run(struct obs_scene_audio_render_ctx *ctx, void *data, uint64_t *ts_out,
				struct obs_source_audio_mix *audio_output, uint32_t mixers, size_t channels,
				size_t sample_rate);

bool obs_sceneitem_do_transition_running(obs_source_t *transition);

static inline bool scene_transition_active(obs_source_t *transition)
{
	return obs_sceneitem_do_transition_running(transition);
}

static bool scene_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio_output, uint32_t mixers,
			       size_t channels, size_t sample_rate);

bool obs_scene_audio_render_run(struct obs_scene_audio_render_ctx *ctx, void *data, uint64_t *ts_out,
				struct obs_source_audio_mix *audio_output, uint32_t mixers, size_t channels,
				size_t sample_rate)
{
	(void)ctx;
	return scene_audio_render(data, ts_out, audio_output, mixers, channels, sample_rate);
}
