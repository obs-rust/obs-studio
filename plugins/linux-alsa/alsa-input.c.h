/*
Copyright (C) 2015. Guillermo A. Amaral B. <g@maral.me>

Based on Pulse Input plugin by Leonhard Oelke.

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

#include "plugins/linux-alsa/build/linux-alsa-nix.pch.h"

#define blog(level, msg, ...) blog(level, "alsa-input: " msg, ##__VA_ARGS__)

#define NSEC_PER_SEC 1000000000LL
#define NSEC_PER_MSEC 1000000L
#define STARTUP_TIMEOUT_NS (500 * NSEC_PER_MSEC)
#define REOPEN_TIMEOUT 1000UL
#define SHUTDOWN_ON_DEACTIVATE false

struct alsa_data {
	obs_source_t *source;
#if SHUTDOWN_ON_DEACTIVATE
	bool active;
#endif

	/* user settings */
	char *device;
	bool legacy_rw;

	/* pthread */
	pthread_t listen_thread;
	pthread_t reopen_thread;
	os_event_t *abort_event;
	volatile bool listen;
	volatile bool reopen;
	volatile bool shutdown;

	/* alsa */
	snd_pcm_t *handle;
	snd_pcm_access_t access;
	snd_pcm_format_t format;
	snd_pcm_uframes_t period_size;

	unsigned int channels;
	unsigned int rate;
	unsigned int sample_size;
	uint8_t *buffer;
	/* S24_3LE only: the samples of buffer widened to S32, what OBS gets */
	int32_t *buffer32;
	/* Lazily allocated scratch buffer for strided/non-contiguous mmap areas. */
	uint8_t *mmap_scratch;
	size_t mmap_scratch_size;
	uint64_t first_ts;
};

static const char *alsa_get_name(void *);
static bool alsa_devices_changed(obs_properties_t *props, obs_property_t *p, obs_data_t *settings);
static obs_properties_t *alsa_get_properties(void *);
static void *alsa_create(obs_data_t *, obs_source_t *);
static void alsa_destroy(void *);
#if SHUTDOWN_ON_DEACTIVATE
static void alsa_activate(void *);
static void alsa_deactivate(void *);
#endif
static void alsa_get_defaults(obs_data_t *);
static void alsa_update(void *, obs_data_t *);

struct obs_source_info alsa_input_capture = {
	.id = "alsa_input_capture",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.create = alsa_create,
	.destroy = alsa_destroy,
#if SHUTDOWN_ON_DEACTIVATE
	.activate = alsa_activate,
	.deactivate = alsa_deactivate,
#endif
	.update = alsa_update,
	.get_defaults = alsa_get_defaults,
	.get_name = alsa_get_name,
	.get_properties = alsa_get_properties,
	.icon_type = OBS_ICON_TYPE_AUDIO_INPUT,
};

static bool _alsa_try_open(struct alsa_data *);
static bool _alsa_open(struct alsa_data *);
static void _alsa_close(struct alsa_data *);
static bool _alsa_configure(struct alsa_data *);
static void _alsa_start_reopen(struct alsa_data *);
static void _alsa_stop_reopen(struct alsa_data *);
static void *_alsa_listen(void *);
static bool _alsa_listen_reopen(struct alsa_data *, int);
static void *_alsa_reopen(void *);

static enum audio_format _alsa_to_obs_audio_format(snd_pcm_format_t, snd_pcm_access_t);
static void _alsa_s24_3le_to_s32(const uint8_t *src, int32_t *dst, size_t samples);
static enum speaker_layout _alsa_channels_to_obs_speakers(unsigned int);

/*****************************************************************************/

void *alsa_create(obs_data_t *settings, obs_source_t *source)
{
	struct alsa_data *data = bzalloc(sizeof(struct alsa_data));

	data->source = source;
	/* The device runs on its own clock: keep its audio in pace with OBS. */
	obs_source_set_async_compensation(source, true);
#if SHUTDOWN_ON_DEACTIVATE
	data->active = false;
#endif
	data->buffer = NULL;
	data->device = NULL;
	data->first_ts = 0;
	data->handle = NULL;
	data->listen = false;
	data->reopen = false;
	data->shutdown = false;
	data->listen_thread = 0;
	data->reopen_thread = 0;

	const char *device = obs_data_get_string(settings, "device_id");

	if (strcmp(device, "__custom__") == 0)
		device = obs_data_get_string(settings, "custom_pcm");

	data->device = bstrdup(device);
	data->rate = (uint32_t)obs_data_get_int(settings, "rate");
	data->legacy_rw = obs_data_get_bool(settings, "legacy_rw");

	if (os_event_init(&data->abort_event, OS_EVENT_TYPE_MANUAL) != 0) {
		blog(LOG_ERROR, "Abort event creation failed!");
		goto cleanup;
	}

#if !SHUTDOWN_ON_DEACTIVATE
	_alsa_try_open(data);
#endif
	return data;

cleanup:
	if (data->device)
		bfree(data->device);

	bfree(data);
	return NULL;
}

