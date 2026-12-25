#include "libobs/build/libobs.pch.h"

void obs_canvas_rename_source(obs_source_t *source, const char *name)
{
	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(source->canvas);
	if (canvas) {
		struct calldata data;
		struct obs_context_names names;

		obs_context_data_setname_ht(&source->context, name, &canvas->sources, &names);

		calldata_init(&data);
		calldata_set_ptr(&data, "source", source);
		calldata_set_string(&data, "new_name", names.new_name);
		calldata_set_string(&data, "prev_name", names.prev_name);

		signal_handler_signal(source->context.signals, "rename", &data);
		signal_handler_signal(canvas->context.signals, "source_rename", &data);
		if (obs_canvas_rules_global_signals(canvas->flags))
			signal_handler_signal(obs->signals, "source_rename", &data);

		calldata_free(&data);

		obs_canvas_release(canvas);
	}
}
