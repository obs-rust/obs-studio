#include "libobs/build/libobs.pch.h"

/* obs_source_create_internal(), the creation every public source constructor
 * (obs_source_create(), obs_source_create_private(),
 * obs_source_create_canvas(), obs_source_create_private_with_canvas() and
 * obs_source_create_set_last_ver()) runs. Moved verbatim out of
 * obs-source.c.h (#5994); it is static and reached through the hidden
 * wrapper obs_source_create_internal_entry() (no EXPORT). requires_canvas()
 * is in obs-source-destroy.c.h with obs_source_destroy() (#5998); this file
 * reads the flags through its own copy, mapped onto the original name for
 * the moved code.
 * The hidden steps it calls: obs_source_create_internal_init() (#5986),
 * obs_source_create_internal_finalize() (#5990) and
 * obs_source_init_audio_hotkeys(). */

static inline bool source_create_internal_requires_canvas(const struct obs_source *source)
{
	return source->info.output_flags & OBS_SOURCE_REQUIRES_CANVAS;
}

#define requires_canvas source_create_internal_requires_canvas

bool obs_source_create_internal_init(struct obs_source *source);
void obs_source_create_internal_finalize(struct obs_source *source, obs_canvas_t *canvas);
void obs_source_init_audio_hotkeys(struct obs_source *source);

static obs_source_t *obs_source_create_internal(const char *id, const char *name, const char *uuid,
						obs_data_t *settings, obs_data_t *hotkey_data, bool private,
						uint32_t last_obs_ver, obs_canvas_t *canvas)
{
	struct obs_source *source = bzalloc(sizeof(struct obs_source));

	const struct obs_source_info *info = get_source_info(id);
	if (!info) {
		blog(LOG_ERROR, "Source ID '%s' not found", id);

		source->info.id = bstrdup(id);
		source->owns_info_id = true;
		source->info.unversioned_id = bstrdup(source->info.id);
	} else {
		source->info = *info;

		/* Always mark filters as private so they aren't found by
		 * source enum/search functions.
		 *
		 * XXX: Fix design flaws with filters */
		if (info->type == OBS_SOURCE_TYPE_FILTER)
			private = true;
	}

	source->mute_unmute_key = OBS_INVALID_HOTKEY_PAIR_ID;
	source->monitor_on_off_key = OBS_INVALID_HOTKEY_PAIR_ID;
	source->push_to_mute_key = OBS_INVALID_HOTKEY_ID;
	source->push_to_talk_key = OBS_INVALID_HOTKEY_ID;
	source->last_obs_ver = last_obs_ver;

	if (!obs_source_init_context(source, settings, name, uuid, hotkey_data, private))
		goto fail;

	/* The module's type list names the unversioned id (#5879). */
	if (info)
		source->context.owner = obs_source_get_module(info->unversioned_id);

	if (info) {
		if (info->get_defaults) {
			info->get_defaults(source->context.settings);
		}
		if (info->get_defaults2) {
			info->get_defaults2(info->type_data, source->context.settings);
		}
	}

	if (!obs_source_create_internal_init(source))
		goto fail;

	/* Scenes need canvases, fall back to using default canvas if none provided here. */
	if (requires_canvas(source) && !canvas) {
		blog(LOG_WARNING, "Attempted to add Scene without specifying a canvas! Using default canvas instead.");
		canvas = obs->data.main_canvas;
	}

	if (!private)
		obs_source_init_audio_hotkeys(source);

	/* A plugin may start capture threads from its create callback. */
	source->flags = source->default_flags;
	source->enabled = true;

	/* allow the source to be created even if creation fails so that the
	 * user's data doesn't become lost */
	if (info && info->create) {
		obs_source_t *gpu_previous = obs_gpu_owner_push(source); /* #6087 */
		source->context.data = info->create(source->context.settings, source);
		obs_gpu_owner_pop(gpu_previous);
	}
	if ((!info || info->create) && !source->context.data)
		blog(LOG_ERROR, "Failed to create source '%s'!", name);

	blog(LOG_DEBUG, "%ssource '%s' (%s) created", private ? "private " : "", name, id);

	/* Preserve defaults set by create without racing capture threads when
	 * the defaults have not changed. */
	if (source->flags != source->default_flags)
		source->flags = source->default_flags;

	/* audio deduplication initialization */
	source->audio_is_duplicated = false;

	obs_source_create_internal_finalize(source, canvas);
	if (!private) {
		if (canvas)
			obs_source_dosignal_canvas(source, canvas, "source_create_canvas", NULL);
		if (!canvas || canvas == obs->data.main_canvas)
			obs_source_dosignal(source, "source_create", NULL);
	}

	return source;

fail:
	blog(LOG_ERROR, "obs_source_create failed");
	obs_source_destroy(source);
	return NULL;
}

#undef requires_canvas

obs_source_t *obs_source_create_internal_entry(const char *id, const char *name, const char *uuid, obs_data_t *settings,
					       obs_data_t *hotkey_data, bool private, uint32_t last_obs_ver,
					       obs_canvas_t *canvas);
obs_source_t *obs_source_create_internal_entry(const char *id, const char *name, const char *uuid, obs_data_t *settings,
					       obs_data_t *hotkey_data, bool private, uint32_t last_obs_ver,
					       obs_canvas_t *canvas)
{
	return obs_source_create_internal(id, name, uuid, settings, hotkey_data, private, last_obs_ver, canvas);
}
