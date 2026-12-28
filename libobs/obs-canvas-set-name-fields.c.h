#include "libobs/build/libobs.pch.h"

const char *obs_canvas_rename_name(obs_canvas_t *canvas);
bool obs_canvas_rename_private(const obs_canvas_t *canvas);
void obs_canvas_rename_set_private(obs_canvas_t *canvas, const char *name, struct obs_context_names *names);
void obs_canvas_rename_set_public(obs_canvas_t *canvas, const char *name, struct obs_context_names *names);
void obs_canvas_rename_local(obs_canvas_t *canvas, calldata_t *data);
void obs_canvas_rename_global(obs_canvas_t *canvas, calldata_t *data);

const char *obs_canvas_rename_name(obs_canvas_t *canvas)
{
	return obs_context_data_name(&canvas->context);
}

bool obs_canvas_rename_private(const obs_canvas_t *canvas)
{
	return canvas->context.private;
}

void obs_canvas_rename_set_private(obs_canvas_t *canvas, const char *name, struct obs_context_names *names)
{
	obs_context_data_setname(&canvas->context, name, names);
}

void obs_canvas_rename_set_public(obs_canvas_t *canvas, const char *name, struct obs_context_names *names)
{
	obs_context_data_setname_ht(&canvas->context, name, &obs->data.named_canvases, names);
}

void obs_canvas_rename_local(obs_canvas_t *canvas, calldata_t *data)
{
	signal_handler_signal(canvas->context.signals, "rename", data);
}

void obs_canvas_rename_global(obs_canvas_t *canvas, calldata_t *data)
{
	UNUSED_PARAMETER(canvas);
	signal_handler_signal(obs->signals, "canvas_rename", data);
}
