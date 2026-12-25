#include "libobs/build/libobs.pch.h"

/* Private source-layout and mutex operations for the Rust backup core. */
void obs_source_filter_backup_lock(obs_source_t *source);
void obs_source_filter_backup_unlock(obs_source_t *source);
size_t obs_source_filter_backup_count(const obs_source_t *source);
obs_source_t *obs_source_filter_backup_get_ref(obs_source_t *source, size_t index);
obs_data_t *obs_source_filter_backup_save(obs_source_t *source);
void obs_source_filter_backup_release(obs_source_t *source);

void obs_source_filter_backup_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->filter_mutex);
}

void obs_source_filter_backup_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->filter_mutex);
}

size_t obs_source_filter_backup_count(const obs_source_t *source)
{
	return source->filters.num;
}

obs_source_t *obs_source_filter_backup_get_ref(obs_source_t *source, size_t index)
{
	return obs_source_get_ref(source->filters.array[index]);
}

obs_data_t *obs_source_filter_backup_save(obs_source_t *source)
{
	return obs_save_source(source);
}

void obs_source_filter_backup_release(obs_source_t *source)
{
	obs_source_release(source);
}
