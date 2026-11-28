#include "libobs/build/libobs.pch.h"

/* What process_media_actions() (the obs-source shim, #5902) takes off a
 * source's queue, calls and signals. The caller keeps the source alive;
 * nothing is checked, as in the C loop. */

/* The queue step of the original loop, unchanged: under media_actions_mutex,
 * copy and pop the front action. False when the queue is empty. Only the
 * union member the action's type uses is read: pause for a play/pause, ms
 * for a set-time (false and 0 otherwise). */
bool obs_source_media_actions_pop(obs_source_t *source, int *type, bool *pause, int64_t *ms);
bool obs_source_media_actions_pop(obs_source_t *source, int *type, bool *pause, int64_t *ms)
{
	struct media_action action = {0};
	bool popped = false;

	pthread_mutex_lock(&source->media_actions_mutex);
	if (source->media_actions.num) {
		action = source->media_actions.array[0];
		da_pop_front(source->media_actions);
		popped = true;
	}
	pthread_mutex_unlock(&source->media_actions_mutex);

	*type = (int)action.type;
	*pause = action.type == MEDIA_ACTION_PLAY_PAUSE ? action.pause : false;
	*ms = action.type == MEDIA_ACTION_SET_TIME ? action.ms : 0;
	return popped;
}

/* The callbacks, each read and called with context.data at the call. */
void obs_source_media_actions_play_pause(obs_source_t *source, bool pause);
void obs_source_media_actions_play_pause(obs_source_t *source, bool pause)
{
	source->info.media_play_pause(source->context.data, pause);
}

void obs_source_media_actions_restart(obs_source_t *source);
void obs_source_media_actions_restart(obs_source_t *source)
{
	source->info.media_restart(source->context.data);
}

void obs_source_media_actions_stop(obs_source_t *source);
void obs_source_media_actions_stop(obs_source_t *source)
{
	source->info.media_stop(source->context.data);
}

void obs_source_media_actions_next(obs_source_t *source);
void obs_source_media_actions_next(obs_source_t *source)
{
	source->info.media_next(source->context.data);
}

void obs_source_media_actions_previous(obs_source_t *source);
void obs_source_media_actions_previous(obs_source_t *source)
{
	source->info.media_previous(source->context.data);
}

void obs_source_media_actions_set_time(obs_source_t *source, int64_t ms);
void obs_source_media_actions_set_time(obs_source_t *source, int64_t ms)
{
	source->info.media_set_time(source->context.data, ms);
}

/* The signal after the callback: the source's own handler only. */
void obs_source_media_actions_signal(obs_source_t *source, const char *signal);
void obs_source_media_actions_signal(obs_source_t *source, const char *signal)
{
	obs_source_dosignal(source, NULL, signal);
}
