/* Original main-rendered registration, real private layouts, and the
 * production adapter (Refs #6327). */
#define obs main_rendered_callbacks_oracle_core
#define obs_add_main_rendered_callback oracle_obs_add_main_rendered_callback
#define obs_remove_main_rendered_callback oracle_obs_remove_main_rendered_callback
#include "libobs/obs-main-rendered-callbacks.c.h"
#undef obs_remove_main_rendered_callback
#undef obs_add_main_rendered_callback
#undef obs
#include "core_main_rendered_callbacks_fields.inc"
#include <stddef.h>
#include <stdlib.h>

struct obs_core *main_rendered_callbacks_oracle_core;
void oracle_main_rendered_callbacks_select(void *core);
void *oracle_main_rendered_callbacks_new(void);
void oracle_main_rendered_callbacks_free(void *core);
size_t oracle_main_rendered_callbacks_layout(size_t index);
size_t oracle_main_rendered_callbacks_num(void *core);
struct rendered_callback oracle_main_rendered_callbacks_get(void *core, size_t index);
void oracle_main_rendered_callbacks_dispatch(void *core);

void oracle_main_rendered_callbacks_select(void *core)
{
	main_rendered_callbacks_oracle_core = core;
}

void *oracle_main_rendered_callbacks_new(void)
{
	struct obs_core *core = calloc(1, sizeof(*core));
	if (!core)
		return NULL;
	if (pthread_mutex_init_recursive(&core->data.draw_callbacks_mutex)) {
		free(core);
		return NULL;
	}
	return core;
}

void oracle_main_rendered_callbacks_free(void *opaque)
{
	struct obs_core *core = opaque;
	da_free(core->data.rendered_callbacks);
	pthread_mutex_destroy(&core->data.draw_callbacks_mutex);
	free(core);
}

size_t oracle_main_rendered_callbacks_layout(size_t index)
{
	const size_t layout[] = {sizeof(struct rendered_callback), _Alignof(struct rendered_callback),
				 offsetof(struct rendered_callback, rendered),
				 offsetof(struct rendered_callback, param)};
	return index < sizeof(layout) / sizeof(layout[0]) ? layout[index] : SIZE_MAX;
}

size_t oracle_main_rendered_callbacks_num(void *opaque)
{
	struct obs_core *core = opaque;
	return core->data.rendered_callbacks.num;
}

struct rendered_callback oracle_main_rendered_callbacks_get(void *opaque, size_t index)
{
	struct obs_core *core = opaque;
	return core->data.rendered_callbacks.array[index];
}

void oracle_main_rendered_callbacks_dispatch(void *opaque)
{
	struct obs_core *core = opaque;
	/* The unchanged render_main_texture loop: forward traversal under the
	 * recursive draw lock, after the main texture is rendered. */
	pthread_mutex_lock(&core->data.draw_callbacks_mutex);
	for (size_t i = 0; i < core->data.rendered_callbacks.num; ++i) {
		struct rendered_callback *const callback = &core->data.rendered_callbacks.array[i];
		callback->rendered(callback->param);
	}
	pthread_mutex_unlock(&core->data.draw_callbacks_mutex);
}
