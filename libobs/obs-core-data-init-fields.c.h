#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_init_data() (#6539): each is one step of
 * the original on the core's private data, which stays in C. The order and
 * the early return are the Rust shim's; the C reference keeps the original
 * (obs-core-data-init.c.h). */

/* The two mutexes obs_free_data() may destroy even when their recursive
 * init was never reached, set to their init value. */
void obs_core_data_init_mutex_values(void);
void obs_core_data_init_mutex_values(void)
{
	pthread_mutex_init_value(&obs->data.displays_mutex);
	pthread_mutex_init_value(&obs->data.draw_callbacks_mutex);
}

/* The data mutex `which` (the Rust's DataMutex: 0 sources, 1 audio
 * sources, 2 displays, 3 outputs, 4 encoders, 5 services, 6 draw
 * callbacks, 7 canvases) made recursive; true on success, false for any
 * other index. */
bool obs_core_data_init_mutex(uint32_t which);
bool obs_core_data_init_mutex(uint32_t which)
{
	struct obs_core_data *data = &obs->data;
	pthread_mutex_t *mutex;

	switch (which) {
	case 0:
		mutex = &data->sources_mutex;
		break;
	case 1:
		mutex = &data->audio_sources_mutex;
		break;
	case 2:
		mutex = &data->displays_mutex;
		break;
	case 3:
		mutex = &data->outputs_mutex;
		break;
	case 4:
		mutex = &data->encoders_mutex;
		break;
	case 5:
		mutex = &data->services_mutex;
		break;
	case 6:
		mutex = &data->draw_callbacks_mutex;
		break;
	case 7:
		mutex = &data->canvases_mutex;
		break;
	default:
		return false;
	}
	return pthread_mutex_init_recursive(mutex) == 0;
}

/* No sources or canvases in either table, a new private data object, and
 * the data marked valid. */
void obs_core_data_init_tables(void);
void obs_core_data_init_tables(void)
{
	struct obs_core_data *data = &obs->data;

	data->sources = NULL;
	data->public_sources = NULL;
	data->canvases = NULL;
	data->named_canvases = NULL;
	data->private_data = obs_data_create();
	data->valid = true;
}

bool obs_core_data_init_valid(void);
bool obs_core_data_init_valid(void)
{
	return obs->data.valid;
}
