/******************************************************************************
    Copyright (C) 2025 by Dennis Sädtler <saedtler@twitch.tv>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

/* obs-canvas-rules.h copies the flags and limits it decides on. */
_Static_assert(OBS_CANVAS_RULES_MAIN == MAIN, "MAIN");
_Static_assert(OBS_CANVAS_RULES_ACTIVATE == ACTIVATE, "ACTIVATE");
_Static_assert(OBS_CANVAS_RULES_MIX_AUDIO == MIX_AUDIO, "MIX_AUDIO");
_Static_assert(OBS_CANVAS_RULES_SCENE_REF == SCENE_REF, "SCENE_REF");
_Static_assert(OBS_CANVAS_RULES_EPHEMERAL == EPHEMERAL, "EPHEMERAL");
_Static_assert((OBS_CANVAS_RULES_MAIN | OBS_CANVAS_RULES_ACTIVATE | OBS_CANVAS_RULES_MIX_AUDIO |
		OBS_CANVAS_RULES_SCENE_REF) == (MAIN | PROGRAM),
	       "MAIN | PROGRAM");
_Static_assert(OBS_CANVAS_RULES_FORMAT_NONE == VIDEO_FORMAT_NONE, "VIDEO_FORMAT_NONE");
_Static_assert(OBS_CANVAS_RULES_MAX_CHANNELS == MAX_CHANNELS, "MAX_CHANNELS");

/*** Reference Counting ***/

/*** Internal API ***/

/* Clear mixes attached to canvases */
void obs_free_canvas_mixes(void)
{
	pthread_mutex_lock(&obs->data.canvases_mutex);
	struct obs_context_data *ctx, *tmp;
	HASH_ITER (hh, (struct obs_context_data *)obs->data.canvases, ctx, tmp) {
		obs_canvas_t *canvas = (obs_canvas_t *)ctx;
		obs_canvas_clear_mix(canvas);
	}
	pthread_mutex_unlock(&obs->data.canvases_mutex);
}

void obs_canvas_insert_source(obs_canvas_t *canvas, obs_source_t *source)
{
	if (obs_canvas_rules_holds_scenes(canvas->flags) && obs_source_is_scene(source))
		obs_source_get_ref(source);
	if (source->canvas)
		obs_canvas_remove_source(source);

	source->canvas = obs_canvas_get_weak_canvas(canvas);
	obs_context_data_insert_name(&source->context, &canvas->sources_mutex, &canvas->sources);
	canvas_dosignal_source("source_add", canvas, source);
}

static bool remove_groups_items_cb(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	UNUSED_PARAMETER(scene);

	obs_source_t *source = param;
	if (item->source == source)
		obs_sceneitem_remove(item);

	return true;
}

static bool remove_groups_enum_cb(void *param, obs_source_t *scene_source)
{
	obs_source_t *source = param;
	obs_scene_t *scene = obs_scene_from_source(scene_source);

	obs_scene_enum_items(scene, remove_groups_items_cb, source);
	return true;
}

void obs_canvas_remove_source(obs_source_t *source)
{
	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(source->canvas);
	/* Also when the canvas is gone: obs_free_data() releases the main
	 * canvas before it destroys the sources left alive (#2038). */
	obs_weak_canvas_release(source->canvas);
	if (canvas) {
		obs_context_data_remove_name(&source->context, &canvas->sources_mutex, &canvas->sources);

		/* The source has left the canvas name list, so its wait
		 * mutex is the global source mutex again. Keeping the canvas
		 * mutex here would dangle once the canvas is freed, and the
		 * deferred destroy reads it from the task thread (#2547). */
		if (source->context.mutex == &canvas->sources_mutex)
			source->context.mutex = &obs->data.sources_mutex;

		canvas_dosignal_source("source_remove", canvas, source);
		if (obs_canvas_rules_holds_scenes(canvas->flags) && obs_source_is_scene(source))
			obs_source_release(source);

		/* If source is a group, also remove it from all other scenes in the old canvas */
		if (obs_source_is_group(source))
			obs_canvas_enum_scenes(canvas, remove_groups_enum_cb, source);

		obs_canvas_release(canvas);
	}
	source->canvas = NULL;
}

void obs_canvas_rename_source(obs_source_t *source, const char *name)
{
	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(source->canvas);
	if (canvas) {
		struct calldata data;
		char *prev_name = bstrdup(source->context.name);

		obs_context_data_setname_ht(&source->context, name, &canvas->sources);

		calldata_init(&data);
		calldata_set_ptr(&data, "source", source);
		calldata_set_string(&data, "new_name", source->context.name);
		calldata_set_string(&data, "prev_name", prev_name);

		signal_handler_signal(source->context.signals, "rename", &data);
		signal_handler_signal(canvas->context.signals, "source_rename", &data);
		if (obs_canvas_rules_global_signals(canvas->flags))
			signal_handler_signal(obs->signals, "source_rename", &data);

		calldata_free(&data);
		bfree(prev_name);

		obs_canvas_release(canvas);
	}
}
