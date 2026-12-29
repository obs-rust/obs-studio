#include "build/libobs-ported-wasapi-output.pch.h"

/* The C half of the Windows WASAPI audio monitor (#6800): every field of
 * struct audio_monitor, every COM object and the Win32 lock, behind the steps
 * the safe core in rust/obs-audio-monitoring/src/wasapi_monitor.rs asks for
 * through rust/obs-audio-monitoring/src/ffi/wasapi_monitor.rs.
 *
 * The core names a monitor and a source as opaque pointers and calls one of
 * these per statement of the original audio_monitor_init_wasapi(),
 * audio_monitor_init(), audio_monitor_init_final(), audio_monitor_free(),
 * audio_monitor_free_for_reconnect(), audio_monitor_create(),
 * audio_monitor_reset() and audio_monitor_destroy(). No COM type and no field
 * of struct audio_monitor crosses the boundary in either direction: the core
 * never sees this struct, and nothing here knows what a Host is.
 *
 * The enumerator, the endpoint and the mix format of one
 * audio_monitor_init_wasapi() call are the C's locals of that function, so
 * they live in a host the core allocates for the call and drops at the end;
 * the core calls wasapi_monitor_finish_wasapi_init() for the C's `fail:`
 * label, which is reached on success too.
 *
 * The stream's initialisation, between the mix format and the resampler, is
 * wasapi-output-probe.c.h, a unit of its own
 * (#6800, unit B). It reads the same host's wfex, so struct
 * wasapi_monitor_host is in wasapi-output-adapter.h together with the probe's
 * declaration. */

/* The COM classes and interfaces the adapter creates and asks for, moved here
 * out of wasapi-output.c.h with the calls that use them (#6800). */
#define ACTUALLY_DEFINE_GUID(name, l, w1, w2, b1, b2, b3, b4, b5, b6, b7, b8) \
	EXTERN_C const GUID DECLSPEC_SELECTANY name = {l, w1, w2, {b1, b2, b3, b4, b5, b6, b7, b8}}

ACTUALLY_DEFINE_GUID(CLSID_MMDeviceEnumerator, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69,
		     0x2E);
ACTUALLY_DEFINE_GUID(IID_IMMDeviceEnumerator, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17,
		     0xE6);