void alsa_destroy(void *vptr)
{
	struct alsa_data *data = vptr;

	os_atomic_set_bool(&data->shutdown, true);

	/* A device that could not be opened leaves a reopen thread waiting on
	 * abort_event: end it before the event and data are freed. */
	_alsa_stop_reopen(data);

	/* Also without a handle: the capture thread may be reopening a device
	 * that went away (#2924). */
	_alsa_close(data);

	os_event_destroy(data->abort_event);
	bfree(data->device);
	bfree(data);
}

#if SHUTDOWN_ON_DEACTIVATE
void alsa_activate(void *vptr)
{
	struct alsa_data *data = vptr;

	data->active = true;
	_alsa_try_open(data);
}

void alsa_deactivate(void *vptr)
{
	struct alsa_data *data = vptr;

	_alsa_stop_reopen(data);
	_alsa_close(data);
	data->active = false;
}
#endif

void alsa_update(void *vptr, obs_data_t *settings)
{
	struct alsa_data *data = vptr;
	const char *device;
	unsigned int rate;
	bool reset = false;

	device = obs_data_get_string(settings, "device_id");

	if (strcmp(device, "__custom__") == 0)
		device = obs_data_get_string(settings, "custom_pcm");

	rate = (uint32_t)obs_data_get_int(settings, "rate");
	const bool legacy_rw = obs_data_get_bool(settings, "legacy_rw");

	if (strcmp(data->device, device) != 0 || data->rate != rate || data->legacy_rw != legacy_rw) {
		/* The capture and reopen threads read the device and the rate:
		 * stop both before either changes (#2924). */
		_alsa_stop_reopen(data);
		_alsa_close(data);

		if (strcmp(data->device, device) != 0) {
			bfree(data->device);
			data->device = bstrdup(device);
		}
		data->rate = rate;
		data->legacy_rw = legacy_rw;
		reset = true;
	}

#if SHUTDOWN_ON_DEACTIVATE
	if (data->active && !data->handle)
		_alsa_try_open(data);
#else
	if (reset)
		_alsa_try_open(data);
#endif
}

const char *alsa_get_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("AlsaInput");
}

void alsa_get_defaults(obs_data_t *settings)
{
	obs_data_set_default_string(settings, "device_id", "default");
	obs_data_set_default_string(settings, "custom_pcm", "default");
	obs_data_set_default_int(settings, "rate", 44100);
	obs_data_set_default_bool(settings, "legacy_rw", false);
}

static bool alsa_devices_changed(obs_properties_t *props, obs_property_t *p, obs_data_t *settings)
{
	UNUSED_PARAMETER(p);
	bool visible = false;
	const char *device_id = obs_data_get_string(settings, "device_id");

	if (strcmp(device_id, "__custom__") == 0)
		visible = true;

	obs_property_t *custom_pcm = obs_properties_get(props, "custom_pcm");

	obs_property_set_visible(custom_pcm, visible);
	obs_property_modified(custom_pcm, settings);

	return true;
}

