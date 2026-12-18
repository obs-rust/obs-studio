#include "libobs/build/libobs-ported-video-tick-callbacks.pch.h"

static bool tick_callback_still_registered(const struct obs_core_data *data, const struct tick_callback *callback)
{
	for (size_t i = 0; i < data->tick_callbacks.num; i++) {
		const struct tick_callback *cur = data->tick_callbacks.array + i;
		if (cur->tick == callback->tick && cur->param == callback->param)
			return true;
	}
	return false;
}

/* A callback may add or remove tick callbacks: the mutex is recursive and
 * this is its own thread. Walking the live array by index would then skip
 * the entry after an insert at 0, or repeat one after an erase below it
 * (#6898), so walk the array as it was when the pass began, and run each
 * entry only if it is still registered when its turn comes. One added during
 * the pass first runs in the next frame. */
void obs_video_tick_callbacks_call(struct obs_core_data *data, float seconds)
{
	struct tick_callback on_stack[32];
	struct tick_callback *pass = on_stack;
	const size_t num = data->tick_callbacks.num;

	if (!num)
		return;
	if (num > OBS_COUNTOF(on_stack))
		pass = bmalloc(num * sizeof(*pass));
	memcpy(pass, data->tick_callbacks.array, num * sizeof(*pass));

	for (size_t i = num; i > 0; i--) {
		const struct tick_callback *callback = pass + (i - 1);
		if (tick_callback_still_registered(data, callback))
			callback->tick(callback->param, seconds);
	}

	if (pass != on_stack)
		bfree(pass);
}
