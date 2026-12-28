#include "libobs/build/libobs.pch.h"

/* scene_audio_render() and its three helpers, moved verbatim out of
 * obs-scene.c.h (#7333): the scene and group source types' .audio_render,
 * which obs-scene.c.h, earlier in this group, declares for scene_info and
 * group_info. It uses scene_transition_active(), a static of obs-scene.c.h.
 * It defines the scene lock macros of obs-scene.c.h it uses (the same
 * definitions) and drops them after. */
#define audio_lock(scene) pthread_mutex_lock(&scene->audio_mutex)
#define audio_unlock(scene) pthread_mutex_unlock(&scene->audio_mutex)

/* apply_scene_item_audio_actions(), apply_scene_item_volume() and
 * process_all_audio_actions() are in obs-scene-item-audio-actions.c. */

/* mix_audio_with_buf() and scene_mix_audio() are
 * obs_scene_audio_mix_with_buf() and obs_scene_audio_mix_add() in
 * obs-scene-audio-mix.c. */

/* The window decisions are obs-scene-audio-window.c.h. The scene still takes
 * audio_lock, calls apply_scene_item_volume() and
 * process_all_audio_actions(), asks the sources for their pending state,
 * timestamp and mix, and mixes. It reads each item and source field only
 * where the old expressions read it, in their order. */

/* Collects the inputs for obs_scene_audio_window_pick_batch() with the exact
 * short-circuit reads of the original `visible && active(show) ? show :
 * !visible && active(hide) ? hide : source`. */
static inline struct obs_scene_audio_window_pick_input audio_window_pick_collect(const struct obs_scene_item *item)
{
	struct obs_scene_audio_window_pick_input in = {0};

	in.visible = os_atomic_load_bool(&item->visible);
	if (in.visible)
		in.show_active = scene_transition_active(item->show_transition);
	if (!in.show_active) {
		in.visible = os_atomic_load_bool(&item->visible);
		if (!in.visible)
			in.hide_active = scene_transition_active(item->hide_transition);
	}
	return in;
}

static inline struct obs_source *audio_window_child_source(const struct obs_scene_item *item, int child)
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

/* The reads of the old `item->visible || active(hide)`: visible, and the
 * hide transition only when not visible. */
static inline void audio_window_heard(const struct obs_scene_item *item, bool *visible, bool *hide_active)
{
	*visible = os_atomic_load_bool(&item->visible);
	if (!*visible)
		*hide_active = scene_transition_active(item->hide_transition);
}

static bool scene_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio_output, uint32_t mixers,
			       size_t channels, size_t sample_rate)
{
	enum { SCENE_AUDIO_BATCH_SIZE = 64 };
	uint64_t timestamp = 0;
	bool silent = true;
	float buf[AUDIO_OUTPUT_FRAMES];
	struct obs_source_audio_mix child_audio;
	struct obs_scene *scene = data;
	struct obs_scene_item *item;
	struct obs_scene_item *batch_items[SCENE_AUDIO_BATCH_SIZE];
	struct obs_source *batch_sources[SCENE_AUDIO_BATCH_SIZE];
	struct obs_scene_audio_window_pick_input pick_inputs[SCENE_AUDIO_BATCH_SIZE];
	struct obs_scene_audio_window_count_input count_inputs[SCENE_AUDIO_BATCH_SIZE];
	int children[SCENE_AUDIO_BATCH_SIZE];
	bool counted[SCENE_AUDIO_BATCH_SIZE];
	uint64_t ts_batch[SCENE_AUDIO_BATCH_SIZE];

	audio_lock(scene);

	item = scene->first_item;
	while (item) {
		size_t n = 0;
		while (item && n < SCENE_AUDIO_BATCH_SIZE) {
			batch_items[n] = item;
			pick_inputs[n] = audio_window_pick_collect(item);
			n++;
			item = item->next;
		}

		obs_scene_audio_window_pick_batch(pick_inputs, children, n);

		for (size_t i = 0; i < n; i++) {
			struct obs_source *source = audio_window_child_source(batch_items[i], children[i]);
			const bool pending = obs_source_audio_pending(source);
			bool visible = false;
			bool hide_active = false;

			if (!pending)
				audio_window_heard(batch_items[i], &visible, &hide_active);

			batch_sources[i] = source;
			count_inputs[i].pending = pending;
			count_inputs[i].visible = visible;
			count_inputs[i].hide_active = hide_active;
		}

		obs_scene_audio_window_counts_batch(count_inputs, counted, n);

		size_t ts_count = 0;
		for (size_t i = 0; i < n; i++) {
			if (counted[i])
				ts_batch[ts_count++] = obs_source_get_audio_timestamp(batch_sources[i]);
		}
		if (ts_count > 0)
			timestamp = obs_scene_audio_window_earliest_batch(timestamp, ts_batch, ts_count, &silent);
	}

	if (silent) {
		/* just process all pending audio actions if no audio playing,
		 * otherwise audio actions will just never be processed */
		item = scene->first_item;
		while (item) {
			process_all_audio_actions(item, sample_rate);
			item = item->next;
		}

		audio_unlock(scene);
		return false;
	}

	item = scene->first_item;
	while (item) {
		size_t n = 0;
		while (item && n < SCENE_AUDIO_BATCH_SIZE) {
			batch_items[n] = item;
			pick_inputs[n] = audio_window_pick_collect(item);
			n++;
			item = item->next;
		}

		obs_scene_audio_window_pick_batch(pick_inputs, children, n);

		for (size_t i = 0; i < n; i++) {
			struct obs_scene_item *cur = batch_items[i];
			struct obs_source *source = audio_window_child_source(cur, children[i]);
			struct obs_scene_audio_window window;
			uint64_t source_ts = 0;
			bool apply_buf;
			bool pending;
			bool visible = false;
			bool hide_active = false;

			apply_buf = apply_scene_item_volume(cur, buf, timestamp, sample_rate);

			pending = obs_source_audio_pending(source);
			if (!pending)
				source_ts = obs_source_get_audio_timestamp(source);

			if (!pending && !apply_buf)
				audio_window_heard(cur, &visible, &hide_active);

			window = obs_scene_audio_window_item_mix(pending, source_ts, timestamp, sample_rate, apply_buf,
								 visible, hide_active);
			if (!window.mix)
				continue;

			obs_source_read_audio_mix(source, &child_audio);

			float *out_planes[MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS];
			const float *in_planes[MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS];
			size_t plane_count = 0;
			for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
				if ((mixers & (1u << mix)) == 0)
					continue;

				for (size_t ch = 0; ch < channels; ch++) {
					out_planes[plane_count] = audio_output->output[mix].data[ch];
					in_planes[plane_count] = child_audio.output[mix].data[ch];
					plane_count++;
					if (plane_count == MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS) {
						obs_scene_audio_mix_planes(out_planes, in_planes, plane_count,
									   apply_buf ? buf : NULL, window.pos,
									   window.count, source->audio_is_duplicated);
						plane_count = 0;
					}
				}
			}
			if (plane_count > 0) {
				obs_scene_audio_mix_planes(out_planes, in_planes, plane_count, apply_buf ? buf : NULL,
							   window.pos, window.count, source->audio_is_duplicated);
			}
		}
	}

	*ts_out = timestamp;
	audio_unlock(scene);

	return true;
}

#undef audio_unlock
#undef audio_lock
