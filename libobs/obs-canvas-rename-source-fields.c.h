#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_canvas_rename_source()
 * (obs-core::canvas_rename_source, #6593): the source and canvas layouts, the
 * canvas's mutex and the signal handlers stay C. The original is in
 * obs-canvas-rename-source.c.h (group libobs.ported-canvas-rename-source). */

obs_canvas_t *obs_canvas_rename_source_canvas(obs_source_t *source);
/* A rename inside a registry the caller has locked: `phead` is its address. */
typedef void (*obs_canvas_rename_source_setname_t)(struct obs_context_data *context, const char *name, void *phead,
						   struct obs_context_names *names);
bool obs_canvas_rename_source_set(obs_source_t *source, const char *name, obs_canvas_t *canvas,
				  struct obs_context_names *names, obs_canvas_rename_source_setname_t setname);
void obs_canvas_rename_source_local(obs_source_t *source, calldata_t *data);
void obs_canvas_rename_source_on_canvas(obs_canvas_t *canvas, calldata_t *data);
void obs_canvas_rename_source_global(calldata_t *data);
void obs_canvas_rename_source_release(obs_canvas_t *canvas);

obs_canvas_t *obs_canvas_rename_source_canvas(obs_source_t *source)
{
	return obs_source_get_canvas(source);
}

/* False, with nothing renamed, when the source has left the canvas since
 * obs_canvas_rename_source_canvas() read it: it is not in the table any more
 * (#7742). The table is the canvas's, so its mutex is the one to hold; the C
 * renamed under context.mutex, which for a scene is the global sources mutex. */
bool obs_canvas_rename_source_set(obs_source_t *source, const char *name, obs_canvas_t *canvas,
				  struct obs_context_names *names, obs_canvas_rename_source_setname_t setname)
{
	pthread_mutex_lock(&canvas->sources_mutex);
	bool listed = obs_canvas_registry_contains(&canvas->sources_registry, &source->context);
	if (listed)
		setname(&source->context, name, &canvas->sources_registry, names);
	pthread_mutex_unlock(&canvas->sources_mutex);
	return listed;
}

void obs_canvas_rename_source_local(obs_source_t *source, calldata_t *data)
{
	signal_handler_signal(source->context.signals, "rename", data);
}

void obs_canvas_rename_source_on_canvas(obs_canvas_t *canvas, calldata_t *data)
{
	signal_handler_signal(canvas->context.signals, "source_rename", data);
}

void obs_canvas_rename_source_global(calldata_t *data)
{
	signal_handler_signal(obs->signals, "source_rename", data);
}

void obs_canvas_rename_source_release(obs_canvas_t *canvas)
{
	obs_canvas_release(canvas);
}