obs_properties_t *alsa_get_properties(void *unused)
{
	void **hints;
	void **hint;
	char *name = NULL;
	char *descr = NULL;
	char *io = NULL;
	char *descr_i;
	obs_properties_t *props;
	obs_property_t *devices;
	obs_property_t *rate;

	UNUSED_PARAMETER(unused);

	props = obs_properties_create();

	devices = obs_properties_add_list(props, "device_id", obs_module_text("Device"), OBS_COMBO_TYPE_LIST,
					  OBS_COMBO_FORMAT_STRING);

	obs_property_list_add_string(devices, obs_module_text("Default"), "default");

	obs_properties_add_text(props, "custom_pcm", obs_module_text("PCM"), OBS_TEXT_DEFAULT);

	rate = obs_properties_add_list(props, "rate", obs_module_text("Rate"), OBS_COMBO_TYPE_LIST,
				       OBS_COMBO_FORMAT_INT);

	obs_property_set_modified_callback(devices, alsa_devices_changed);

	obs_property_list_add_int(rate, "32000 Hz", 32000);
	obs_property_list_add_int(rate, "44100 Hz", 44100);
	obs_property_list_add_int(rate, "48000 Hz", 48000);

	if (snd_device_name_hint(-1, "pcm", &hints) < 0)
		return props;

	hint = hints;
	while (*hint != NULL) {
		/* check if we're dealing with an Input */
		io = snd_device_name_get_hint(*hint, "IOID");
		if (io != NULL && strcmp(io, "Input") != 0)
			goto next;

		name = snd_device_name_get_hint(*hint, "NAME");
		if (name == NULL || strstr(name, "front:") == NULL)
			goto next;

		descr = snd_device_name_get_hint(*hint, "DESC");
		if (!descr)
			goto next;

		descr_i = descr;
		while (*descr_i) {
			if (*descr_i == '\n') {
				*descr_i = '\0';
				break;
			} else
				++descr_i;
		}

		obs_property_list_add_string(devices, descr, name);

	next:
		if (name != NULL) {
			free(name);
			name = NULL;
		}

		if (descr != NULL) {
			free(descr);
			descr = NULL;
		}

		if (io != NULL) {
			free(io);
			io = NULL;
		}

		++hint;
	}
	obs_property_list_add_string(devices, obs_module_text("Custom"), "__custom__");

	snd_device_name_free_hint(hints);

	return props;
}

/*****************************************************************************/

bool _alsa_try_open(struct alsa_data *data)
{
	_alsa_stop_reopen(data);

	if (os_atomic_load_bool(&data->shutdown))
		return false;

	if (_alsa_open(data))
		return true;

	_alsa_start_reopen(data);

	return false;
}

bool _alsa_open(struct alsa_data *data)
{
	if (os_atomic_load_bool(&data->shutdown))
		return false;

	pthread_attr_t attr;
	int err;

	err = snd_pcm_open(&data->handle, data->device, SND_PCM_STREAM_CAPTURE, 0);
	if (err < 0) {
		blog(LOG_ERROR, "Failed to open '%s': %s", data->device, snd_strerror(err));
		return false;
	}

	if (!_alsa_configure(data))
		goto cleanup;

	if (snd_pcm_state(data->handle) != SND_PCM_STATE_PREPARED) {
		blog(LOG_ERROR, "Device not prepared: '%s'", data->device);
		goto cleanup;
	}

	/* start listening */

	err = snd_pcm_start(data->handle);
	if (err < 0) {
		blog(LOG_ERROR, "Failed to start '%s': %s", data->device, snd_strerror(err));
		goto cleanup;
	}

	/* create capture thread */

	pthread_attr_init(&attr);
	pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_JOINABLE);

	os_atomic_set_bool(&data->listen, true);
	err = pthread_create(&data->listen_thread, &attr, _alsa_listen, data);
	if (err) {
		os_atomic_set_bool(&data->listen, false);
		pthread_attr_destroy(&attr);
		blog(LOG_ERROR, "Failed to create capture thread for device '%s'.", data->device);
		goto cleanup;
	}

	pthread_attr_destroy(&attr);
	return true;

cleanup:
	_alsa_close(data);
	return false;
}

void _alsa_close(struct alsa_data *data)
{
	if (data->listen_thread) {
		os_atomic_set_bool(&data->listen, false);
		pthread_join(data->listen_thread, NULL);
		data->listen_thread = 0;
	}

	if (data->handle) {
		snd_pcm_drop(data->handle);
		snd_pcm_close(data->handle);
		data->handle = NULL;
	}

	if (data->buffer) {
		bfree(data->buffer);
		data->buffer = NULL;
	}

	if (data->buffer32) {
		bfree(data->buffer32);
		data->buffer32 = NULL;
	}

	if (data->mmap_scratch) {
		bfree(data->mmap_scratch);
		data->mmap_scratch = NULL;
		data->mmap_scratch_size = 0;
	}
}

