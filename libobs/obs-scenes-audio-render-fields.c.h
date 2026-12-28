#include "libobs/build/libobs.pch.h"

/* The scene's, items' and sources' fields, the lock, the volume buffer and
 * the calls of scene_audio_render() (#7333), which the Rust
 * obs_scene_audio_render_run() runs in the original's order; C keeps the
 * scenes', items' and sources' layout, the audio mutex, the volume buffer,
 * scene_transition_active(), apply_scene_item_volume(),
 * process_all_audio_actions(), obs_source_audio_pending(),
 * obs_source_get_audio_timestamp(), obs_source_read_audio_mix() and the mix
 * and channel loops over obs_scene_audio_mix_planes(), so no layout is
 * mirrored. Hidden in libobs: not EXPORT.
 *
 * scene_audio_render() stays static here for the scene and group source
 * types' .audio_render in obs-scene.c.h, earlier in this group, which
 * declares it; it keeps the volume buffer and the output on its own stack
 * and hands them to the run as its context. The C reference's
 * obs-scenes-audio-render-entry.c.h ignores the context. */
struct obs_scene_audio_render_ctx {
	float buf[AUDIO_OUTPUT_FRAMES];
	uint64_t *ts_out;
	struct obs_source_audio_mix *audio_output;
	uint32_t mixers;
	size_t channels;
};

bool obs_scene_audio_render_run(struct obs_scene_audio_render_ctx *ctx, void *data, uint64_t *ts_out,
				struct obs_source_audio_mix *audio_output, uint32_t mixers, size_t channels,
				size_t sample_rate);

void obs_scene_audio_render_lock(obs_scene_t *scene);
void obs_scene_audio_render_unlock(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_audio_render_first_item(const obs_scene_t *scene);
obs_sceneitem_t *obs_scene_audio_render_next(const obs_sceneitem_t *item);
bool obs_scene_audio_render_visible(const obs_sceneitem_t *item);
bool obs_scene_audio_render_show_active(const obs_sceneitem_t *item);
bool obs_scene_audio_render_hide_active(const obs_sceneitem_t *item);
obs_source_t *obs_scene_audio_render_child_source(const obs_sceneitem_t *item, int child);
bool obs_scene_audio_render_pending(const obs_source_t *source);
uint64_t obs_scene_audio_render_timestamp(const obs_source_t *source);
void obs_scene_audio_render_process_all(obs_sceneitem_t *item, size_t sample_rate);
bool obs_scene_audio_render_apply_volume(struct obs_scene_audio_render_ctx *ctx, obs_sceneitem_t *item,
					 uint64_t timestamp, size_t sample_rate);
void obs_scene_audio_render_mix(struct obs_scene_audio_render_ctx *ctx, const obs_source_t *source, size_t pos,
				size_t count, bool apply_buf);
void obs_scene_audio_render_set_ts_out(struct obs_scene_audio_render_ctx *ctx, uint64_t timestamp);

static inline bool scene_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio_output,
				      uint32_t mixers, size_t channels, size_t sample_rate)
{
	struct obs_scene_audio_render_ctx ctx;
	ctx.ts_out = ts_out;
	ctx.audio_output = audio_output;
	ctx.mixers = mixers;
	ctx.channels = channels;
	return obs_scene_audio_render_run(&ctx, data, ts_out, audio_output, mixers, channels, sample_rate);
}

void obs_scene_audio_render_lock(obs_scene_t *scene)
{
	pthread_mutex_lock(&scene->audio_mutex);
}

void obs_scene_audio_render_unlock(obs_scene_t *scene)
{
	pthread_mutex_unlock(&scene->audio_mutex);
}

obs_sceneitem_t *obs_scene_audio_render_first_item(const obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_audio_render_next(const obs_sceneitem_t *item)
{
	return item->next;
}

bool obs_scene_audio_render_visible(const obs_sceneitem_t *item)
{
	return os_atomic_load_bool(&item->visible);
}

bool obs_scene_audio_render_show_active(const obs_sceneitem_t *item)
{
	return scene_transition_active(item->show_transition);
}

bool obs_scene_audio_render_hide_active(const obs_sceneitem_t *item)
{
	return scene_transition_active(item->hide_transition);
}

obs_source_t *obs_scene_audio_render_child_source(const obs_sceneitem_t *item, int child)
{
	switch (child) {
	case OBS_SCENE_AUDIO_WINDOW_SHOW:
		return item->show_transition;
	case OBS_SCENE_AUDIO_WINDOW_HIDE:
		return item->hide_transition;
	case OBS_SCENE_AUDIO_WINDOW_SOURCE:
	default:
		return item->source;
	}
}

bool obs_scene_audio_render_pending(const obs_source_t *source)
{
	return obs_source_audio_pending(source);
}

uint64_t obs_scene_audio_render_timestamp(const obs_source_t *source)
{
	return obs_source_get_audio_timestamp(source);
}

/* assumes audio lock */
void obs_scene_audio_render_process_all(obs_sceneitem_t *item, size_t sample_rate)
{
	process_all_audio_actions(item, sample_rate);
}

/* assumes audio lock */
bool obs_scene_audio_render_apply_volume(struct obs_scene_audio_render_ctx *ctx, obs_sceneitem_t *item,
					 uint64_t timestamp, size_t sample_rate)
{
	return apply_scene_item_volume(item, ctx->buf, timestamp, sample_rate);
}

/* The child's audio added into the asked-for mixes' channels, from frame
 * pos for count frames, with the volume buffer when apply_buf. */
void obs_scene_audio_render_mix(struct obs_scene_audio_render_ctx *ctx, const obs_source_t *source, size_t pos,
				size_t count, bool apply_buf)
{
	struct obs_source_audio_mix child_audio;
	struct obs_source_audio_mix *audio_output = ctx->audio_output;

	obs_source_read_audio_mix(source, &child_audio);

	float *out_planes[MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS];
	const float *in_planes[MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS];
	size_t plane_count = 0;
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		if ((ctx->mixers & (1u << mix)) == 0)
			continue;

		for (size_t ch = 0; ch < ctx->channels; ch++) {
			out_planes[plane_count] = audio_output->output[mix].data[ch];
			in_planes[plane_count] = child_audio.output[mix].data[ch];
			plane_count++;
			if (plane_count == MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS) {
				obs_scene_audio_mix_planes(out_planes, in_planes, plane_count,
							   apply_buf ? ctx->buf : NULL, pos, count,
							   source->audio_is_duplicated);
				plane_count = 0;
			}
		}
	}
	if (plane_count > 0) {
		obs_scene_audio_mix_planes(out_planes, in_planes, plane_count, apply_buf ? ctx->buf : NULL, pos, count,
					   source->audio_is_duplicated);
	}
}

void obs_scene_audio_render_set_ts_out(struct obs_scene_audio_render_ctx *ctx, uint64_t timestamp)
{
	*ctx->ts_out = timestamp;
}
