#include "libobs/build/libobs.pch.h"

/* The per-source callback steps of obs_source_video_tick() (obs-source.c.h,
 * their only caller): the deferred update and the show, hide, activate and
 * deactivate callbacks with their signals, moved verbatim out of
 * obs-source.c.h (#5842). No longer static: obs-internal.h declares them
 * (hidden, no EXPORT), because this file comes before obs-source.c.h in the
 * unity group. */

void obs_source_deferred_update(obs_source_t *source)
{
	if (source->context.data && source->info.update) {
		long count = os_atomic_load_long(&source->defer_update_count);
		/* Timed for the source profiler (#6085); also in the tick time */
		const uint64_t start = obs_settings_profiler_begin();
		obs_source_t *gpu_previous = obs_gpu_owner_push(source); /* #6087 */
		obs_source_settings_callback_begin(source);
		source->info.update(source->context.data, source->context.settings);
		obs_source_settings_callback_end(source);
		obs_gpu_owner_pop(gpu_previous);
		obs_source_settings_profiler_end(source, SOURCE_PROFILER_SETTINGS_UPDATE, start);
		os_atomic_compare_swap_long(&source->defer_update_count, count, 0);
		obs_source_dosignal(source, "source_update", "update");
	}
}

void activate_source(obs_source_t *source)
{
	if (source->context.data && source->info.activate)
		source->info.activate(source->context.data);
	obs_source_dosignal(source, "source_activate", "activate");
}

void deactivate_source(obs_source_t *source)
{
	if (source->context.data && source->info.deactivate)
		source->info.deactivate(source->context.data);
	obs_source_dosignal(source, "source_deactivate", "deactivate");
}

void show_source(obs_source_t *source)
{
	if (source->context.data && source->info.show)
		source->info.show(source->context.data);
	obs_source_dosignal(source, "source_show", "show");
}

void hide_source(obs_source_t *source)
{
	if (source->context.data && source->info.hide)
		source->info.hide(source->context.data);
	obs_source_dosignal(source, "source_hide", "hide");
}