bool _alsa_configure(struct alsa_data *data)
{
	snd_pcm_hw_params_t *hwparams;
	int err;
	int dir;

	snd_pcm_hw_params_alloca(&hwparams);

	err = snd_pcm_hw_params_any(data->handle, hwparams);
	if (err < 0) {
		blog(LOG_ERROR, "snd_pcm_hw_params_any failed: %s", snd_strerror(err));
		return false;
	}

	const bool allow_mmap = !data->legacy_rw && (snd_pcm_type(data->handle) != SND_PCM_TYPE_NULL);
	static const snd_pcm_access_t accesses[3] = {
		SND_PCM_ACCESS_MMAP_INTERLEAVED,
		SND_PCM_ACCESS_MMAP_NONINTERLEAVED,
		SND_PCM_ACCESS_RW_INTERLEAVED,
	};
	bool access_found = false;
	for (size_t i = allow_mmap ? 0 : 2; i < 3; ++i) {
		err = snd_pcm_hw_params_set_access(data->handle, hwparams, accesses[i]);
		if (err == 0) {
			data->access = accesses[i];
			access_found = true;
			break;
		}
	}
	if (!access_found) {
		blog(LOG_ERROR, "snd_pcm_hw_params_set_access failed: %s", snd_strerror(err));
		return false;
	}
	blog(LOG_INFO, "PCM '%s' access set to %s", data->device, snd_pcm_access_name(data->access));

	/* Highest resolution first. Devices with no plug layer (hw:, and front:
	 * on USB audio) often offer only S24_3LE and S16_LE; S24_3LE is
	 * widened to S32 for OBS, which has no packed 24-bit format. */
#define FORMAT_SIZE 5
	snd_pcm_format_t formats[FORMAT_SIZE] = {SND_PCM_FORMAT_S32_LE, SND_PCM_FORMAT_FLOAT_LE, SND_PCM_FORMAT_S24_3LE,
						 SND_PCM_FORMAT_S16_LE, SND_PCM_FORMAT_U8};
	bool format_found = false;
	for (int i = 0; i < FORMAT_SIZE; ++i) {
		data->format = formats[i];
		err = snd_pcm_hw_params_test_format(data->handle, hwparams, data->format);
		if (err == 0) {
			format_found = true;
			break;
		}
	}
#undef FORMAT_SIZE
	if (!format_found) {
		blog(LOG_ERROR, "device doesnt support any OBS formats");
		return false;
	}
	err = snd_pcm_hw_params_set_format(data->handle, hwparams, data->format);
	if (err < 0) {
		blog(LOG_ERROR, "snd_pcm_hw_params_set_format failed: %s", snd_strerror(err));
		return false;
	}
	blog(LOG_INFO, "PCM '%s' format set to %s", data->device, snd_pcm_format_name(data->format));

	err = snd_pcm_hw_params_set_rate_near(data->handle, hwparams, &data->rate, 0);
	if (err < 0) {
		blog(LOG_ERROR, "snd_pcm_hw_params_set_rate_near failed: %s", snd_strerror(err));
		return false;
	}
	blog(LOG_INFO, "PCM '%s' rate set to %d", data->device, data->rate);

	err = snd_pcm_hw_params_get_channels(hwparams, &data->channels);
	if (err < 0)
		data->channels = 2;

	err = snd_pcm_hw_params_set_channels_near(data->handle, hwparams, &data->channels);
	if (err < 0) {
		blog(LOG_ERROR, "snd_pcm_hw_params_set_channels_near failed: %s", snd_strerror(err));
		return false;
	}
	blog(LOG_INFO, "PCM '%s' channels set to %d", data->device, data->channels);

	err = snd_pcm_hw_params(data->handle, hwparams);
	if (err < 0) {
		blog(LOG_ERROR, "snd_pcm_hw_params failed: %s", snd_strerror(err));
		return false;
	}

	err = snd_pcm_hw_params_get_period_size(hwparams, &data->period_size, &dir);
	if (err < 0) {
		blog(LOG_ERROR, "snd_pcm_hw_params_get_period_size failed: %s", snd_strerror(err));
		return false;
	}

	data->sample_size = data->channels * (uint32_t)snd_pcm_format_physical_width(data->format) / 8;

	if (data->buffer) {
		bfree(data->buffer);
		data->buffer = NULL;
	}
	if (data->access == SND_PCM_ACCESS_RW_INTERLEAVED)
		data->buffer = bzalloc(data->period_size * data->sample_size);

	if (data->buffer32)
		bfree(data->buffer32);
	data->buffer32 = NULL;
	if (data->format == SND_PCM_FORMAT_S24_3LE)
		data->buffer32 = bzalloc(data->period_size * data->channels * sizeof(int32_t));

	if (data->mmap_scratch) {
		bfree(data->mmap_scratch);
		data->mmap_scratch = NULL;
		data->mmap_scratch_size = 0;
	}

	return true;
}

void _alsa_start_reopen(struct alsa_data *data)
{
	if (os_atomic_load_bool(&data->shutdown))
		return;

	pthread_attr_t attr;
	int err;

	if (os_atomic_load_bool(&data->reopen))
		return;

	pthread_attr_init(&attr);
	pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_JOINABLE);

	err = pthread_create(&data->reopen_thread, &attr, _alsa_reopen, data);
	if (err) {
		blog(LOG_ERROR, "Failed to create reopen thread for device '%s'.", data->device);
	}

	pthread_attr_destroy(&attr);
}

