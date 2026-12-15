#include "build/libobs-ported-wasapi-output.pch.h"

/* The lifecycle half of audio-monitoring/win32/wasapi-output.c.h (#6800),
 * moved here statement for statement: the C reference of the unit that
 * rust/obs-audio-monitoring replaces. The playback half stays in
 * wasapi-output.c.h, which both builds compile; the two halves are one file's
 * worth of code split so that the hybrid can drop this one.
 *
 * audio_monitor_init_wasapi() and audio_monitor_free_for_reconnect() lose
 * their `static` because the playback half calls them from its own
 * translation unit; wasapi-output-monitor.h declares them, and in the hybrid
 * the Rust shims define them. Everything else here is internal to the file:
 * audio_monitor_init(), _init_final() and _free() stay static. */

#define ACTUALLY_DEFINE_GUID(name, l, w1, w2, b1, b2, b3, b4, b5, b6, b7, b8) \
	EXTERN_C const GUID DECLSPEC_SELECTANY name = {l, w1, w2, {b1, b2, b3, b4, b5, b6, b7, b8}}

#define do_log(level, format, ...) \
	blog(level, "[audio monitoring: '%s'] " format, obs_source_get_name(monitor->source), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)
#define debug(format, ...) do_log(LOG_DEBUG, format, ##__VA_ARGS__)

ACTUALLY_DEFINE_GUID(CLSID_MMDeviceEnumerator, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69,
		     0x2E);
ACTUALLY_DEFINE_GUID(IID_IMMDeviceEnumerator, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17,
		     0xE6);
