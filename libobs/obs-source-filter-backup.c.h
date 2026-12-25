#include "libobs/build/libobs.pch.h"

/* The filters are saved in list order, without the lock: a save calls plugin
 * code, which can wait for a thread that needs the lock (#7921). */
obs_data_array_t *obs_source_backup_filters(obs_source_t *source)
{
	if (!obs_source_valid(source, "obs_source_backup_filters"))
		return NULL;

	obs_data_array_t *array = obs_data_array_create();
	DARRAY(obs_source_t *) filters;
	da_init(filters);

	pthread_mutex_lock(&source->filter_mutex);
	da_reserve(filters, source->filters.num);
	for (size_t i = 0; i < source->filters.num; i++) {
		obs_source_t *filter = obs_source_get_ref(source->filters.array[i]);
		if (filter)
			da_push_back(filters, &filter);
	}
	pthread_mutex_unlock(&source->filter_mutex);

	for (size_t i = 0; i < filters.num; i++) {
		obs_data_t *data = obs_save_source(filters.array[i]);
		obs_data_array_push_back(array, data);
		obs_data_release(data);
		obs_source_release(filters.array[i]);
	}
	da_free(filters);

	return array;
}
