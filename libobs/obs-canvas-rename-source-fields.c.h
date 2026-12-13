#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_canvas_rename_source()
 * (obs-core::canvas_rename_source, #6593): the source and canvas layouts, the
 * canvas name table and the signal handlers stay C. The original is in
 * obs-canvas-rename-source.c.h (group libobs.ported-canvas-rename-source). */

obs_canvas_t *obs_canvas_rename_source_canvas(obs_source_t *source);
const char *obs_canvas_rename_source_name(const obs_source_t *source);
void obs_canvas_rename_source_set(obs_source_t *source, const char *name, obs_canvas_t *canvas);
void obs_canvas_rename_source_local(obs_source_t *source, calldata_t *data);
void obs_canvas_rename_source_on_canvas(obs_canvas_t *canvas, calldata_t *data);
uint32_t obs_canvas_rename_source_flags(const obs_canvas_t *canvas);
void obs_canvas_rename_source_global(calldata_t *data);
void obs_canvas_rename_source_release(obs_canvas_t *canvas);

obs_canvas_t *obs_canvas_rename_source_canvas(obs_source_t *source)
{
	return obs_weak_canvas_get_canvas(source->canvas);
}

const char *obs_canvas_rename_source_name(const obs_source_t *source)
{
	return source->context.name;
}

void obs_canvas_rename_source_set(obs_source_t *source, const char *name, obs_canvas_t *canvas)
{
	obs_context_data_setname_ht(&source->context, name, &canvas->sources);
}

void obs_canvas_rename_source_local(obs_source_t *source, calldata_t *data)
{
	signal_handler_signal(source->context.signals, "rename", data);
}

void obs_canvas_rename_source_on_canvas(obs_canvas_t *canvas, calldata_t *data)
{
	signal_handler_signal(canvas->context.signals, "source_rename", data);
}

uint32_t obs_canvas_rename_source_flags(const obs_canvas_t *canvas)
{
	return canvas->flags;
}

void obs_canvas_rename_source_global(calldata_t *data)
{
	signal_handler_signal(obs->signals, "source_rename", data);
}

void obs_canvas_rename_source_release(obs_canvas_t *canvas)
{
	obs_canvas_release(canvas);
}