ACTUALLY_DEFINE_GUID(IID_IAudioClient, 0x1CB9AD4C, 0xDBFA, 0x4C32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
ACTUALLY_DEFINE_GUID(IID_IAudioRenderClient, 0xF294ACFC, 0x3146, 0x4483, 0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60,
		     0xE2);

/* Declared by the monitoring device list, which is where the two ids are
 * compared. */
extern bool devices_match(const char *id1, const char *id2);

static bool wasapi_same_device_id(const char *left, const char *right);

/* audio_monitor_init_wasapi()'s own log macros, as the C file defines them:
 * the lines are the shipped text, down to the source name in the prefix. */
#define do_log(level, format, ...) \
	blog(level, "[audio monitoring: '%s'] " format, obs_source_get_name(monitor->source), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

/* The mix format the endpoint reported, as the core reads it. */
struct wasapi_mix_format {
	uint32_t sample_rate;
	uint32_t channels;
	uint32_t channel_mask;
};

/* audio_output_get_info(obs->audio.audio), as the core reads it. */
struct wasapi_output_info {
	uint32_t sample_rate;
	int32_t speakers;
};

/* One side of the resampler; `planar` is AUDIO_FORMAT_FLOAT_PLANAR when true
 * and AUDIO_FORMAT_FLOAT when false, the two formats the C fixes. */
struct wasapi_resample_format {
	uint32_t sample_rate;
	int32_t speakers;
	bool planar;
};

/* The log lines the core asks for, in the order of the Log variants in
 * wasapi_monitor.rs. */
enum wasapi_monitor_log {
	WASAPI_MONITOR_LOG_CREATE_ENUMERATOR = 0,
	WASAPI_MONITOR_LOG_GET_DEVICE,
	WASAPI_MONITOR_LOG_ACTIVATE,
	WASAPI_MONITOR_LOG_GET_MIX_FORMAT,
	WASAPI_MONITOR_LOG_NO_SPEAKER_LAYOUT,
	WASAPI_MONITOR_LOG_GET_BUFFER_SIZE,
	WASAPI_MONITOR_LOG_GET_RENDER_CLIENT,
	WASAPI_MONITOR_LOG_START,
	WASAPI_MONITOR_LOG_NO_DEVICE_ID,
};

/* The steps the safe core asks for, declared ahead of the definitions so the
 * oracle's translation unit builds under -Wmissing-prototypes. */
struct wasapi_monitor_host *wasapi_monitor_host_create(void);
void wasapi_monitor_host_destroy(struct wasapi_monitor_host *host);
struct audio_monitor *wasapi_monitor_new(void);
struct audio_monitor *wasapi_monitor_duplicate(const struct audio_monitor *monitor);
void wasapi_monitor_install(struct audio_monitor *monitor, const struct audio_monitor *new_monitor);
void wasapi_monitor_release(struct audio_monitor *monitor);
void wasapi_monitor_set_source(struct audio_monitor *monitor, obs_source_t *source);
obs_source_t *wasapi_monitor_source(const struct audio_monitor *monitor);
bool wasapi_monitor_has_source(const struct audio_monitor *monitor);
bool wasapi_monitor_is_ignored(const struct audio_monitor *monitor);
void wasapi_monitor_set_ignored(struct audio_monitor *monitor);
void wasapi_monitor_set_source_has_video(struct audio_monitor *monitor, bool source_has_video);
void wasapi_monitor_init_playback_mutex(struct audio_monitor *monitor);
void wasapi_monitor_lock_playback(struct audio_monitor *monitor);
void wasapi_monitor_unlock_playback(struct audio_monitor *monitor);
void wasapi_monitor_set_device_id(struct audio_monitor *monitor, const char *id);
const char *wasapi_monitor_device_id(const struct audio_monitor *monitor);
char *wasapi_monitor_copy_device_id(void);
void wasapi_monitor_free_device_id(char *id);
bool wasapi_monitor_device_id_is_current(const char *id);
bool wasapi_monitor_register_if_current(struct audio_monitor *monitor, const char *id);
void wasapi_monitor_unregister(struct audio_monitor *monitor);
void wasapi_monitor_set_device_format(struct audio_monitor *monitor, uint32_t sample_rate, uint32_t channels);
uint32_t wasapi_monitor_output_flags(const obs_source_t *source);
bool wasapi_monitor_self_monitor_matches(const obs_source_t *source, const char *id);
void wasapi_monitor_add_capture_callback(struct audio_monitor *monitor);
void wasapi_monitor_remove_capture_callback(struct audio_monitor *monitor);
bool wasapi_monitor_device_is_default(const char *id);
void wasapi_monitor_log(const struct audio_monitor *monitor, int kind, int32_t hr, uint32_t channels,
			uint32_t channel_mask);
int32_t wasapi_monitor_create_enumerator(struct wasapi_monitor_host *host);
int32_t wasapi_monitor_get_default_endpoint(struct wasapi_monitor_host *host);
int32_t wasapi_monitor_get_device(struct wasapi_monitor_host *host, const char *id);
int32_t wasapi_monitor_activate(struct wasapi_monitor_host *host, struct audio_monitor *monitor);
int32_t wasapi_monitor_get_mix_format(struct wasapi_monitor_host *host, struct audio_monitor *monitor);
bool wasapi_monitor_create_resampler(struct audio_monitor *monitor, struct wasapi_resample_format to,
				     struct wasapi_resample_format from);
void wasapi_monitor_destroy_resampler(struct audio_monitor *monitor);
int32_t wasapi_monitor_buffer_size(struct audio_monitor *monitor);
int32_t wasapi_monitor_get_render_client(struct audio_monitor *monitor);
int32_t wasapi_monitor_start(struct audio_monitor *monitor);
bool wasapi_monitor_has_client(const struct audio_monitor *monitor);
void wasapi_monitor_stop(struct audio_monitor *monitor);
void wasapi_monitor_release_client(struct audio_monitor *monitor);
bool wasapi_monitor_has_render(const struct audio_monitor *monitor);
void wasapi_monitor_release_render(struct audio_monitor *monitor);
void wasapi_monitor_finish_wasapi_init(struct wasapi_monitor_host *host);
void wasapi_monitor_deque_clear(struct audio_monitor *monitor);
void wasapi_monitor_free_buffer(struct audio_monitor *monitor);
struct wasapi_output_info wasapi_monitor_output_info(void);
struct wasapi_mix_format wasapi_monitor_mix_format(const struct wasapi_monitor_host *host);

struct wasapi_monitor_host *wasapi_monitor_host_create(void)
{
	return bzalloc(sizeof(struct wasapi_monitor_host));
}

void wasapi_monitor_host_destroy(struct wasapi_monitor_host *host)
{
	if (host)
		bfree(host);
}

/* ---- struct audio_monitor ------------------------------------------- */

struct audio_monitor *wasapi_monitor_new(void)
{
	return bzalloc(sizeof(struct audio_monitor));
}

struct audio_monitor *wasapi_monitor_duplicate(const struct audio_monitor *monitor)
{
	return bmemdup(monitor, sizeof(struct audio_monitor));
}

void wasapi_monitor_install(struct audio_monitor *monitor, const struct audio_monitor *new_monitor)
{
	*monitor = *new_monitor;
}

void wasapi_monitor_release(struct audio_monitor *monitor)
{
	bfree(monitor);
}

void wasapi_monitor_set_source(struct audio_monitor *monitor, obs_source_t *source)
{
	monitor->source = source;
}

obs_source_t *wasapi_monitor_source(const struct audio_monitor *monitor)
{
	return monitor->source;
}

bool wasapi_monitor_has_source(const struct audio_monitor *monitor)
{
	return monitor->source != NULL;
}

bool wasapi_monitor_is_ignored(const struct audio_monitor *monitor)
{
	return monitor->ignore;
}

void wasapi_monitor_set_ignored(struct audio_monitor *monitor)
{
	monitor->ignore = true;
}

void wasapi_monitor_set_source_has_video(struct audio_monitor *monitor, bool source_has_video)
{
	monitor->source_has_video = source_has_video;
}

void wasapi_monitor_init_playback_mutex(struct audio_monitor *monitor)
{
	InitializeSRWLock(&monitor->playback_mutex);
}

void wasapi_monitor_lock_playback(struct audio_monitor *monitor)
{
	AcquireSRWLockExclusive(&monitor->playback_mutex);
}

void wasapi_monitor_unlock_playback(struct audio_monitor *monitor)
{
	ReleaseSRWLockExclusive(&monitor->playback_mutex);
}

/* The caller owns the monitor or holds its playback_mutex (#8045). */
void wasapi_monitor_set_device_id(struct audio_monitor *monitor, const char *id)
{
	bfree(monitor->device_id);
	monitor->device_id = NULL;
	if (id)
		monitor->device_id = bmemdup(id, strlen(id) + 1);
}

const char *wasapi_monitor_device_id(const struct audio_monitor *monitor)
{
	return monitor->device_id;
}

static bool wasapi_same_device_id(const char *left, const char *right)
{
	if (!left || !right)
		return left == right;
	return strcmp(left, right) == 0;
}

char *wasapi_monitor_copy_device_id(void)
{
	char *copy = NULL;

	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	if (obs->audio.monitoring_device_id) {
		size_t len = strlen(obs->audio.monitoring_device_id) + 1;
		copy = bmalloc(len);
		memcpy(copy, obs->audio.monitoring_device_id, len);
	}
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return copy;
}

void wasapi_monitor_free_device_id(char *id)
{
	bfree(id);
}

bool wasapi_monitor_device_id_is_current(const char *id)
{
	bool same;

	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	same = wasapi_same_device_id(obs->audio.monitoring_device_id, id);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return same;
}

bool wasapi_monitor_register_if_current(struct audio_monitor *monitor, const char *id)
{
	bool same;

	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	same = wasapi_same_device_id(obs->audio.monitoring_device_id, id);
	if (same)
		da_push_back(obs->audio.monitors, &monitor);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return same;
}

void wasapi_monitor_unregister(struct audio_monitor *monitor)
{
	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	da_erase_item(obs->audio.monitors, &monitor);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
}

void wasapi_monitor_set_device_format(struct audio_monitor *monitor, uint32_t sample_rate, uint32_t channels)
{
	monitor->sample_rate = sample_rate;
	monitor->channels = channels;
}

/* ---- the source ----------------------------------------------------- */

uint32_t wasapi_monitor_output_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

bool wasapi_monitor_self_monitor_matches(const obs_source_t *source, const char *id)
{
	obs_data_t *s = obs_source_get_settings(source);
	const char *s_dev_id = obs_data_get_string(s, "device_id");
	bool match = devices_match(s_dev_id, id);
	obs_data_release(s);
	return match;
}

void wasapi_monitor_add_capture_callback(struct audio_monitor *monitor)
{
	obs_source_add_audio_capture_callback(monitor->source, on_audio_playback, monitor);
}

void wasapi_monitor_remove_capture_callback(struct audio_monitor *monitor)
{
	obs_source_remove_audio_capture_callback(monitor->source, on_audio_playback, monitor);
}

bool wasapi_monitor_device_is_default(const char *id)
{
	return id && strcmp(id, "default") == 0;
}

/* ---- the log lines -------------------------------------------------- */

void wasapi_monitor_log(const struct audio_monitor *monitor, int kind, int32_t hr, uint32_t channels,
			uint32_t channel_mask)
{
	switch ((enum wasapi_monitor_log)kind) {
	case WASAPI_MONITOR_LOG_CREATE_ENUMERATOR:
		warn("%s: Failed to create IMMDeviceEnumerator: %08lX", "audio_monitor_init_wasapi", (unsigned long)hr);
		break;
	case WASAPI_MONITOR_LOG_GET_DEVICE:
		warn("%s: Failed to get device: %08lX", "audio_monitor_init_wasapi", (unsigned long)hr);
		break;
	case WASAPI_MONITOR_LOG_ACTIVATE:
		warn("%s: Failed to activate device: %08lX", "audio_monitor_init_wasapi", (unsigned long)hr);
		break;
	case WASAPI_MONITOR_LOG_GET_MIX_FORMAT:
		warn("%s: Failed to get mix format: %08lX", "audio_monitor_init_wasapi", (unsigned long)hr);
		break;
	case WASAPI_MONITOR_LOG_NO_SPEAKER_LAYOUT:
		warn("%s: No speaker layout for %u channels (channel mask 0x%08lX)", "audio_monitor_init_wasapi",
		     channels, (unsigned long)channel_mask);
		break;
	case WASAPI_MONITOR_LOG_GET_BUFFER_SIZE:
		warn("%s: Failed to get buffer size: %08lX", "audio_monitor_init_wasapi", (unsigned long)hr);
		break;
	case WASAPI_MONITOR_LOG_GET_RENDER_CLIENT:
		warn("%s: Failed to get IAudioRenderClient: %08lX", "audio_monitor_init_wasapi", (unsigned long)hr);
		break;
	case WASAPI_MONITOR_LOG_START:
		warn("%s: Failed to start audio: %08lX", "audio_monitor_init_wasapi", (unsigned long)hr);
		break;
	case WASAPI_MONITOR_LOG_NO_DEVICE_ID:
		warn("%s: No device ID set", "audio_monitor_init");
		break;
	}
}

/* ---- init_wasapi: the device and the client ------------------------- */

int32_t wasapi_monitor_create_enumerator(struct wasapi_monitor_host *host)
{
	return CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &IID_IMMDeviceEnumerator,
				(void **)&host->immde);
}

int32_t wasapi_monitor_get_default_endpoint(struct wasapi_monitor_host *host)
{
	return host->immde->lpVtbl->GetDefaultAudioEndpoint(host->immde, eRender, eConsole, &host->device);
}

int32_t wasapi_monitor_get_device(struct wasapi_monitor_host *host, const char *id)
{
	wchar_t w_id[512];

	os_utf8_to_wcs(id ? id : "", 0, w_id, 512);
	return host->immde->lpVtbl->GetDevice(host->immde, w_id, &host->device);
}

int32_t wasapi_monitor_activate(struct wasapi_monitor_host *host, struct audio_monitor *monitor)
{
	HRESULT hr = host->device->lpVtbl->Activate(host->device, &IID_IAudioClient, CLSCTX_ALL, NULL,
						    (void **)&monitor->client);
	host->device->lpVtbl->Release(host->device);
	host->device = NULL;
	return hr;
}

int32_t wasapi_monitor_get_mix_format(struct wasapi_monitor_host *host, struct audio_monitor *monitor)
{
	return monitor->client->lpVtbl->GetMixFormat(monitor->client, &host->wfex);
}

struct wasapi_output_info wasapi_monitor_output_info(void)
{
	const struct audio_output_info *info = audio_output_get_info(obs->audio.audio);
	struct wasapi_output_info out;

	out.sample_rate = info->samples_per_sec;
	out.speakers = (int32_t)info->speakers;
	return out;
}

struct wasapi_mix_format wasapi_monitor_mix_format(const struct wasapi_monitor_host *host)
{
	struct wasapi_mix_format out;

	out.sample_rate = (uint32_t)host->wfex->nSamplesPerSec;
	out.channels = host->wfex->nChannels;
	out.channel_mask = ((const WAVEFORMATEXTENSIBLE *)host->wfex)->dwChannelMask;
	return out;
}

bool wasapi_monitor_create_resampler(struct audio_monitor *monitor, struct wasapi_resample_format to,
				     struct wasapi_resample_format from)
{
	struct resample_info from_info;
	struct resample_info to_info;

	to_info.samples_per_sec = to.sample_rate;
	to_info.speakers = (enum speaker_layout)to.speakers;
	to_info.format = to.planar ? AUDIO_FORMAT_FLOAT_PLANAR : AUDIO_FORMAT_FLOAT;

	from_info.samples_per_sec = from.sample_rate;
	from_info.speakers = (enum speaker_layout)from.speakers;
	from_info.format = from.planar ? AUDIO_FORMAT_FLOAT_PLANAR : AUDIO_FORMAT_FLOAT;

	monitor->resampler = audio_resampler_create(&to_info, &from_info);
	return monitor->resampler != NULL;
}

void wasapi_monitor_destroy_resampler(struct audio_monitor *monitor)
{
	audio_resampler_destroy(monitor->resampler);
	monitor->resampler = NULL;
}

int32_t wasapi_monitor_buffer_size(struct audio_monitor *monitor)
{
	UINT32 frames = 0;

	return monitor->client->lpVtbl->GetBufferSize(monitor->client, &frames);
}

int32_t wasapi_monitor_get_render_client(struct audio_monitor *monitor)
{
	return monitor->client->lpVtbl->GetService(monitor->client, &IID_IAudioRenderClient, (void **)&monitor->render);
}

int32_t wasapi_monitor_start(struct audio_monitor *monitor)
{
	return monitor->client->lpVtbl->Start(monitor->client);
}

bool wasapi_monitor_has_client(const struct audio_monitor *monitor)
{
	return monitor->client != NULL;
}

void wasapi_monitor_stop(struct audio_monitor *monitor)
{
	monitor->client->lpVtbl->Stop(monitor->client);
}

/* `safe_release(monitor->client)`: the C nulls the field as it releases.
 * free_for_reconnect() depends on it twice. */
void wasapi_monitor_release_client(struct audio_monitor *monitor)
{
	if (monitor->client) {
		monitor->client->lpVtbl->Release(monitor->client);
		monitor->client = NULL;
	}
}

bool wasapi_monitor_has_render(const struct audio_monitor *monitor)
{
	return monitor->render != NULL;
}

void wasapi_monitor_release_render(struct audio_monitor *monitor)
{
	if (monitor->render) {
		monitor->render->lpVtbl->Release(monitor->render);
		monitor->render = NULL;
	}
}

/* The C's `fail:` label: reached on success too. */
void wasapi_monitor_finish_wasapi_init(struct wasapi_monitor_host *host)
{
	safe_release(host->immde);
	if (host->wfex)
		CoTaskMemFree(host->wfex);
	host->wfex = NULL;
}

/* ---- the queue and the scratch buffer ------------------------------- */

void wasapi_monitor_deque_clear(struct audio_monitor *monitor)
{
	deque_free(&monitor->delay_buffer);
}

void wasapi_monitor_free_buffer(struct audio_monitor *monitor)
{
	da_free(monitor->buf);
}

/* ---- on_audio_playback and process_audio_delay ---------------------- */

struct wasapi_playback *wasapi_playback_create(struct audio_monitor *monitor)
{
	struct wasapi_playback *playback = bzalloc(sizeof(struct wasapi_playback));

	playback->monitor = monitor;
	return playback;
}

void wasapi_playback_destroy(struct wasapi_playback *playback)
{
	if (playback)
		bfree(playback);
}

bool wasapi_playback_try_lock(struct audio_monitor *monitor)
{
	return TryAcquireSRWLockExclusive(&monitor->playback_mutex);
}

void wasapi_playback_unlock(struct audio_monitor *monitor)
{
	ReleaseSRWLockExclusive(&monitor->playback_mutex);
}

int64_t wasapi_playback_activate_refs(obs_source_t *source)
{
	return os_atomic_load_long(&source->activate_refs);
}

float wasapi_playback_user_volume(const obs_source_t *source)
{
	return source->user_volume;
}

bool wasapi_playback_has_client(const struct audio_monitor *monitor)
{
	return monitor->client != NULL;
}

bool wasapi_playback_is_ignored(const struct audio_monitor *monitor)
{
	return monitor->ignore;
}

bool wasapi_playback_resample(struct wasapi_playback *playback, const struct audio_data *audio_data)
{
	return audio_resampler_resample(playback->monitor->resampler, playback->resample_data,
					&playback->resample_frames, &playback->ts_offset,
					(const uint8_t *const *)audio_data->data, (uint32_t)audio_data->frames);
}

uint64_t wasapi_playback_audio_ts(const struct wasapi_playback *playback, const struct audio_data *audio_data)
{
	return audio_data->timestamp - playback->ts_offset;
}

int32_t wasapi_playback_get_current_padding(struct wasapi_playback *playback)
{
	UINT32 pad = 0;
	HRESULT hr = playback->monitor->client->lpVtbl->GetCurrentPadding(playback->monitor->client, &pad);

	playback->pad = pad;
	return hr;
}

uint32_t wasapi_playback_pad(const struct wasapi_playback *playback)
{
	return playback->pad;
}

bool wasapi_playback_decoupled(const obs_source_t *source)
{
	return source->async_unbuffered && source->async_decoupled;
}

bool wasapi_playback_source_has_video(const struct audio_monitor *monitor)
{
	return monitor->source_has_video;
}

int32_t wasapi_playback_get_buffer(struct wasapi_playback *playback)
{
	IAudioRenderClient *const render = playback->monitor->render;

	return render->lpVtbl->GetBuffer(render, playback->resample_frames, &playback->output);
}

void wasapi_playback_apply_volume(struct wasapi_playback *playback, float volume)
{
	register float *cur = (float *)playback->resample_data[0];
	register float *end = cur + playback->resample_frames * playback->monitor->channels;

	while (cur < end)
		*(cur++) *= volume;
}

void wasapi_playback_copy_to_output(struct wasapi_playback *playback)
{
	memcpy(playback->output, playback->resample_data[0],
	       playback->resample_frames * playback->monitor->channels * sizeof(float));
}

int32_t wasapi_playback_release_buffer(struct wasapi_playback *playback)
{
	IAudioRenderClient *const render = playback->monitor->render;

	return render->lpVtbl->ReleaseBuffer(render, playback->resample_frames, 0);
}

bool wasapi_playback_stream_lost(const struct audio_monitor *monitor)
{
	return monitor->stream_lost;
}

void wasapi_playback_set_stream_lost(struct audio_monitor *monitor, bool lost)
{
	monitor->stream_lost = lost;
}

void wasapi_playback_log_stream_lost(const struct audio_monitor *monitor, int call, int32_t hr)
{
	const char *name = "GetCurrentPadding";

	if (call == WASAPI_PLAYBACK_GET_BUFFER)
		name = "GetBuffer";
	else if (call == WASAPI_PLAYBACK_RELEASE_BUFFER)
		name = "ReleaseBuffer";

	warn("%s: Lost the stream, reopening it: %s failed: %08lX", "on_audio_playback", name, (unsigned long)hr);
}

void wasapi_playback_log_plays_again(const struct audio_monitor *monitor)
{
	info("%s: Audio plays again", "on_audio_playback");
}

uint64_t wasapi_monitor_retry_wait(const struct audio_monitor *monitor)
{
	return monitor->retry_wait;
}

uint64_t wasapi_monitor_retry_at(const struct audio_monitor *monitor)
{
	return monitor->retry_at;
}

void wasapi_monitor_set_retry(struct audio_monitor *monitor, uint64_t wait, uint64_t at)
{
	monitor->retry_wait = wait;
	monitor->retry_at = at;
}

/* ---- process_audio_delay -------------------------------------------- */

const uint64_t *wasapi_playback_last_frame_ts(const struct audio_monitor *monitor)
{
	return &monitor->source->last_frame_ts;
}

uint64_t wasapi_playback_now_ns(void)
{
	return os_gettime_ns();
}

int64_t wasapi_playback_sync_offset(const struct audio_monitor *monitor)
{
	return obs_source_get_sync_offset(monitor->source);
}

bool wasapi_playback_stale(struct audio_monitor *monitor, uint64_t cur_time)
{
	return audio_monitor_delay_stale(&monitor->last_recv_time, cur_time);
}

void wasapi_playback_deque_clear(struct audio_monitor *monitor)
{
	deque_free(&monitor->delay_buffer);
}

void wasapi_playback_push_packet(struct wasapi_playback *playback, uint64_t ts)
{
	struct audio_monitor *monitor = playback->monitor;

	deque_push_back(&monitor->delay_buffer, &ts, sizeof(ts));
	deque_push_back(&monitor->delay_buffer, &playback->resample_frames, sizeof(playback->resample_frames));
	deque_push_back(&monitor->delay_buffer, playback->resample_data[0],
			playback->resample_frames * monitor->channels * sizeof(float));
}

void wasapi_playback_track_video_ts(struct wasapi_playback *playback, uint64_t last_frame_ts)
{
	struct audio_monitor *monitor = playback->monitor;

	audio_monitor_track_video_ts(&monitor->prev_video_ts, &monitor->time_since_prev, last_frame_ts,
				     util_mul_div64(playback->resample_frames, 1000000000ULL, monitor->sample_rate));
}

uint64_t wasapi_playback_time_since_prev(const struct audio_monitor *monitor)
{
	return monitor->time_since_prev;
}

size_t wasapi_playback_queue_size(const struct audio_monitor *monitor)
{
	return monitor->delay_buffer.size;
}

uint64_t wasapi_playback_peek_ts(struct audio_monitor *monitor)
{
	uint64_t cur_ts = 0;

	deque_peek_front(&monitor->delay_buffer, &cur_ts, sizeof(cur_ts));
	return cur_ts;
}

uint64_t wasapi_playback_pad_ns(const struct audio_monitor *monitor, uint32_t pad)
{
	return util_mul_div64(pad, 1000000000ULL, monitor->sample_rate);
}

/* Pops the front packet into the scratch buffer and makes it the call's
 * output, as the C's `*data = monitor->buf.array` does. */
uint32_t wasapi_playback_pop_packet(struct wasapi_playback *playback)
{
	struct audio_monitor *monitor = playback->monitor;
	uint32_t frames = 0;
	size_t size;

	deque_pop_front(&monitor->delay_buffer, NULL, sizeof(uint64_t));
	deque_pop_front(&monitor->delay_buffer, &frames, sizeof(frames));

	size = frames * monitor->channels * sizeof(float);
	da_resize(monitor->buf, size);
	deque_pop_front(&monitor->delay_buffer, monitor->buf.array, size);

	playback->resample_frames = frames;
	playback->resample_data[0] = (uint8_t *)monitor->buf.array;
	return frames;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef ACTUALLY_DEFINE_GUID
#undef do_log
#undef warn
#undef info
