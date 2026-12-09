#include "libobs/build/libobs.pch.h"

struct darray *obs_core_main_render_callbacks_array(struct obs_core *core)
{
	return &core->data.draw_callbacks.da;
}

void obs_core_main_render_callbacks_lock(struct obs_core *core)
{
	pthread_mutex_lock(&core->data.draw_callbacks_mutex);
}

void obs_core_main_render_callbacks_unlock(struct obs_core *core)
{
	pthread_mutex_unlock(&core->data.draw_callbacks_mutex);
}
