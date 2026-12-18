#include "libobs/build/libobs-ported-video-tick-sources.pch.h"

uint64_t obs_video_tick_sources(struct obs_core_data *data, uint64_t cur_time, uint64_t last_time, uint64_t interval_ns)
{
	struct obs_source *source;
	const float seconds = obs_video_frame_timing_tick(cur_time, last_time, interval_ns).seconds;

	/* ------------------------------------- */
	/* call tick callbacks                   */

	pthread_mutex_lock(&data->draw_callbacks_mutex);
	obs_video_tick_callbacks_call(data, seconds);
	pthread_mutex_unlock(&data->draw_callbacks_mutex);

	/* ------------------------------------- */
	/* get an array of all sources to tick   */

	da_clear(data->sources_to_tick);

	pthread_mutex_lock(&data->sources_mutex);

	source = data->sources;
	while (source) {
		obs_source_t *s = obs_source_removed(source) ? NULL : obs_source_get_ref(source);
		if (s)
			da_push_back(data->sources_to_tick, &s);
		source = (struct obs_source *)source->context.hh_uuid.next;
	}

	pthread_mutex_unlock(&data->sources_mutex);

	/* ------------------------------------- */
	/* call the tick function of each source */

	for (size_t i = 0; i < data->sources_to_tick.num; i++) {
		obs_source_t *s = data->sources_to_tick.array[i];
		if (!obs_source_removed(s)) {
			const uint64_t start = source_profiler_source_tick_start();
			obs_source_video_tick(s, seconds);
			source_profiler_source_tick_end(s, start);
		}
		obs_source_release(s);
	}

	return cur_time;
}
