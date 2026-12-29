/*
Copyright (C) 2015 by Bernd Buschinski <b.buschinski@gmail.com>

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
*/

#include "plugins/linux-jack/build/linux-jack-nix.pch.h"

/**
 * Returns the name of the plugin
 */
static const char *jack_input_getname(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("JACKInput");
}

/**
 * Destroy the plugin object and free all memory
 */
static void jack_destroy(void *vptr)
{
	struct jack_data *data = (struct jack_data *)vptr;

	if (!data)
		return;

	deactivate_jack(data);

	if (data->device)
		bfree(data->device);
	pthread_mutex_destroy(&data->jack_mutex);
	bfree(data);
}

/**
 * Update the input settings
 */
static void jack_update(void *vptr, obs_data_t *settings)
{
	struct jack_data *data = (struct jack_data *)vptr;
	if (!data)
		return;

	const char *new_device;
	bool settings_changed = false;
	bool new_jack_start_server = obs_data_get_bool(settings, "startjack");
	/* The channel-count setting is a small bounded int; obs_data_get_int
	 * returns long long, so name the narrowing here. */
	int new_channel_count = (int)obs_data_get_int(settings, "channels");

	if (new_jack_start_server != data->start_jack_server) {
		data->start_jack_server = new_jack_start_server;
		settings_changed = true;
	}

	if (new_channel_count != data->channels)
		/*
		 * keep "old" channel count  for now,
		 * we need to destroy the correct number of channels
		 */
		settings_changed = true;

	new_device = obs_source_get_name(data->source);
	if (!data->device || strcmp(data->device + sizeof("OBS Studio: ") - 1, new_device) != 0) {
		if (data->device)
			bfree(data->device);
		/* prefix all devices to make it clear that they belong to obs */
		struct dstr device;
		dstr_init(&device);
		dstr_catf(&device, "OBS Studio: %s", new_device);
		data->device = bstrdup(device.array);
		settings_changed = true;
		dstr_free(&device);
	}

	if (settings_changed) {
		deactivate_jack(data);

		data->channels = (uint_fast8_t)new_channel_count;

		if (jack_init(data) != 0) {
			deactivate_jack(data);
		}
	}
}

/**
 * Create the plugin object
 */
static void *jack_create(obs_data_t *settings, obs_source_t *source)
{
	struct jack_data *data = bzalloc(sizeof(struct jack_data));

	pthread_mutex_init(&data->jack_mutex, NULL);
	data->source = source;
	/* Sentinel for "no channel count yet"; uint_fast8_t keeps it as all bits
	 * set, the value the implicit conversion already produced. */
	data->channels = UINT_FAST8_MAX;
	/* The device runs on its own clock: keep its audio in pace with OBS. */
	obs_source_set_async_compensation(source, true);

	jack_update(data, settings);

	if (data->jack_client == NULL) {
		jack_destroy(data);
		return NULL;
	}
	return data;
}

/**
 * Get plugin defaults
 */
static void jack_input_defaults(obs_data_t *settings)
{
	obs_data_set_default_int(settings, "channels", 2);
	obs_data_set_default_bool(settings, "startjack", false);
}

/**
 * Get plugin properties
 */
static obs_properties_t *jack_input_properties(void *unused)
{
	(void)unused;

	obs_properties_t *props = obs_properties_create();

	obs_properties_add_int(props, "channels", obs_module_text("Channels"), 1, 8, 1);
	obs_properties_add_bool(props, "startjack", obs_module_text("StartJACKServer"));

	return props;
}

struct obs_source_info jack_output_capture = {
	.id = "jack_output_capture",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = jack_input_getname,
	.create = jack_create,
	.destroy = jack_destroy,
	.update = jack_update,
	.get_defaults = jack_input_defaults,
	.get_properties = jack_input_properties,
	.icon_type = OBS_ICON_TYPE_AUDIO_OUTPUT,
};

static const char *jack_output_getname(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("JACKOutput");
}

static void jack_output_push_audio(struct jack_output_data *data, const struct audio_data *frames)
{
	if (!data || !frames || frames->frames == 0 || !os_atomic_load_bool(&data->active))
		return;

	const unsigned int ch_count = (unsigned int)data->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS
											: (unsigned int)data->channels;
	for (unsigned int i = 0; i < ch_count; ++i) {
		if (frames->data[i])
			spsc_fifo_write(&data->out_rings[i], (const float *)frames->data[i], (long)frames->frames);
	}
}

