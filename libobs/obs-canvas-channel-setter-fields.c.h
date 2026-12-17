#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_canvas_set_channel()
 * (obs-core::canvas_channel_setter, #7080): the canvas and view layouts, the
 * view lock and channel table, the source references and activation, and the
 * signal handlers stay C. The original is in obs-canvas-channel-setter.c.h
 * (group libobs.ported-canvas-channel-setter). */

obs_view_t *obs_canvas_channel_setter_view(obs_canvas_t *canvas);
uint32_t obs_canvas_channel_setter_flags(const obs_canvas_t *canvas);
void obs_canvas_channel_setter_lock(obs_view_t *view);
void obs_canvas_channel_setter_unlock(obs_view_t *view);
obs_source_t *obs_canvas_channel_setter_get_ref(obs_source_t *source);
void obs_canvas_channel_setter_release(obs_source_t *source);
obs_source_t *obs_canvas_channel_setter_channel(const obs_view_t *view, uint32_t channel);
void obs_canvas_channel_setter_set_channel(obs_view_t *view, uint32_t channel, obs_source_t *source);
void obs_canvas_channel_setter_local(obs_canvas_t *canvas, calldata_t *data);
void obs_canvas_channel_setter_global(calldata_t *data);
uint32_t obs_canvas_channel_setter_view_type(const obs_view_t *view);
void obs_canvas_channel_setter_activate(obs_source_t *source, uint32_t view_type);
void obs_canvas_channel_setter_deactivate(obs_source_t *source, uint32_t view_type);

obs_view_t *obs_canvas_channel_setter_view(obs_canvas_t *canvas)
{
	return &canvas->view;
}

uint32_t obs_canvas_channel_setter_flags(const obs_canvas_t *canvas)
{
	return canvas->flags;
}

void obs_canvas_channel_setter_lock(obs_view_t *view)
{
	obs_view_lock(view);
}

void obs_canvas_channel_setter_unlock(obs_view_t *view)
{
	obs_view_unlock(view);
}

obs_source_t *obs_canvas_channel_setter_get_ref(obs_source_t *source)
{
	return obs_source_get_ref(source);
}

void obs_canvas_channel_setter_release(obs_source_t *source)
{
	obs_source_release(source);
}

obs_source_t *obs_canvas_channel_setter_channel(const obs_view_t *view, uint32_t channel)
{
	return obs_view_channel(view, channel);
}

void obs_canvas_channel_setter_set_channel(obs_view_t *view, uint32_t channel, obs_source_t *source)
{
	obs_view_set_channel(view, channel, source);
}

void obs_canvas_channel_setter_local(obs_canvas_t *canvas, calldata_t *data)
{
	signal_handler_signal(canvas->context.signals, "channel_change", data);
}

void obs_canvas_channel_setter_global(calldata_t *data)
{
	signal_handler_signal(obs->signals, "channel_change", data);
}

uint32_t obs_canvas_channel_setter_view_type(const obs_view_t *view)
{
	return (uint32_t)obs_view_get_type(view);
}

void obs_canvas_channel_setter_activate(obs_source_t *source, uint32_t view_type)
{
	obs_source_activate(source, (enum view_type)view_type);
}

void obs_canvas_channel_setter_deactivate(obs_source_t *source, uint32_t view_type)
{
	obs_source_deactivate(source, (enum view_type)view_type);
}