void _alsa_stop_reopen(struct alsa_data *data)
{
	if (data->reopen_thread) {
		/* Also when the thread has not set data->reopen yet: the event
		 * stays signalled until the reset below, so its first wait
		 * returns at once. */
		os_event_signal(data->abort_event);
		pthread_join(data->reopen_thread, NULL);
		data->reopen_thread = 0;
	}

	os_event_reset(data->abort_event);
}

/* What OBS gets from the open device: its buffer, format, speakers and rate
 * (again after the device was opened again). */
static void _alsa_prepare_out(struct alsa_data *data, struct obs_source_audio *out)
{
	memset(out, 0, sizeof(*out));
	out->data[0] = data->buffer32 ? (uint8_t *)data->buffer32 : data->buffer;
	out->format = _alsa_to_obs_audio_format(data->format, data->access);
	out->speakers = _alsa_channels_to_obs_speakers(data->channels);
	out->samples_per_sec = data->rate;
}

/* Returns false when the capture thread must end. */
static bool _alsa_mmap_recover(struct alsa_data *data, struct obs_source_audio *out, int err)
{
	int rec = snd_pcm_recover(data->handle, err, 0);
	if (rec < 0 && rec != -EAGAIN) {
		if (!_alsa_listen_reopen(data, rec))
			return false;
		_alsa_prepare_out(data, out);
	}
	return true;
}

static inline int32_t _alsa_s24_3le_sample_to_s32(const uint8_t *src)
{
	return (int32_t)(((uint32_t)src[0] << 8) | ((uint32_t)src[1] << 16) | ((uint32_t)src[2] << 24));
}

static bool _alsa_ensure_mmap_scratch(struct alsa_data *data, size_t needed)
{
	if (needed <= data->mmap_scratch_size)
		return true;
	uint8_t *buf = data->mmap_scratch ? brealloc(data->mmap_scratch, needed) : bmalloc(needed);
	if (!buf)
		return false;
	data->mmap_scratch = buf;
	data->mmap_scratch_size = needed;
	return true;
}

static bool _alsa_mmap_areas_valid(const snd_pcm_channel_area_t *areas, unsigned int ch_count,
				   unsigned int physical_width)
{
	if (!areas || ch_count == 0 || physical_width == 0 || (physical_width % 8) != 0)
		return false;
	for (unsigned int ch = 0; ch < ch_count; ++ch) {
		if (!areas[ch].addr || (areas[ch].first % 8) != 0 || (areas[ch].step % 8) != 0 ||
		    areas[ch].step < physical_width)
			return false;
	}
	return true;
}

static bool _alsa_mmap_interleaved_is_packed(const snd_pcm_channel_area_t *areas, unsigned int channels,
					     unsigned int physical_width)
{
	const size_t expected_step = (size_t)channels * (size_t)physical_width;
	if ((size_t)areas[0].step != expected_step)
		return false;
	for (unsigned int ch = 0; ch < channels; ++ch) {
		if (areas[ch].addr != areas[0].addr)
			return false;
		if (areas[ch].step != areas[0].step)
			return false;
		if ((size_t)areas[ch].first != (size_t)areas[0].first + (size_t)ch * (size_t)physical_width)
			return false;
	}
	return true;
}

static bool _alsa_mmap_noninterleaved_is_packed(const snd_pcm_channel_area_t *areas, unsigned int ch_count,
						unsigned int physical_width)
{
	for (unsigned int ch = 0; ch < ch_count; ++ch) {
		if (areas[ch].step != physical_width)
			return false;
	}
	return true;
}

