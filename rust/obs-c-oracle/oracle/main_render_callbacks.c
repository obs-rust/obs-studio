/* Original main-render registration, real private layouts, and the
 * production adapter (Refs #6347). */
#define obs main_render_callbacks_oracle_core
#define obs_add_main_render_callback oracle_obs_add_main_render_callback
#define obs_remove_main_render_callback oracle_obs_remove_main_render_callback
#include "libobs/obs-main-render-callbacks.c.h"
#undef obs_remove_main_render_callback
#undef obs_add_main_render_callback
#undef obs
#include "core_main_render_callbacks_fields.inc"
#include <stddef.h>
#include <stdlib.h>

struct obs_core *main_render_callbacks_oracle_core;
void oracle_main_render_callbacks_select(void *core);
void *oracle_main_render_callbacks_new(void);
void oracle_main_render_callbacks_free(void *core);
size_t oracle_main_render_callbacks_layout(size_t index);
size_t oracle_main_render_callbacks_num(void *core);
struct draw_callback oracle_main_render_callbacks_get(void *core, size_t index);
void oracle_main_render_callbacks_dispatch(void *core, uint32_t cx, uint32_t cy);

void oracle_main_render_callbacks_select(void *core)
{
	main_render_callbacks_oracle_core = core;
}

void *oracle_main_render_callbacks_new(void)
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

void oracle_main_render_callbacks_free(void *opaque)
{
	struct obs_core *core = opaque;
	da_free(core->data.draw_callbacks);
	pthread_mutex_destroy(&core->data.draw_callbacks_mutex);
	free(core);
}

size_t oracle_main_render_callbacks_layout(size_t index)
{
	const size_t layout[] = {sizeof(struct draw_callback), _Alignof(struct draw_callback),
				 offsetof(struct draw_callback, draw), offsetof(struct draw_callback, param)};
	return index < sizeof(layout) / sizeof(layout[0]) ? layout[index] : SIZE_MAX;
}

size_t oracle_main_render_callbacks_num(void *opaque)
{
	struct obs_core *core = opaque;
	return core->data.draw_callbacks.num;
}

struct draw_callback oracle_main_render_callbacks_get(void *opaque, size_t index)
{
	struct obs_core *core = opaque;
	return core->data.draw_callbacks.array[index];
}

void oracle_main_render_callbacks_dispatch(void *opaque, uint32_t cx, uint32_t cy)
{
	struct obs_core *core = opaque;
	/* The unchanged render_main_texture loop: reverse traversal under the
	 * recursive draw lock, so the oldest registration draws first. */
	pthread_mutex_lock(&core->data.draw_callbacks_mutex);
	for (size_t i = core->data.draw_callbacks.num; i > 0; i--) {
		struct draw_callback *const callback = core->data.draw_callbacks.array + (i - 1);
		callback->draw(callback->param, cx, cy);
	}
	pthread_mutex_unlock(&core->data.draw_callbacks_mutex);
}
