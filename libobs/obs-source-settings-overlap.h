#pragma once

/* A source's settings while its deferred update callback runs (#8143).
 *
 * obs_source_deferred_update() hands the source's settings object to the
 * plugin on the graphics thread, and the plugin may write into it. Until the
 * callback returns, other threads leave that object alone:
 *
 * - obs_source_update() and obs_source_reset_settings() collect their change
 *   in settings_pending. It is applied when the callback returns, over what
 *   the callback wrote, so the newer change wins.
 * - obs_source_get_settings() returns a copy with the pending change, made
 *   from settings_snapshot: the object itself could be written to meanwhile.
 *
 * Without an overlap everything works on the object itself. No plugin code
 * runs under settings_mutex. Included by obs-internal.h; inline, because the
 * C and the Rust backend share it. */

static inline void obs_source_settings_copy_defaults(obs_data_t *target, obs_data_t *settings)
{
	/* The default values, as user values of a new object */
	obs_data_t *defaults = obs_data_get_defaults(settings);

	for (obs_data_item_t *item = obs_data_first(defaults); item; obs_data_item_next(&item)) {
		const char *name = obs_data_item_get_name(item);
		if (!obs_data_has_default_value(settings, name))
			continue;

		switch (obs_data_item_gettype(item)) {
		case OBS_DATA_STRING:
			obs_data_set_default_string(target, name, obs_data_item_get_string(item));
			break;
		case OBS_DATA_NUMBER:
			if (obs_data_item_numtype(item) == OBS_DATA_NUM_DOUBLE)
				obs_data_set_default_double(target, name, obs_data_item_get_double(item));
			else
				obs_data_set_default_int(target, name, obs_data_item_get_int(item));
			break;
		case OBS_DATA_BOOLEAN:
			obs_data_set_default_bool(target, name, obs_data_item_get_bool(item));
			break;
		case OBS_DATA_OBJECT: {
			obs_data_t *obj = obs_data_item_get_obj(item);
			obs_data_set_default_obj(target, name, obj);
			obs_data_release(obj);
			break;
		}
		case OBS_DATA_ARRAY: {
			obs_data_array_t *array = obs_data_item_get_array(item);
			obs_data_set_default_array(target, name, array);
			obs_data_array_release(array);
			break;
		}
		case OBS_DATA_NULL:
			break;
		}
	}

	obs_data_release(defaults);
}

static inline obs_data_t *obs_source_settings_copy(obs_data_t *settings)
{
	obs_data_t *copy = obs_data_create();
	obs_source_settings_copy_defaults(copy, settings);
	obs_data_apply(copy, settings);
	return copy;
}

/* Under settings_mutex: whether the callback runs on another thread. In the
 * callback itself the source's settings work as at any other time. */
static inline bool obs_source_settings_overlap(const obs_source_t *source)
{
	return source->settings_snapshot && !pthread_equal(source->settings_thread, pthread_self());
}

/* obs_data_clear(source->context.settings) */
static inline void obs_source_settings_clear(obs_source_t *source)
{
	pthread_mutex_lock(&source->settings_mutex);
	if (obs_source_settings_overlap(source)) {
		obs_data_release(source->settings_pending);
		source->settings_pending = obs_data_create();
		source->settings_pending_clear = true;
		os_atomic_set_bool(&source->settings_waiting, true);
	} else {
		obs_data_clear(source->context.settings);
	}
	pthread_mutex_unlock(&source->settings_mutex);
}

/* obs_data_apply(source->context.settings, settings) */
static inline void obs_source_settings_apply(obs_source_t *source, obs_data_t *settings)
{
	/* The caller changed the source's own object: nothing to merge */
	if (settings == source->context.settings)
		return;

	pthread_mutex_lock(&source->settings_mutex);
	if (obs_source_settings_overlap(source)) {
		if (!source->settings_pending)
			source->settings_pending = obs_data_create();
		obs_data_apply(source->settings_pending, settings);
		os_atomic_set_bool(&source->settings_waiting, true);
	} else {
		obs_data_apply(source->context.settings, settings);
	}
	pthread_mutex_unlock(&source->settings_mutex);
}

/* A new reference to the source's settings, or to a copy while a change waits.
 * Without one this takes no lock: the object is the source's for its life. */
static inline obs_data_t *obs_source_settings_ref(const obs_source_t *source)
{
	pthread_mutex_t *mutex = (pthread_mutex_t *)(uintptr_t)&source->settings_mutex;
	obs_data_t *settings = source->context.settings;

	if (!os_atomic_load_bool(&source->settings_waiting)) {
		obs_data_addref(settings);
		return settings;
	}

	pthread_mutex_lock(mutex);
	if (source->settings_pending && obs_source_settings_overlap(source)) {
		settings = obs_source_settings_copy(source->settings_snapshot);
		if (source->settings_pending_clear)
			obs_data_clear(settings);
		obs_data_apply(settings, source->settings_pending);
	} else {
		obs_data_addref(settings);
	}
	pthread_mutex_unlock(mutex);
	return settings;
}

/* Around the deferred update callback, on the graphics thread */
static inline void obs_source_settings_callback_begin(obs_source_t *source)
{
	pthread_mutex_lock(&source->settings_mutex);
	source->settings_snapshot = obs_source_settings_copy(source->context.settings);
	source->settings_thread = pthread_self();
	pthread_mutex_unlock(&source->settings_mutex);
}

static inline void obs_source_settings_callback_end(obs_source_t *source)
{
	pthread_mutex_lock(&source->settings_mutex);
	if (source->settings_pending_clear)
		obs_data_clear(source->context.settings);
	obs_data_apply(source->context.settings, source->settings_pending);

	obs_data_release(source->settings_pending);
	obs_data_release(source->settings_snapshot);
	source->settings_pending = NULL;
	source->settings_pending_clear = false;
	os_atomic_set_bool(&source->settings_waiting, false);
	source->settings_snapshot = NULL;
	pthread_mutex_unlock(&source->settings_mutex);
}