static void jack_output_raw_audio2(void *vptr, size_t idx, struct audio_data *frames)
{
	struct jack_output_data *data = (struct jack_output_data *)vptr;
	if (!data || data->use_monitoring || idx != data->mix_idx)
		return;
	jack_output_push_audio(data, frames);
}

static void jack_output_raw_audio_monitoring(void *vptr, struct audio_data *frames)
{
	struct jack_output_data *data = (struct jack_output_data *)vptr;
	if (!data || !data->use_monitoring)
		return;
	jack_output_push_audio(data, frames);
}

static void jack_output_defaults(obs_data_t *settings)
{
	obs_data_set_default_int(settings, "channels", 2);
	obs_data_set_default_bool(settings, "startjack", false);
	obs_data_set_default_bool(settings, "use_monitoring", true);
	obs_data_set_default_int(settings, "mix_idx", 0);
}

static obs_properties_t *jack_output_properties(void *unused)
{
	UNUSED_PARAMETER(unused);
	obs_properties_t *props = obs_properties_create();
	obs_properties_add_int(props, "channels", obs_module_text("Channels"), 1, MAX_AUDIO_CHANNELS, 1);
	obs_properties_add_bool(props, "use_monitoring", obs_module_text("UseMonitoringMix"));
	obs_properties_add_bool(props, "startjack", obs_module_text("StartJACKServer"));
	return props;
}

static void jack_output_update(void *vptr, obs_data_t *settings)
{
	struct jack_output_data *data = (struct jack_output_data *)vptr;
	if (!data)
		return;

	int ch = (int)obs_data_get_int(settings, "channels");
	if (ch < 1)
		ch = 1;
	if (ch > MAX_AUDIO_CHANNELS)
		ch = MAX_AUDIO_CHANNELS;
	data->channels = (uint_fast8_t)ch;
	data->start_jack_server = obs_data_get_bool(settings, "startjack");
	data->use_monitoring = obs_data_get_bool(settings, "use_monitoring");
	int64_t mix = obs_data_get_int(settings, "mix_idx");
	if (mix < 0 || mix >= MAX_AUDIO_MIXES)
		mix = 0;
	data->mix_idx = (size_t)mix;
}

static void *jack_output_create(obs_data_t *settings, obs_output_t *output)
{
	struct jack_output_data *data = bzalloc(sizeof(*data));
	pthread_mutex_init(&data->jack_mutex, NULL);
	data->output = output;
	const char *name = obs_output_get_name(output);
	struct dstr cname;
	dstr_init(&cname);
	dstr_catf(&cname, "OBS Studio Output: %s", name ? name : "JACK");
	data->client_name = bstrdup(cname.array);
	dstr_free(&cname);
	jack_output_update(data, settings);
	return data;
}

static void jack_output_destroy(void *vptr)
{
	struct jack_output_data *data = (struct jack_output_data *)vptr;
	if (!data)
		return;
	deactivate_jack_output(data);
	bfree(data->client_name);
	pthread_mutex_destroy(&data->jack_mutex);
	bfree(data);
}

static bool jack_output_start(void *vptr)
{
	struct jack_output_data *data = (struct jack_output_data *)vptr;
	if (!data)
		return false;
	if (jack_output_init(data) != 0) {
		deactivate_jack_output(data);
		return false;
	}
	/* libobs gives an output only the tracks that it asked for (#8315). */
	if (!data->use_monitoring)
		obs_output_set_mixers(data->output, (size_t)1 << data->mix_idx);
	return obs_output_begin_data_capture(data->output, 0);
}

static void jack_output_stop(void *vptr, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	struct jack_output_data *data = (struct jack_output_data *)vptr;
	if (!data)
		return;
	obs_output_end_data_capture(data->output);
	deactivate_jack_output(data);
}

struct obs_output_info jack_audio_output = {
	.id = "jack_output",
	.flags = OBS_OUTPUT_AUDIO | OBS_OUTPUT_MULTI_TRACK,
	.get_name = jack_output_getname,
	.create = jack_output_create,
	.destroy = jack_output_destroy,
	.start = jack_output_start,
	.stop = jack_output_stop,
	.update = jack_output_update,
	.get_defaults = jack_output_defaults,
	.get_properties = jack_output_properties,
	.raw_audio2 = jack_output_raw_audio2,
	.raw_audio_monitoring = jack_output_raw_audio_monitoring,
};
