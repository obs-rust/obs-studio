#include "build/libobs-ported-wasapi-output.pch.h"

/* The lifecycle half of audio-monitoring/win32/wasapi-output.c.h (#6800),
 * moved here statement for statement: the C reference of the unit that
 * rust/obs-audio-monitoring replaces. The playback half is
 * wasapi-output.c.h, the other half of the same unit; the reference build
 * compiles both, the hybrid neither.
 *
 * audio_monitor_init_wasapi(), audio_monitor_init_wasapi_with_id() and
 * audio_monitor_free_for_reconnect() lose their `static` because the playback
 * half calls them from its own translation unit; wasapi-output-monitor.h
 * declares them, and in the hybrid the Rust shims define the public entry
 * points. Everything else here is internal to the file: audio_monitor_init(),
 * _init_final() and _free() stay static. */

#define ACTUALLY_DEFINE_GUID(name, l, w1, w2, b1, b2, b3, b4, b5, b6, b7, b8) \
	EXTERN_C const GUID DECLSPEC_SELECTANY name = {l, w1, w2, {b1, b2, b3, b4, b5, b6, b7, b8}}

#define do_log(level, format, ...) \
	blog(level, "[audio monitoring: '%s'] " format, obs_source_get_name(monitor->source), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

/* Why the device could not be opened, unless this is a further try after a
 * logged one (#8000). */
#define warn_open(format, ...)                       \
	do {                                         \
		if (monitor->retry_wait == 0)        \
			warn(format, ##__VA_ARGS__); \
	} while (false)
#define debug(format, ...) do_log(LOG_DEBUG, format, ##__VA_ARGS__)

/* Attempts allowed when the monitoring device changes while a monitor is
 * being created or reset (#8045). */
#define WASAPI_MONITOR_CREATE_ATTEMPTS 8

ACTUALLY_DEFINE_GUID(CLSID_MMDeviceEnumerator, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69,
		     0x2E);
ACTUALLY_DEFINE_GUID(IID_IMMDeviceEnumerator, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17,
		     0xE6);
ACTUALLY_DEFINE_GUID(IID_IAudioClient, 0x1CB9AD4C, 0xDBFA, 0x4C32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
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

bool audio_monitor_init_wasapi_with_id(struct audio_monitor *monitor, const char *id)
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
		warn_open("%s: Failed to create IMMDeviceEnumerator: %08lX", "audio_monitor_init_wasapi", hr);
		return false;
	}

	IMMDevice *device = NULL;
	if (id && strcmp(id, "default") == 0) {
		hr = immde->lpVtbl->GetDefaultAudioEndpoint(immde, eRender, eConsole, &device);
	} else {
		wchar_t w_id[512];
		os_utf8_to_wcs(id ? id : "", 0, w_id, 512);

		hr = immde->lpVtbl->GetDevice(immde, w_id, &device);
	}
	if (FAILED(hr)) {
		warn_open("%s: Failed to get device: %08lX", "audio_monitor_init_wasapi", hr);
		goto fail;
	}

	/* ------------------------------------------ *
	 * Init client                                */

	hr = device->lpVtbl->Activate(device, &IID_IAudioClient, CLSCTX_ALL, NULL, (void **)&monitor->client);
	device->lpVtbl->Release(device);
	if (FAILED(hr)) {
		warn_open("%s: Failed to activate device: %08lX", "audio_monitor_init_wasapi", hr);
		goto fail;
	}

	hr = monitor->client->lpVtbl->GetMixFormat(monitor->client, &wfex);
	if (FAILED(hr)) {
		warn_open("%s: Failed to get mix format: %08lX", "audio_monitor_init_wasapi", hr);
		goto fail;
	}

	/* One second of buffer, as in the original. A low-latency IAudioClient3
	 * stream can have less than one block of the source, and then nothing plays
	 * (#8000). */
	hr = monitor->client->lpVtbl->Initialize(monitor->client, AUDCLNT_SHAREMODE_SHARED, 0, 10000000, 0, wfex, NULL);
	if (FAILED(hr)) {
		warn_open("%s: Failed to initialize: %08lX", "audio_monitor_init_wasapi", hr);
		goto fail;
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
		warn_open("%s: No speaker layout for %u channels (channel mask 0x%08lX)", "audio_monitor_init_wasapi",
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
		warn_open("%s: Failed to get buffer size: %08lX", "audio_monitor_init_wasapi", hr);
		goto fail;
	}

	hr = monitor->client->lpVtbl->GetService(monitor->client, &IID_IAudioRenderClient, (void **)&monitor->render);
	if (FAILED(hr)) {
		warn_open("%s: Failed to get IAudioRenderClient: %08lX", "audio_monitor_init_wasapi", hr);
		goto fail;
	}

	hr = monitor->client->lpVtbl->Start(monitor->client);
	if (FAILED(hr)) {
		warn_open("%s: Failed to start audio: %08lX", "audio_monitor_init_wasapi", hr);
		goto fail;
	}

	success = true;

fail:
	safe_release(immde);
	if (wfex)
		CoTaskMemFree(wfex);
	return success;
}

static bool wasapi_ref_same_device_id(const char *left, const char *right)
{
	if (!left || !right)
		return left == right;
	return strcmp(left, right) == 0;
}

static char *wasapi_ref_copy_device_id(void)
{
	char *copy = NULL;

	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	if (obs->audio.monitoring_device_id) {
		size_t len = strlen(obs->audio.monitoring_device_id) + 1;
		copy = bmemdup(obs->audio.monitoring_device_id, len);
	}
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return copy;
}

static void wasapi_ref_free_device_id(char *id)
{
	bfree(id);
}

static void wasapi_ref_set_device_id(struct audio_monitor *monitor, const char *id)
{
	bfree(monitor->device_id);
	monitor->device_id = NULL;
	if (id) {
		size_t len = strlen(id) + 1;
		monitor->device_id = bmemdup(id, len);
	}
}

static bool wasapi_ref_device_id_is_current(const char *id)
{
	bool same;

	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	same = wasapi_ref_same_device_id(obs->audio.monitoring_device_id, id);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return same;
}

static bool wasapi_ref_register_if_current(struct audio_monitor *monitor, const char *id)
{
	bool same;

	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	same = wasapi_ref_same_device_id(obs->audio.monitoring_device_id, id);
	if (same)
		da_push_back(obs->audio.monitors, &monitor);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return same;
}

bool audio_monitor_init_wasapi(struct audio_monitor *monitor)
{
	char *id = wasapi_ref_copy_device_id();
	wasapi_ref_set_device_id(monitor, id);
	bool success = audio_monitor_init_wasapi_with_id(monitor, id);
	wasapi_ref_free_device_id(id);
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
	if (monitor->ignore) {
		wasapi_ref_set_device_id(monitor, NULL);
		return;
	}

	if (monitor->source) {
		obs_source_remove_audio_capture_callback(monitor->source, on_audio_playback, monitor);
	}

	/* The audio thread can read the id until the callback is removed above,
	 * so the snapshot is freed only now (#8045). */
	wasapi_ref_set_device_id(monitor, NULL);

	if (monitor->client)
		monitor->client->lpVtbl->Stop(monitor->client);

	safe_release(monitor->client);
	monitor->client = NULL;
	safe_release(monitor->render);
	monitor->render = NULL;
	audio_resampler_destroy(monitor->resampler);
	monitor->resampler = NULL;
	deque_free(&monitor->delay_buffer);
	da_free(monitor->buf);
}

extern bool devices_match(const char *id1, const char *id2);
enum audio_monitor_init_result {
	AUDIO_MONITOR_INIT_REFUSED,
	AUDIO_MONITOR_INIT_IGNORED,
	AUDIO_MONITOR_INIT_STARTED,
	AUDIO_MONITOR_INIT_OPEN_FAILED,
};

static enum audio_monitor_init_result audio_monitor_init_with_id(struct audio_monitor *monitor, obs_source_t *source,
								 const char *id)
{
	monitor->source = source;
	wasapi_ref_set_device_id(monitor, id);

	if (!id) {
		warn("%s: No device ID set", "audio_monitor_init");
		return AUDIO_MONITOR_INIT_REFUSED;
	}

	if (source->info.output_flags & OBS_SOURCE_DO_NOT_SELF_MONITOR) {
		obs_data_t *s = obs_source_get_settings(source);
		const char *s_dev_id = obs_data_get_string(s, "device_id");
		bool match = devices_match(s_dev_id, id);
		obs_data_release(s);

		if (match) {
			monitor->ignore = true;
			return AUDIO_MONITOR_INIT_IGNORED;
		}
	}

	InitializeSRWLock(&monitor->playback_mutex);

	return audio_monitor_init_wasapi_with_id(monitor, id) ? AUDIO_MONITOR_INIT_STARTED
							      : AUDIO_MONITOR_INIT_OPEN_FAILED;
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
	for (size_t attempt = 0; attempt < WASAPI_MONITOR_CREATE_ATTEMPTS; attempt++) {
		struct audio_monitor monitor = {0};
		char *id = wasapi_ref_copy_device_id();
		enum audio_monitor_init_result result = audio_monitor_init_with_id(&monitor, source, id);

		if (result == AUDIO_MONITOR_INIT_REFUSED) {
			bool current;

			audio_monitor_free(&monitor);
			current = wasapi_ref_device_id_is_current(id);
			wasapi_ref_free_device_id(id);
			if (current)
				return NULL;
			continue;
		}

		if (result == AUDIO_MONITOR_INIT_OPEN_FAILED) {
			bool current;

			/* Keep the monitor so the playback path tries the device again
			 * and a reset reaches it (#8012). */
			audio_monitor_free(&monitor);
			current = wasapi_ref_device_id_is_current(id);
			if (!current) {
				wasapi_ref_free_device_id(id);
				continue;
			}
			wasapi_ref_set_device_id(&monitor, id);
			monitor.stream_lost = true;
			monitor.retry_wait = AUDIO_MONITOR_FIRST_WAIT_NS;
			monitor.retry_at = os_gettime_ns() + AUDIO_MONITOR_FIRST_WAIT_NS;
		}

		struct audio_monitor *out = bmemdup(&monitor, sizeof(monitor));
		bool registered = wasapi_ref_register_if_current(out, id);

		wasapi_ref_free_device_id(id);
		if (!registered) {
			audio_monitor_free(out);
			bfree(out);
			continue;
		}

		audio_monitor_init_final(out);
		return out;
	}
	return NULL;
}

void audio_monitor_reset(struct audio_monitor *monitor)
{
	struct audio_monitor cleanup[WASAPI_MONITOR_CREATE_ATTEMPTS];
	struct audio_monitor new_monitor = {0};
	size_t cleanup_count = 0;
	bool success = false;

	for (size_t attempt = 0; attempt < WASAPI_MONITOR_CREATE_ATTEMPTS; attempt++) {
		struct audio_monitor candidate = {0};
		char *id = wasapi_ref_copy_device_id();
		enum audio_monitor_init_result result;
		bool opened;
		bool current;

		AcquireSRWLockExclusive(&monitor->playback_mutex);
		result = audio_monitor_init_with_id(&candidate, monitor->source, id);
		ReleaseSRWLockExclusive(&monitor->playback_mutex);
		opened = result == AUDIO_MONITOR_INIT_STARTED || result == AUDIO_MONITOR_INIT_IGNORED;

		current = wasapi_ref_device_id_is_current(id);
		if (!current) {
			wasapi_ref_free_device_id(id);
			cleanup[cleanup_count++] = candidate;
			continue;
		}
		if (opened) {
			wasapi_ref_free_device_id(id);
			new_monitor = candidate;
			success = true;
			break;
		}
		AcquireSRWLockExclusive(&monitor->playback_mutex);
		/* The next retry opens the device that is current now, not the one
		 * this monitor was opened with (#8045). */
		wasapi_ref_set_device_id(monitor, id);
		if (!monitor->client) {
			/* This was a try as well, so the monitor's wait starts again. */
			monitor->retry_wait = AUDIO_MONITOR_FIRST_WAIT_NS;
			monitor->retry_at = os_gettime_ns() + AUDIO_MONITOR_FIRST_WAIT_NS;
		}
		ReleaseSRWLockExclusive(&monitor->playback_mutex);
		wasapi_ref_free_device_id(id);
		cleanup[cleanup_count++] = candidate;
		break;
	}

	for (size_t i = 0; i < cleanup_count; i++)
		audio_monitor_free(&cleanup[i]);

	if (success) {
		audio_monitor_free(monitor);
		*monitor = new_monitor;
		audio_monitor_init_final(monitor);
	}
}

/* audio_monitor_reset() finished each reset already. */
void audio_monitor_reset_finish(void) {}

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
#undef warn_open
#undef warn
#undef info
#undef debug
#undef WASAPI_MONITOR_CREATE_ATTEMPTS