static bool _alsa_listen_mmap_step(struct alsa_data *data, struct obs_source_audio *out)
{
	/* After an overrun snd_pcm_recover() leaves the device prepared. Only
	 * snd_pcm_readi() starts it by itself, mmap capture does not (#6718). */
	if (snd_pcm_state(data->handle) == SND_PCM_STATE_PREPARED) {
		int start_res = snd_pcm_start(data->handle);
		if (start_res < 0)
			return _alsa_mmap_recover(data, out, start_res);
	}

	snd_pcm_sframes_t avail = snd_pcm_avail_update(data->handle);
	if (avail < 0)
		return _alsa_mmap_recover(data, out, (int)avail);
	if (avail == 0) {
		int wait_res = snd_pcm_wait(data->handle, 100);
		if (wait_res < 0 && wait_res != -EAGAIN)
			return _alsa_mmap_recover(data, out, wait_res);
		return true;
	}

	const snd_pcm_channel_area_t *areas = NULL;
	snd_pcm_uframes_t offset = 0;
	snd_pcm_uframes_t frames = (snd_pcm_uframes_t)avail;
	if (frames > data->period_size)
		frames = data->period_size;

	int err = snd_pcm_mmap_begin(data->handle, &areas, &offset, &frames);
	if (err < 0)
		return _alsa_mmap_recover(data, out, err);

	if (frames > data->period_size)
		frames = data->period_size;

	if (frames > 0) {
		const int phys_bits = snd_pcm_format_physical_width(data->format);
		const unsigned int physical_width = phys_bits > 0 ? (unsigned int)phys_bits : 0;
		const size_t sample_bytes = (size_t)physical_width / 8;
		bool ready = false;

		if (data->access == SND_PCM_ACCESS_MMAP_INTERLEAVED) {
			if (_alsa_mmap_areas_valid(areas, data->channels, physical_width)) {
				if (_alsa_mmap_interleaved_is_packed(areas, data->channels, physical_width)) {
					const size_t byte_off = (size_t)areas[0].first / 8 +
								(size_t)offset * ((size_t)areas[0].step / 8);
					uint8_t *src = (uint8_t *)areas[0].addr + byte_off;
					if (data->buffer32) {
						_alsa_s24_3le_to_s32(src, data->buffer32,
								     (size_t)frames * data->channels);
						out->data[0] = (uint8_t *)data->buffer32;
					} else {
						out->data[0] = src;
					}
					ready = true;
				} else if (data->buffer32) {
					int32_t *dst = data->buffer32;
					for (snd_pcm_uframes_t f = 0; f < frames; ++f) {
						for (unsigned int ch = 0; ch < data->channels; ++ch) {
							const size_t first_bytes = (size_t)areas[ch].first / 8;
							const size_t step_bytes = (size_t)areas[ch].step / 8;
							const uint8_t *src = (const uint8_t *)areas[ch].addr +
									     first_bytes +
									     ((size_t)offset + (size_t)f) * step_bytes;
							*dst++ = _alsa_s24_3le_sample_to_s32(src);
						}
					}
					out->data[0] = (uint8_t *)data->buffer32;
					ready = true;
				} else {
					const size_t needed = (size_t)frames * (size_t)data->channels * sample_bytes;
					if (_alsa_ensure_mmap_scratch(data, needed)) {
						uint8_t *dst = data->mmap_scratch;
						for (snd_pcm_uframes_t f = 0; f < frames; ++f) {
							for (unsigned int ch = 0; ch < data->channels; ++ch) {
								const size_t first_bytes = (size_t)areas[ch].first / 8;
								const size_t step_bytes = (size_t)areas[ch].step / 8;
								const uint8_t *src =
									(const uint8_t *)areas[ch].addr + first_bytes +
									((size_t)offset + (size_t)f) * step_bytes;
								memcpy(dst, src, sample_bytes);
								dst += sample_bytes;
							}
						}
						out->data[0] = data->mmap_scratch;
						ready = true;
					}
				}
			}
		} else {
			const unsigned int ch_count = data->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS
											  : data->channels;
			if (_alsa_mmap_areas_valid(areas, ch_count, physical_width)) {
				if (_alsa_mmap_noninterleaved_is_packed(areas, ch_count, physical_width)) {
					for (unsigned int ch = 0; ch < ch_count; ++ch) {
						const size_t byte_off = (size_t)areas[ch].first / 8 +
									(size_t)offset * ((size_t)areas[ch].step / 8);
						uint8_t *src = (uint8_t *)areas[ch].addr + byte_off;
						if (data->buffer32) {
							int32_t *plane_dst =
								data->buffer32 + (size_t)ch * (size_t)data->period_size;
							_alsa_s24_3le_to_s32(src, plane_dst, (size_t)frames);
							out->data[ch] = (uint8_t *)plane_dst;
						} else {
							out->data[ch] = src;
						}
					}
					ready = true;
				} else if (data->buffer32) {
					for (unsigned int ch = 0; ch < ch_count; ++ch) {
						const size_t first_bytes = (size_t)areas[ch].first / 8;
						const size_t step_bytes = (size_t)areas[ch].step / 8;
						const uint8_t *ch_base = (const uint8_t *)areas[ch].addr + first_bytes +
									 (size_t)offset * step_bytes;
						int32_t *plane_dst =
							data->buffer32 + (size_t)ch * (size_t)data->period_size;
						for (snd_pcm_uframes_t f = 0; f < frames; ++f) {
							plane_dst[f] = _alsa_s24_3le_sample_to_s32(
								ch_base + (size_t)f * step_bytes);
						}
						out->data[ch] = (uint8_t *)plane_dst;
					}
					ready = true;
				} else {
					const size_t plane_bytes = (size_t)frames * sample_bytes;
					const size_t needed = (size_t)ch_count * plane_bytes;
					if (_alsa_ensure_mmap_scratch(data, needed)) {
						for (unsigned int ch = 0; ch < ch_count; ++ch) {
							const size_t first_bytes = (size_t)areas[ch].first / 8;
							const size_t step_bytes = (size_t)areas[ch].step / 8;
							const uint8_t *ch_base = (const uint8_t *)areas[ch].addr +
										 first_bytes +
										 (size_t)offset * step_bytes;
							uint8_t *plane_dst =
								data->mmap_scratch + (size_t)ch * plane_bytes;
							if (step_bytes == sample_bytes) {
								memcpy(plane_dst, ch_base, plane_bytes);
							} else {
								uint8_t *dst = plane_dst;
								for (snd_pcm_uframes_t f = 0; f < frames; ++f) {
									memcpy(dst, ch_base + (size_t)f * step_bytes,
									       sample_bytes);
									dst += sample_bytes;
								}
							}
							out->data[ch] = plane_dst;
						}
						ready = true;
					}
				}
			}
		}

		if (ready) {
			/* Account for the full queued backlog before committing frames so
			 * back-to-back drained periods receive spaced timestamps (#8113). */
			const uint64_t queued_frames = (uint64_t)avail > (uint64_t)frames ? (uint64_t)avail
											  : (uint64_t)frames;
			out->frames = (uint32_t)frames;
			out->timestamp = os_gettime_ns() - util_mul_div64(queued_frames, NSEC_PER_SEC, data->rate);

			if (!data->first_ts)
				data->first_ts = out->timestamp + STARTUP_TIMEOUT_NS;

			if (out->timestamp > data->first_ts)
				obs_source_output_audio(data->source, out);
		}
	}

	snd_pcm_sframes_t committed = snd_pcm_mmap_commit(data->handle, offset, frames);
	if (committed < 0)
		return _alsa_mmap_recover(data, out, (int)committed);
	return true;
}

