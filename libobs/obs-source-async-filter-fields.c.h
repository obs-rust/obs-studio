#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust filter_async_video() and filter_async_audio()
 * (obs-internal.h, no EXPORT; obs-source::ffi::source_async_filter, #5917),
 * each one access of obs-source-async-filter.c.h: filter_mutex, the filter
 * list, a filter's enabled flag, whether it has data and each callback, and
 * the call of each callback with the filter's data. The callers pass a live
 * source, and an index below the count read before. */

void obs_source_async_filter_lock(obs_source_t *source);
void obs_source_async_filter_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->filter_mutex);
}

void obs_source_async_filter_unlock(obs_source_t *source);
void obs_source_async_filter_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->filter_mutex);
}

size_t obs_source_async_filter_count(const obs_source_t *source);
size_t obs_source_async_filter_count(const obs_source_t *source)
{
	return source->filters.num;
}

obs_source_t *obs_source_async_filter_get(const obs_source_t *source, size_t index);
obs_source_t *obs_source_async_filter_get(const obs_source_t *source, size_t index)
{
	return source->filters.array[index];
}

bool obs_source_async_filter_enabled(const obs_source_t *filter);
bool obs_source_async_filter_enabled(const obs_source_t *filter)
{
	return filter->enabled;
}

bool obs_source_async_filter_has_data(const obs_source_t *filter);
bool obs_source_async_filter_has_data(const obs_source_t *filter)
{
	return filter->context.data != NULL;
}

bool obs_source_async_filter_has_video(const obs_source_t *filter);
bool obs_source_async_filter_has_video(const obs_source_t *filter)
{
	return filter->info.filter_video != NULL;
}

bool obs_source_async_filter_has_audio(const obs_source_t *filter);
bool obs_source_async_filter_has_audio(const obs_source_t *filter)
{
	return filter->info.filter_audio != NULL;
}

struct obs_source_frame *obs_source_async_filter_video(obs_source_t *filter, struct obs_source_frame *in);
struct obs_source_frame *obs_source_async_filter_video(obs_source_t *filter, struct obs_source_frame *in)
{
	return filter->info.filter_video(filter->context.data, in);
}

struct obs_audio_data *obs_source_async_filter_audio(obs_source_t *filter, struct obs_audio_data *in);
struct obs_audio_data *obs_source_async_filter_audio(obs_source_t *filter, struct obs_audio_data *in)
{
	return filter->info.filter_audio(filter->context.data, in);
}
