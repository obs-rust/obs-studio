#include "libobs/build/libobs.pch.h"

/* process_media_actions() (no EXPORT; obs_source_video_tick() runs it once
 * per tick for a source with OBS_SOURCE_CONTROLLABLE_MEDIA), moved verbatim
 * out of obs-source.c.h (#5902). */

/* What each queued action calls and the signal it emits go through
 * obs-source-media-admission.c. The queue and its mutex, the callbacks and
 * the signals stay here, the callback before the signal as before;
 * action.pause is read only for a play/pause. */

void process_media_actions(obs_source_t *source);
void process_media_actions(obs_source_t *source)
{
	struct media_action action = {0};

	for (;;) {
		pthread_mutex_lock(&source->media_actions_mutex);
		if (source->media_actions.num) {
			action = source->media_actions.array[0];
			da_pop_front(source->media_actions);
		} else {
			action.type = MEDIA_ACTION_NONE;
		}
		pthread_mutex_unlock(&source->media_actions_mutex);

		enum obs_source_media_dispatch dispatch = obs_source_media_dispatch((int)action.type);

		switch (dispatch) {
		case OBS_SOURCE_MEDIA_DISPATCH_RETURN:
			return;
		case OBS_SOURCE_MEDIA_DISPATCH_PLAY_PAUSE:
			source->info.media_play_pause(source->context.data, action.pause);
			break;
		case OBS_SOURCE_MEDIA_DISPATCH_RESTART:
			source->info.media_restart(source->context.data);
			break;
		case OBS_SOURCE_MEDIA_DISPATCH_STOP:
			source->info.media_stop(source->context.data);
			break;
		case OBS_SOURCE_MEDIA_DISPATCH_NEXT:
			source->info.media_next(source->context.data);
			break;
		case OBS_SOURCE_MEDIA_DISPATCH_PREVIOUS:
			source->info.media_previous(source->context.data);
			break;
		case OBS_SOURCE_MEDIA_DISPATCH_SET_TIME:
			source->info.media_set_time(source->context.data, action.ms);
			break;
		case OBS_SOURCE_MEDIA_DISPATCH_SKIP:
			break;
		}

		const char *signal = obs_source_media_signal(dispatch, obs_source_media_signal_reads_pause(dispatch) &&
									       action.pause);
		if (signal)
			obs_source_dosignal(source, NULL, signal);
	}
}