void *_alsa_listen(void *attr)
{
	struct alsa_data *data = attr;
	struct obs_source_audio out;

	blog(LOG_DEBUG, "Capture thread started.");

	_alsa_prepare_out(data, &out);

	while (os_atomic_load_bool(&data->listen)) {
		if (data->access == SND_PCM_ACCESS_MMAP_INTERLEAVED ||
		    data->access == SND_PCM_ACCESS_MMAP_NONINTERLEAVED) {
			if (!_alsa_listen_mmap_step(data, &out))
				break;
			continue;
		}

		snd_pcm_sframes_t frames = snd_pcm_readi(data->handle, data->buffer, data->period_size);

		if (!os_atomic_load_bool(&data->listen))
			break;

		if (frames <= 0) {
			frames = snd_pcm_recover(data->handle, (int)frames, 0);
			if (frames < 0 && frames != -EAGAIN) {
				/* Not recoverable in place, as a USB device that
				 * was unplugged (-ENODEV, #2924). */
				if (!_alsa_listen_reopen(data, (int)frames))
					break;
				_alsa_prepare_out(data, &out);
				continue;
			}
			if (frames <= 0) {
				snd_pcm_wait(data->handle, 100);
				continue;
			}
		}

		if (data->buffer32)
			_alsa_s24_3le_to_s32(data->buffer, data->buffer32, (size_t)frames * data->channels);

		out.frames = (uint32_t)frames;
		out.timestamp = os_gettime_ns() - util_mul_div64((uint64_t)frames, NSEC_PER_SEC, data->rate);

		if (!data->first_ts)
			data->first_ts = out.timestamp + STARTUP_TIMEOUT_NS;

		if (out.timestamp > data->first_ts)
			obs_source_output_audio(data->source, &out);
	}

	blog(LOG_DEBUG, "Capture thread is about to exit.");

	pthread_exit(NULL);
	return NULL;
}

/* Waits up to ms on the capture thread, in 10 ms steps so that
 * _alsa_close() (which clears listen, then joins) does not wait for it.
 * Returns whether the source still listens. */
static bool _alsa_listen_wait(struct alsa_data *data, unsigned long ms)
{
	for (unsigned long waited = 0; waited < ms; waited += 10) {
		if (!os_atomic_load_bool(&data->listen))
			return false;
		os_sleep_ms(10);
	}
	return os_atomic_load_bool(&data->listen);
}

