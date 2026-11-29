#include "libobs/build/libobs.pch.h"

/* filter_async_video() and filter_async_audio(), which run an async source's
 * frame or audio packet through its filters, last filter first, moved
 * verbatim out of obs-source.c.h (#5917). obs-internal.h declares both
 * (hidden, no EXPORT): filter_frame() in obs-source.c.h calls
 * filter_async_video(), and obs_source_output_audio() (and its seam) call
 * filter_async_audio() with filter_mutex held. */

struct obs_source_frame *filter_async_video(obs_source_t *source, struct obs_source_frame *in)
{
	size_t i;

	pthread_mutex_lock(&source->filter_mutex);

	for (i = source->filters.num; i > 0; i--) {
		struct obs_source *filter = source->filters.array[i - 1];

		if (!filter->enabled)
			continue;

		if (filter->context.data && filter->info.filter_video) {
			in = filter->info.filter_video(filter->context.data, in);
			if (!in)
				break;
		}
	}

	pthread_mutex_unlock(&source->filter_mutex);

	return in;
}

struct obs_audio_data *filter_async_audio(obs_source_t *source, struct obs_audio_data *in)
{
	size_t i;
	for (i = source->filters.num; i > 0; i--) {
		struct obs_source *filter = source->filters.array[i - 1];

		if (!filter->enabled)
			continue;

		if (filter->context.data && filter->info.filter_audio) {
			in = filter->info.filter_audio(filter->context.data, in);
			if (!in)
				return NULL;
		}
	}

	return in;
}