ACTUALLY_DEFINE_GUID(IID_IAudioClient, 0x1CB9AD4C, 0xDBFA, 0x4C32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
ACTUALLY_DEFINE_GUID(IID_IAudioClient3, 0x7ED4EE07, 0x8E67, 0x4CD4, 0x8C, 0x1A, 0x2B, 0x7A, 0x59, 0x87, 0xAD, 0x42);
ACTUALLY_DEFINE_GUID(IID_IAudioRenderClient, 0xF294ACFC, 0x3146, 0x4483, 0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60,
		     0xE2);

/* monitor-speaker-layout.h spells the masks out to stay free of Windows
 * headers. */
#if AUDIO_MONITOR_SPEAKER_MASK_2POINT1 != KSAUDIO_SPEAKER_2POINT1 ||       \
	AUDIO_MONITOR_SPEAKER_MASK_SURROUND != KSAUDIO_SPEAKER_SURROUND || \
	AUDIO_MONITOR_SPEAKER_MASK_4POINT1 != KSAUDIO_SPEAKER_4POINT1 ||   \
	AUDIO_MONITOR_SPEAKER_MASK_5POINT1 != KSAUDIO_SPEAKER_5POINT1 ||   \
	AUDIO_MONITOR_SPEAKER_MASK_7POINT1 != KSAUDIO_SPEAKER_7POINT1
#error "monitor-speaker-layout.h's channel masks differ from ksmedia.h"
#endif

bool audio_monitor_init_wasapi(struct audio_monitor *monitor)
{
	bool success = false;
	IMMDeviceEnumerator *immde = NULL;
	WAVEFORMATEX *wfex = NULL;
	UINT32 frames;
	HRESULT hr;

	/* ------------------------------------------ *
	 * Init device                                */

	hr = CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &IID_IMMDeviceEnumerator, (void **)&immde);
	if (FAILED(hr)) {
		warn("%s: Failed to create IMMDeviceEnumerator: %08lX", __FUNCTION__, hr);
		return false;
	}

	IMMDevice *device = NULL;
	const char *const id = obs->audio.monitoring_device_id;
	if (strcmp(id, "default") == 0) {
		hr = immde->lpVtbl->GetDefaultAudioEndpoint(immde, eRender, eConsole, &device);
	} else {
		wchar_t w_id[512];
		os_utf8_to_wcs(id, 0, w_id, 512);

		hr = immde->lpVtbl->GetDevice(immde, w_id, &device);
	}

	if (FAILED(hr)) {
		warn("%s: Failed to get device: %08lX", __FUNCTION__, hr);
		goto fail;
	}

	/* ------------------------------------------ *
	 * Init client                                */

	hr = device->lpVtbl->Activate(device, &IID_IAudioClient, CLSCTX_ALL, NULL, (void **)&monitor->client);
	device->lpVtbl->Release(device);
	if (FAILED(hr)) {
		warn("%s: Failed to activate device: %08lX", __FUNCTION__, hr);
		goto fail;
	}

	hr = monitor->client->lpVtbl->GetMixFormat(monitor->client, &wfex);
	if (FAILED(hr)) {
		warn("%s: Failed to get mix format: %08lX", __FUNCTION__, hr);
		goto fail;
	}

	bool low_latency_initialized = false;
	IAudioClient3 *client3 = NULL;
	if (SUCCEEDED(
		    monitor->client->lpVtbl->QueryInterface(monitor->client, &IID_IAudioClient3, (void **)&client3)) &&
	    client3) {
		UINT32 default_period = 0;
		UINT32 fundamental_period = 0;
		UINT32 min_period = 0;
		UINT32 max_period = 0;
		HRESULT hr3 = client3->lpVtbl->GetSharedModeEnginePeriod(client3, wfex, &default_period,
									 &fundamental_period, &min_period, &max_period);
		if (SUCCEEDED(hr3) && min_period > 0) {
			hr3 = client3->lpVtbl->InitializeSharedAudioStream(client3, 0, min_period, wfex, NULL);
			if (SUCCEEDED(hr3)) {
				low_latency_initialized = true;
				info("%s: initialized low-latency WASAPI shared stream (%u frames @ %lu Hz)",
				     __FUNCTION__, min_period, wfex->nSamplesPerSec);
			}
		}
		client3->lpVtbl->Release(client3);
	}

	if (!low_latency_initialized) {
		hr = monitor->client->lpVtbl->Initialize(monitor->client, AUDCLNT_SHAREMODE_SHARED, 0, 10000000, 0,
							 wfex, NULL);
		if (FAILED(hr)) {
			warn("%s: Failed to initialize: %08lX", __FUNCTION__, hr);
			goto fail;
		}
	}

	/* ------------------------------------------ *
	 * Init resampler                             */

	const struct audio_output_info *info = audio_output_get_info(obs->audio.audio);
	WAVEFORMATEXTENSIBLE *ext = (WAVEFORMATEXTENSIBLE *)wfex;
	struct resample_info from;
	struct resample_info to;

	from.samples_per_sec = info->samples_per_sec;
	from.speakers = info->speakers;
	from.format = AUDIO_FORMAT_FLOAT_PLANAR;

	to.samples_per_sec = (uint32_t)wfex->nSamplesPerSec;
	to.speakers = audio_monitor_speaker_layout(ext->dwChannelMask, wfex->nChannels);
	to.format = AUDIO_FORMAT_FLOAT;

	monitor->sample_rate = (uint32_t)wfex->nSamplesPerSec;
	monitor->channels = wfex->nChannels;
	if (to.speakers == SPEAKERS_UNKNOWN) {
		warn("%s: No speaker layout for %u channels (channel mask 0x%08lX)", __FUNCTION__,
		     (unsigned int)wfex->nChannels, ext->dwChannelMask);
		goto fail;
	}

	monitor->resampler = audio_resampler_create(&to, &from);
	if (!monitor->resampler) {
		goto fail;
	}

	/* ------------------------------------------ *
	 * Init client                                */

	hr = monitor->client->lpVtbl->GetBufferSize(monitor->client, &frames);
	if (FAILED(hr)) {
		warn("%s: Failed to get buffer size: %08lX", __FUNCTION__, hr);
		goto fail;
	}

	hr = monitor->client->lpVtbl->GetService(monitor->client, &IID_IAudioRenderClient, (void **)&monitor->render);
	if (FAILED(hr)) {
		warn("%s: Failed to get IAudioRenderClient: %08lX", __FUNCTION__, hr);
		goto fail;
	}

	hr = monitor->client->lpVtbl->Start(monitor->client);
	if (FAILED(hr)) {
		warn("%s: Failed to start audio: %08lX", __FUNCTION__, hr);
		goto fail;
	}

	success = true;

fail:
	safe_release(immde);
	if (wfex)
		CoTaskMemFree(wfex);
	return success;
}