/* Opens, configures and starts the device again on the capture thread. The
 * attempts while the device is away log only at debug level. */
static bool _alsa_listen_open(struct alsa_data *data)
{
	int err = snd_pcm_open(&data->handle, data->device, SND_PCM_STREAM_CAPTURE, 0);
	if (err < 0) {
		blog(LOG_DEBUG, "Device '%s' is still away: %s", data->device, snd_strerror(err));
		data->handle = NULL;
		return false;
	}

	if (_alsa_configure(data) && snd_pcm_state(data->handle) == SND_PCM_STATE_PREPARED &&
	    snd_pcm_start(data->handle) >= 0)
		return true;

	snd_pcm_close(data->handle);
	data->handle = NULL;
	return false;
}

/*
 * The device failed in a way snd_pcm_recover() cannot mend, as a USB device
 * that was unplugged (-ENODEV): its handle never works again, and the device
 * that comes back is a new PCM (#2924). Close the handle and open the device
 * again after a growing delay (1 s, up to 5 s, as _alsa_reopen()) until it
 * captures or the source stops listening. Runs on the capture thread, which
 * owns the handle and the buffers until _alsa_close() joins it.
 *
 * Returns true with the device open and started again, false when the source
 * stopped listening (data->handle is then NULL).
 */
static bool _alsa_listen_reopen(struct alsa_data *data, int err)
{
	unsigned long timeout = REOPEN_TIMEOUT;

	blog(LOG_WARNING, "Device '%s' failed: %s; opening it again until it works", data->device, snd_strerror(err));

	snd_pcm_close(data->handle);
	data->handle = NULL;

	for (;;) {
		if (!_alsa_listen_wait(data, timeout))
			return false;
		if (_alsa_listen_open(data)) {
			blog(LOG_INFO, "Device '%s' captures again", data->device);
			return true;
		}
		if (timeout < (REOPEN_TIMEOUT * 5))
			timeout += REOPEN_TIMEOUT;
	}
}

void *_alsa_reopen(void *attr)
{
	struct alsa_data *data = attr;
	unsigned long timeout = REOPEN_TIMEOUT;

	blog(LOG_DEBUG, "Reopen thread started.");

	os_atomic_set_bool(&data->reopen, true);

	while (os_event_timedwait(data->abort_event, timeout) == ETIMEDOUT) {
		if (_alsa_open(data))
			break;

		if (timeout < (REOPEN_TIMEOUT * 5))
			timeout += REOPEN_TIMEOUT;
	}

	os_atomic_set_bool(&data->reopen, false);

	blog(LOG_DEBUG, "Reopen thread is about to exit.");

	pthread_exit(NULL);
	return NULL;
}

/* Widens packed little-endian 24-bit samples to S32: the 24 bits go into the
 * high bytes, so full scale stays full scale and the sign is kept. */
void _alsa_s24_3le_to_s32(const uint8_t *src, int32_t *dst, size_t samples)
{
	for (size_t i = 0; i < samples; i++, src += 3)
		dst[i] = _alsa_s24_3le_sample_to_s32(src);
}

enum audio_format _alsa_to_obs_audio_format(snd_pcm_format_t format, snd_pcm_access_t access)
{
	const bool planar = (access == SND_PCM_ACCESS_MMAP_NONINTERLEAVED);
	switch (format) {
	case SND_PCM_FORMAT_U8:
		return planar ? AUDIO_FORMAT_U8BIT_PLANAR : AUDIO_FORMAT_U8BIT;
	case SND_PCM_FORMAT_S16_LE:
		return planar ? AUDIO_FORMAT_16BIT_PLANAR : AUDIO_FORMAT_16BIT;
	case SND_PCM_FORMAT_S32_LE:
	case SND_PCM_FORMAT_S24_3LE:
		return planar ? AUDIO_FORMAT_32BIT_PLANAR : AUDIO_FORMAT_32BIT;
	case SND_PCM_FORMAT_FLOAT_LE:
		return planar ? AUDIO_FORMAT_FLOAT_PLANAR : AUDIO_FORMAT_FLOAT;
	default:
		break;
	}

	return AUDIO_FORMAT_UNKNOWN;
}

enum speaker_layout _alsa_channels_to_obs_speakers(unsigned int channels)
{
	switch (channels) {
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	case 8:
		return SPEAKERS_7POINT1;
	}

	return SPEAKERS_UNKNOWN;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef blog
#undef NSEC_PER_SEC
#undef NSEC_PER_MSEC
#undef STARTUP_TIMEOUT_NS
#undef REOPEN_TIMEOUT
#undef SHUTDOWN_ON_DEACTIVATE
