#include "libobs/build/libobs.pch.h"

/* obs_source_push_to_enable_signal_changed() (obs-source-push-to-enable.h, no
 * EXPORT; the signal step of obs_source_enable_push_to_mute() and
 * obs_source_enable_push_to_talk(), reached through the push-to-enable field
 * adapter) and the builder it wraps, moved verbatim out of obs-source.c.h
 * (#5899). */

static void source_signal_push_to_changed(obs_source_t *source, const char *signal, bool enabled)
{
	struct calldata data;
	uint8_t stack[128];

	calldata_init_fixed(&data, stack, sizeof(stack));
	calldata_set_ptr(&data, "source", source);
	calldata_set_bool(&data, "enabled", enabled);

	signal_handler_signal(source->context.signals, signal, &data);
}

/* The private seam the setters reach through obs-source-push-to-enable-fields.c.h. */
void obs_source_push_to_enable_signal_changed(obs_source_t *source, const char *signal, bool enabled)
{
	source_signal_push_to_changed(source, signal, enabled);
}