void audio_monitor_free_for_reconnect(struct audio_monitor *monitor)
{
	if (monitor->client)
		monitor->client->lpVtbl->Stop(monitor->client);

	if (monitor->render) {
		monitor->render->lpVtbl->Release(monitor->render);
		monitor->render = NULL;
	}

	if (monitor->client) {
		monitor->client->lpVtbl->Stop(monitor->client);
		monitor->client->lpVtbl->Release(monitor->client);
		monitor->client = NULL;
	}

	audio_resampler_destroy(monitor->resampler);
	monitor->resampler = NULL;

	deque_free(&monitor->delay_buffer);
	da_free(monitor->buf);
}

static inline void audio_monitor_free(struct audio_monitor *monitor)
{
	if (monitor->ignore)
		return;

	if (monitor->source) {
		obs_source_remove_audio_capture_callback(monitor->source, on_audio_playback, monitor);
	}

	if (monitor->client)
		monitor->client->lpVtbl->Stop(monitor->client);

	safe_release(monitor->client);
	safe_release(monitor->render);
	audio_resampler_destroy(monitor->resampler);
	deque_free(&monitor->delay_buffer);
	da_free(monitor->buf);
}

extern bool devices_match(const char *id1, const char *id2);

static bool audio_monitor_init(struct audio_monitor *monitor, obs_source_t *source)
{
	monitor->source = source;

	const char *id = obs->audio.monitoring_device_id;
	if (!id) {
		warn("%s: No device ID set", __FUNCTION__);
		return false;
	}

	if (source->info.output_flags & OBS_SOURCE_DO_NOT_SELF_MONITOR) {
		obs_data_t *s = obs_source_get_settings(source);
		const char *s_dev_id = obs_data_get_string(s, "device_id");
		bool match = devices_match(s_dev_id, id);
		obs_data_release(s);

		if (match) {
			monitor->ignore = true;
			return true;
		}
	}

	InitializeSRWLock(&monitor->playback_mutex);

	return audio_monitor_init_wasapi(monitor);
}

static void audio_monitor_init_final(struct audio_monitor *monitor)
{
	if (monitor->ignore)
		return;

	monitor->source_has_video = (monitor->source->info.output_flags & OBS_SOURCE_VIDEO) != 0;
	obs_source_add_audio_capture_callback(monitor->source, on_audio_playback, monitor);
}

struct audio_monitor *audio_monitor_create(obs_source_t *source)
{
	struct audio_monitor monitor = {0};
	struct audio_monitor *out;

	if (!audio_monitor_init(&monitor, source)) {
		goto fail;
	}

	out = bmemdup(&monitor, sizeof(monitor));

	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	da_push_back(obs->audio.monitors, &out);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);

	audio_monitor_init_final(out);
	return out;

fail:
	audio_monitor_free(&monitor);
	return NULL;
}

void audio_monitor_reset(struct audio_monitor *monitor)
{
	struct audio_monitor new_monitor = {0};
	bool success;

	AcquireSRWLockExclusive(&monitor->playback_mutex);
	success = audio_monitor_init(&new_monitor, monitor->source);
	ReleaseSRWLockExclusive(&monitor->playback_mutex);

	if (success) {
		audio_monitor_free(monitor);
		*monitor = new_monitor;
		audio_monitor_init_final(monitor);
	} else {
		audio_monitor_free(&new_monitor);
	}
}

void audio_monitor_destroy(struct audio_monitor *monitor)
{
	if (monitor) {
		audio_monitor_free(monitor);

		pthread_mutex_lock(&obs->audio.monitoring_mutex);
		da_erase_item(obs->audio.monitors, &monitor);
		pthread_mutex_unlock(&obs->audio.monitoring_mutex);

		bfree(monitor);
	}
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef ACTUALLY_DEFINE_GUID
#undef do_log
#undef warn
#undef info
#undef debug
