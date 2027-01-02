/* Test-only oracle: the unmodified
 * libobs/audio-monitoring/win32/wasapi-output.c.h (#6800), both halves - the
 * lifecycle half and the playback half - with the functions the Rust shims
 * also define renamed to oracle_* so the two link next to each other, over a
 * fake COM host: the IMMDeviceEnumerator, IMMDevice, IAudioClient3 (also used
 * as the IAudioClient) and IAudioRenderClient are plain structs whose first
 * member is their vtable, so the file's real COM calls run against them and
 * every call it makes is recorded in order.
 *
 * The lifecycle scenarios leave the low-latency probe at its defaults (no
 * minimum engine period), so the C takes its legacy Initialize() fallback and
 * the two blocks stay comparable without asserting the probe's internals. The
 * probe's own driver, oracle_wasapi_probe_run(), sets the knobs and records
 * the probe's steps alone; the playback's, oracle_wasapi_playback_run(), runs
 * one packet through on_audio_playback(). The resampler, the audio output info
 * and the source settings are fakes because none of them is either unit: the
 * file only creates and destroys the resampler, inits it from the output's
 * format and hands it the packet.
 *
 * The renamed calls' declarations come from the real headers through
 * wasapi_output_host.h, so their signatures cannot drift from libobs. */
#include "wasapi_output_host.h"

/* ---- the trace ------------------------------------------------------ */

#define ORACLE_WASAPI_TRACE_MAX 512

static const char *trace_events[ORACLE_WASAPI_TRACE_MAX];
static size_t trace_len;

/* The probe's window: a probe run records the probe's own steps and nothing
 * around them, so its trace is comparable with the Rust core's. The window
 * opens once the mix format is in hand and shuts at the first event that is
 * not one of the probe's; 2 keeps it shut for the rest of the call. */
static int probe_window;
static int probe_requested;

static int probe_event(const char *event)
{
	static const char *const events[] = {
		"query_client3",
		"get_shared_mode_engine_period",
		"initialize_shared_audio_stream",
		"release_client3",
		"initialize_stream",
		"log",
	};
	size_t i;

	for (i = 0; i < sizeof(events) / sizeof(events[0]); i++) {
		if (strcmp(event, events[i]) == 0)
			return 1;
	}
	return 0;
}

/* A probe step's call, recorded only while its window is open: the lifecycle
 * runs the same COM calls and its own traces stay exactly what they were. */
static void probe_trace(const char *event)
{
	if (probe_window == 1)
		oracle_wasapi_trace(event);
}

void oracle_wasapi_trace(const char *event)
{
	if (probe_window == 2)
		return;
	if (probe_window == 1 && !probe_event(event)) {
		probe_window = 2;
		return;
	}
	if (trace_len < ORACLE_WASAPI_TRACE_MAX)
		trace_events[trace_len++] = event;
}

size_t oracle_wasapi_trace_len(void)
{
	return trace_len;
}

const char *oracle_wasapi_trace_at(size_t index)
{
	return index < trace_len ? trace_events[index] : "";
}

/* ---- the source, its settings and the audio output ------------------ */

static struct obs_core *fake_core;
static struct obs_source *fake_source;
static struct audio_monitor *fake_monitor;
static struct audio_output_info fake_info;
static struct obs_data *fake_settings;
static const char *fake_settings_device_id;
static int fake_callback;

struct obs_core *oracle_wasapi_obs;

/* `monitoring_device_id` is a `char *`; the C compares it with strcmp. */
static char default_id[] = "default";
static char speaker_id[] = "speaker-id";
static char new_device_id[] = "new-device";
static char opened_device_id[128];
static int device_change_on_get_device;
static int device_change_on_start;
static int device_fail_once;

enum fail_step {
	STEP_NONE = 0,
	STEP_ENUMERATOR,
	STEP_DEVICE,
	STEP_ACTIVATE,
	STEP_MIX_FORMAT,
	STEP_BUFFER_SIZE,
};

static int fail_step;

/* No product code names this interface any more (#8000); the fake client still
 * offers it, so the parity test sees it if the C ever asks. */
static const GUID oracle_iid_audio_client3 = {0x7ED4EE07,
					      0x8E67,
					      0x4CD4,
					      {0x8C, 0x1A, 0x2B, 0x7A, 0x59, 0x87, 0xAD, 0x42}};

/* The IAudioClient3 probe's knobs (#6800, unit B): whether QueryInterface
 * hands the interface out, what the engine period says and what
 * InitializeSharedAudioStream() answers. Their defaults are the lifecycle's
 * world (the interface exists, the minimum period is 0, so the C takes the
 * legacy fallback) and a probe scenario sets the ones it needs. */
static int probe_has_client3 = 1;
static HRESULT probe_engine_period_hr = S_OK;
static UINT32 probe_min_period;
static HRESULT probe_shared_hr = E_NOTIMPL;

/* What the two Initialize() calls were given, so the test can compare them
 * across the two sides: the frames of the low-latency call and the buffer
 * duration of the legacy one, 0 when the call was never made. */
static UINT32 probe_shared_period;
static REFERENCE_TIME probe_legacy_duration;

/* What the legacy Initialize() answers, the probe's last step: 0 takes the C
 * to `Failed to initialize:` and out of audio_monitor_init_wasapi(). */
static int initialize_stream_ok = 1;

/* The playback path's knobs and buffers (#6800, unit C). The defaults are a
 * healthy stream: the lock is free, the source is active at volume 1, the
 * resampler and all three COM calls succeed, the clock reads one second and
 * the packet arrives at that same timestamp. A scenario sets what it needs;
 * the Rust fake of tests/audio_monitoring/wasapi_fake.rs has the same knobs. */
#define PLAYBACK_CHANNELS 2
#define PLAYBACK_MAX_FRAMES 256
#define PLAYBACK_MAX_SAMPLES (PLAYBACK_MAX_FRAMES * PLAYBACK_CHANNELS)

static int playback_try_lock = 1;
static int playback_activate_refs = 1;
static float playback_user_volume = 1.0f;
static int playback_resample = 1;
static uint32_t playback_resample_frames = 64;
static uint64_t playback_ts_offset;
static HRESULT playback_padding_hr = S_OK;
static UINT32 playback_padding;
static int playback_source_has_video;
static int playback_decoupled;
static HRESULT playback_get_buffer_hr = S_OK;
static HRESULT playback_release_buffer_hr = S_OK;
static uint64_t playback_now_ns;
static uint64_t playback_last_frame_ts;
static int64_t playback_sync_offset;
static uint64_t playback_timestamp;

static uint8_t playback_input[PLAYBACK_MAX_SAMPLES * sizeof(float)];
static float playback_resample_buffer[PLAYBACK_MAX_SAMPLES];
static float playback_output[PLAYBACK_MAX_SAMPLES];
static UINT32 playback_output_frames;
static double playback_output_checksum;

const char *oracle_wasapi_obs_source_get_name(const obs_source_t *source)
{
	UNUSED_PARAMETER(source);
	return "source";
}

obs_data_t *oracle_wasapi_obs_source_get_settings(const obs_source_t *source)
{
	UNUSED_PARAMETER(source);
	return (obs_data_t *)fake_settings;
}

const char *oracle_wasapi_obs_data_get_string(obs_data_t *data, const char *name)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(name);
	return fake_settings_device_id;
}

void oracle_wasapi_obs_data_release(obs_data_t *data)
{
	UNUSED_PARAMETER(data);
}

/* get_default_id() of wasapi-enum-devices.c.h: CoCreateInstance() of the
 * enumerator, GetDefaultAudioEndpoint(eRender, eConsole) and GetId(), whose
 * failure path leaves the one-byte empty string it allocates. The fake
 * device's GetId() is E_NOTIMPL (device_get_id), so that is the id the fake
 * endpoint reports. The core makes none of these calls, so they stay out of
 * the trace. */
static void get_default_id(char **p_id)
{
	if (*p_id)
		return;

	*p_id = bzalloc(1);
}

/* devices_match() of wasapi-enum-devices.c.h: NULL is no match, "default" on
 * either side is the default endpoint's id, then the ids are compared. */
bool oracle_wasapi_devices_match(const char *id1, const char *id2)
{
	char *resolved_id = NULL;
	bool match;

	oracle_wasapi_trace("self_monitor_matches");
	if (!id1 || !id2)
		return false;

	if (strcmp(id1, "default") == 0) {
		get_default_id(&resolved_id);
		id1 = resolved_id;
	}
	if (strcmp(id2, "default") == 0) {
		get_default_id(&resolved_id);
		id2 = resolved_id;
	}

	match = strcmp(id1, id2) == 0;
	bfree(resolved_id);

	return match;
}

void oracle_wasapi_obs_source_add_audio_capture_callback(obs_source_t *source, obs_source_audio_capture_t callback,
							 void *param)
{
	UNUSED_PARAMETER(source);
	UNUSED_PARAMETER(callback);
	UNUSED_PARAMETER(param);
	oracle_wasapi_trace("add_callback");
	fake_callback = 1;
}

void oracle_wasapi_obs_source_remove_audio_capture_callback(obs_source_t *source, obs_source_audio_capture_t callback,
							    void *param)
{
	UNUSED_PARAMETER(source);
	UNUSED_PARAMETER(callback);
	UNUSED_PARAMETER(param);
	oracle_wasapi_trace("remove_callback");
	fake_callback = 0;
}

const struct audio_output_info *oracle_wasapi_audio_output_get_info(const audio_t *audio)
{
	UNUSED_PARAMETER(audio);
	oracle_wasapi_trace("output_info");
	return &fake_info;
}

/* The last line the file logged, formatted the way blog() formats it: a probe
 * scenario compares its text with the Rust core's. */
static char last_log[ORACLE_WASAPI_TRACE_MAX];

void oracle_wasapi_blog(int level, const char *format, ...)
{
	va_list args;

	UNUSED_PARAMETER(level);
	oracle_wasapi_trace("log");
	va_start(args, format);
	vsnprintf(last_log, sizeof(last_log), format, args);
	va_end(args);
}

size_t oracle_wasapi_utf8_to_wcs(const char *str, size_t len, wchar_t *dst, size_t dst_size)
{
	size_t i = 0;

	if (!str || !dst || dst_size == 0)
		return 0;
	if (len == 0)
		len = strlen(str);
	for (; i < len && i + 1 < dst_size; i++)
		dst[i] = (wchar_t)(unsigned char)str[i];
	dst[i] = 0;
	return i;
}

static unsigned char fake_resampler[1];

audio_resampler_t *oracle_wasapi_audio_resampler_create(const struct resample_info *dst,
							const struct resample_info *src)
{
	UNUSED_PARAMETER(src);
	oracle_wasapi_trace("resampler_create");
	return dst ? (audio_resampler_t *)fake_resampler : NULL;
}

void oracle_wasapi_audio_resampler_destroy(audio_resampler_t *resampler)
{
	UNUSED_PARAMETER(resampler);
	oracle_wasapi_trace("resampler_destroy");
}

/* The playback half's resampler and sync offset. The resampler hands the
 * adapter its own buffer of the configured frame count, filled with a ramp
 * the Rust fake fills the same way, and records the step. */
bool oracle_wasapi_audio_resampler_resample(audio_resampler_t *resampler, uint8_t *output[], uint32_t *out_frames,
					    uint64_t *ts_offset, const uint8_t *const input[], uint32_t in_frames)
{
	uint32_t i;
	uint32_t samples;

	UNUSED_PARAMETER(resampler);
	UNUSED_PARAMETER(input);
	UNUSED_PARAMETER(in_frames);
	oracle_wasapi_trace("resample");
	if (!playback_resample)
		return false;

	samples = playback_resample_frames * PLAYBACK_CHANNELS;
	for (i = 0; i < samples; i++)
		playback_resample_buffer[i] = (float)(i + 1);

	if (output)
		output[0] = (uint8_t *)playback_resample_buffer;
	if (out_frames)
		*out_frames = playback_resample_frames;
	if (ts_offset)
		*ts_offset = playback_ts_offset;
	return true;
}

int64_t oracle_wasapi_obs_source_get_sync_offset(const obs_source_t *source)
{
	UNUSED_PARAMETER(source);
	oracle_wasapi_trace("sync_offset");
	return playback_sync_offset;
}

uint64_t oracle_wasapi_os_gettime_ns(void)
{
	oracle_wasapi_trace("now_ns");
	return playback_now_ns;
}

int oracle_wasapi_mutex_lock(pthread_mutex_t *mutex)
{
	UNUSED_PARAMETER(mutex);
	return 0;
}

int oracle_wasapi_mutex_unlock(pthread_mutex_t *mutex)
{
	UNUSED_PARAMETER(mutex);
	return 0;
}

/* ---- the COM objects ------------------------------------------------ */

struct fake_enumerator {
	const IMMDeviceEnumeratorVtbl *lpVtbl;
};

struct fake_device {
	const IMMDeviceVtbl *lpVtbl;
};

struct fake_client {
	const IAudioClient3Vtbl *lpVtbl;
};

struct fake_render {
	const IAudioRenderClientVtbl *lpVtbl;
};

static struct fake_enumerator fake_enumerator_object;
static struct fake_device fake_device_object;
static struct fake_client fake_client_object;
static struct fake_client fake_client3_object;
static struct fake_render fake_render_object;
static WAVEFORMATEXTENSIBLE fake_format;

static HRESULT STDMETHODCALLTYPE unknown_query_interface(void *self, REFIID riid, void **out)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(riid);
	if (!out)
		return E_POINTER;
	*out = NULL;
	return E_NOINTERFACE;
}

static ULONG STDMETHODCALLTYPE unknown_add_ref(void *self)
{
	UNUSED_PARAMETER(self);
	return 1;
}

static ULONG STDMETHODCALLTYPE unknown_release(void *self)
{
	UNUSED_PARAMETER(self);
	return 1;
}

/* The vtable entries keep their interface's own `This` type, which is why the
 * four generics above are separate copies. */

static HRESULT STDMETHODCALLTYPE enumerator_qi(IMMDeviceEnumerator *self, REFIID riid, void **out)
{
	return unknown_query_interface(self, riid, out);
}

static ULONG STDMETHODCALLTYPE enumerator_add_ref(IMMDeviceEnumerator *self)
{
	return unknown_add_ref(self);
}

static ULONG STDMETHODCALLTYPE enumerator_release(IMMDeviceEnumerator *self)
{
	/* The C's `fail:` label: its only unconditional statement is
	 * `safe_release(immde)`, so the label is the enumerator's release. */
	oracle_wasapi_trace("finish_init");
	return unknown_release(self);
}

static HRESULT STDMETHODCALLTYPE enumerator_enum(IMMDeviceEnumerator *self, EDataFlow flow, DWORD state,
						 IMMDeviceCollection **out)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(flow);
	UNUSED_PARAMETER(state);
	UNUSED_PARAMETER(out);
	return E_NOTIMPL;
}

static void record_opened_device_id(LPCWSTR id)
{
	size_t i = 0;

	if (!id) {
		opened_device_id[0] = '\0';
		return;
	}
	for (; i + 1 < sizeof(opened_device_id) && id[i]; i++)
		opened_device_id[i] = (char)id[i];
	opened_device_id[i] = '\0';
}
static HRESULT STDMETHODCALLTYPE enumerator_default_endpoint(IMMDeviceEnumerator *self, EDataFlow flow, ERole role,
							     IMMDevice **out)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(flow);
	UNUSED_PARAMETER(role);
	oracle_wasapi_trace("get_default_endpoint");
	snprintf(opened_device_id, sizeof(opened_device_id), "default");
	if (!out)
		return E_POINTER;
	if (fail_step == STEP_DEVICE)
		return E_FAIL;
	*out = (IMMDevice *)&fake_device_object;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE enumerator_get_device(IMMDeviceEnumerator *self, LPCWSTR id, IMMDevice **out)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_trace("get_device");
	record_opened_device_id(id);
	if (device_change_on_get_device) {
		obs->audio.monitoring_device_id = new_device_id;
		device_change_on_get_device = 0;
	}
	if (!out)
		return E_POINTER;
	if (fail_step == STEP_DEVICE || device_fail_once) {
		device_fail_once = 0;
		return E_FAIL;
	}
	*out = (IMMDevice *)&fake_device_object;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE enumerator_register(IMMDeviceEnumerator *self, IMMNotificationClient *client)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(client);
	return E_NOTIMPL;
}

static HRESULT STDMETHODCALLTYPE enumerator_unregister(IMMDeviceEnumerator *self, IMMNotificationClient *client)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(client);
	return E_NOTIMPL;
}

static HRESULT STDMETHODCALLTYPE device_qi(IMMDevice *self, REFIID riid, void **out)
{
	return unknown_query_interface(self, riid, out);
}

static ULONG STDMETHODCALLTYPE device_add_ref(IMMDevice *self)
{
	return unknown_add_ref(self);
}

static ULONG STDMETHODCALLTYPE device_release(IMMDevice *self)
{
	oracle_wasapi_trace("release_device");
	return unknown_release(self);
}

static HRESULT STDMETHODCALLTYPE device_activate(IMMDevice *self, REFIID iid, DWORD clsctx, PROPVARIANT *params,
						 void **out)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(iid);
	UNUSED_PARAMETER(clsctx);
	UNUSED_PARAMETER(params);
	oracle_wasapi_trace("activate");
	if (!out)
		return E_POINTER;
	if (fail_step == STEP_ACTIVATE)
		return E_FAIL;
	*out = (IAudioClient *)&fake_client_object;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE device_open_store(IMMDevice *self, DWORD access, IPropertyStore **out)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(access);
	UNUSED_PARAMETER(out);
	return E_NOTIMPL;
}

static HRESULT STDMETHODCALLTYPE device_get_id(IMMDevice *self, LPWSTR *id)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(id);
	return E_NOTIMPL;
}

static HRESULT STDMETHODCALLTYPE device_get_state(IMMDevice *self, DWORD *state)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(state);
	return E_NOTIMPL;
}

static HRESULT STDMETHODCALLTYPE client_qi(IAudioClient3 *self, REFIID riid, void **out)
{
	UNUSED_PARAMETER(self);
	if (!out)
		return E_POINTER;
	*out = NULL;
	if (IsEqualIID(riid, &oracle_iid_audio_client3)) {
		probe_trace("query_client3");
		if (!probe_has_client3)
			return E_NOINTERFACE;
		*out = (IAudioClient3 *)&fake_client3_object;
		return S_OK;
	}
	return E_NOINTERFACE;
}

static ULONG STDMETHODCALLTYPE client_add_ref(IAudioClient3 *self)
{
	return unknown_add_ref(self);
}

static ULONG STDMETHODCALLTYPE client_release(IAudioClient3 *self)
{
	/* The probe releases its own IAudioClient3 pointer, which is a second
	 * object; only the client the monitor keeps is the traced step. */
	if ((void *)self == (void *)&fake_client_object)
		oracle_wasapi_trace("release_client");
	else if ((void *)self == (void *)&fake_client3_object)
		probe_trace("release_client3");
	return unknown_release(self);
}

static HRESULT STDMETHODCALLTYPE client_initialize(IAudioClient3 *self, AUDCLNT_SHAREMODE mode, DWORD flags,
						   REFERENCE_TIME duration, REFERENCE_TIME periodicity,
						   const WAVEFORMATEX *format, LPCGUID session)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(mode);
	UNUSED_PARAMETER(flags);
	UNUSED_PARAMETER(periodicity);
	UNUSED_PARAMETER(format);
	UNUSED_PARAMETER(session);
	probe_legacy_duration = duration;
	oracle_wasapi_trace("initialize_stream");
	if (!initialize_stream_ok)
		return E_FAIL;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_get_buffer_size(IAudioClient3 *self, UINT32 *frames)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_trace("buffer_size");
	if (!frames)
		return E_POINTER;
	*frames = 480;
	if (fail_step == STEP_BUFFER_SIZE)
		return E_FAIL;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_get_stream_latency(IAudioClient3 *self, REFERENCE_TIME *latency)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(latency);
	return E_NOTIMPL;
}

static HRESULT STDMETHODCALLTYPE client_get_current_padding(IAudioClient3 *self, UINT32 *padding)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_trace("get_current_padding");
	if (!padding)
		return E_POINTER;
	*padding = playback_padding;
	return playback_padding_hr;
}

static HRESULT STDMETHODCALLTYPE client_is_format_supported(IAudioClient3 *self, AUDCLNT_SHAREMODE mode,
							    const WAVEFORMATEX *format, WAVEFORMATEX **closest)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(mode);
	UNUSED_PARAMETER(format);
	if (closest)
		*closest = NULL;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_get_mix_format(IAudioClient3 *self, WAVEFORMATEX **format)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_trace("get_mix_format");
	if (!format)
		return E_POINTER;
	if (fail_step == STEP_MIX_FORMAT)
		return E_FAIL;
	*format = (WAVEFORMATEX *)malloc(sizeof(fake_format));
	if (!*format)
		return E_OUTOFMEMORY;
	memcpy(*format, &fake_format, sizeof(fake_format));
	/* The probe's window opens here: from the mix format on, a probe run
	 * records its own steps and the lifecycle's trace is untouched. */
	if (probe_requested) {
		trace_len = 0;
		probe_window = 1;
	}
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_get_device_period(IAudioClient3 *self, REFERENCE_TIME *default_period,
							  REFERENCE_TIME *min_period)
{
	UNUSED_PARAMETER(self);
	if (default_period)
		*default_period = 100000;
	if (min_period)
		*min_period = 100000;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_start(IAudioClient3 *self)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_trace("start");
	if (device_change_on_start) {
		obs->audio.monitoring_device_id = new_device_id;
		device_change_on_start = 0;
	}
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_stop(IAudioClient3 *self)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_trace("stop");
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_reset(IAudioClient3 *self)
{
	UNUSED_PARAMETER(self);
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_set_event_handle(IAudioClient3 *self, HANDLE event)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(event);
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_get_service(IAudioClient3 *self, REFIID iid, void **out)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(iid);
	oracle_wasapi_trace("get_render_client");
	if (!out)
		return E_POINTER;
	*out = (IAudioRenderClient *)&fake_render_object;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_is_offload_capable(IAudioClient3 *self, AUDIO_STREAM_CATEGORY category,
							   BOOL *capable)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(category);
	if (capable)
		*capable = FALSE;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE client_set_properties(IAudioClient3 *self, const AudioClientProperties *properties)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(properties);
	return E_NOTIMPL;
}

static HRESULT STDMETHODCALLTYPE client_get_buffer_size_limits(IAudioClient3 *self, const WAVEFORMATEX *format,
							       BOOL exclusive, REFERENCE_TIME *min_duration,
							       REFERENCE_TIME *max_duration)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(format);
	UNUSED_PARAMETER(exclusive);
	UNUSED_PARAMETER(min_duration);
	UNUSED_PARAMETER(max_duration);
	return E_NOTIMPL;
}

/* The engine's shared-mode period range. Its minimum is 0 by default, which
 * is the lifecycle's world: the C's probe gate
 * (`SUCCEEDED(hr3) && min_period > 0`) is then false and it takes the legacy
 * Initialize() every time. */
static HRESULT STDMETHODCALLTYPE client_get_shared_period(IAudioClient3 *self, const WAVEFORMATEX *format,
							  UINT32 *default_period, UINT32 *fundamental_period,
							  UINT32 *min_period, UINT32 *max_period)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(format);
	probe_trace("get_shared_mode_engine_period");
	if (default_period)
		*default_period = 0;
	if (fundamental_period)
		*fundamental_period = 0;
	if (min_period)
		*min_period = probe_min_period;
	if (max_period)
		*max_period = 0;
	return probe_engine_period_hr;
}

static HRESULT STDMETHODCALLTYPE client_get_current_shared_period(IAudioClient3 *self, WAVEFORMATEX **format,
								  UINT32 *period)
{
	UNUSED_PARAMETER(self);
	if (format)
		*format = NULL;
	if (period)
		*period = 0;
	return E_NOTIMPL;
}

static HRESULT STDMETHODCALLTYPE client_initialize_shared(IAudioClient3 *self, DWORD flags, UINT32 period,
							  const WAVEFORMATEX *format, LPCGUID session)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(flags);
	UNUSED_PARAMETER(format);
	UNUSED_PARAMETER(session);
	probe_trace("initialize_shared_audio_stream");
	probe_shared_period = period;
	return probe_shared_hr;
}

static HRESULT STDMETHODCALLTYPE render_qi(IAudioRenderClient *self, REFIID riid, void **out)
{
	return unknown_query_interface(self, riid, out);
}

static ULONG STDMETHODCALLTYPE render_add_ref(IAudioRenderClient *self)
{
	return unknown_add_ref(self);
}

static ULONG STDMETHODCALLTYPE render_release(IAudioRenderClient *self)
{
	oracle_wasapi_trace("release_render");
	return unknown_release(self);
}

static HRESULT STDMETHODCALLTYPE render_get_buffer(IAudioRenderClient *self, UINT32 frames, BYTE **data)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_trace("get_buffer");
	if (data)
		*data = NULL;
	if (FAILED(playback_get_buffer_hr))
		return playback_get_buffer_hr;
	if (!data)
		return E_POINTER;
	if (frames > PLAYBACK_MAX_FRAMES)
		return E_INVALIDARG;
	playback_output_frames = frames;
	*data = (BYTE *)playback_output;
	return S_OK;
}

/* ReleaseBuffer() is where the C's write is complete, so the output the
 * scenario compares is read here: the frames it hands the device and the sum
 * of the floats it wrote, which the Rust fake records the same way. */
static HRESULT STDMETHODCALLTYPE render_release_buffer(IAudioRenderClient *self, UINT32 frames, DWORD flags)
{
	uint32_t i;
	uint32_t samples = frames * PLAYBACK_CHANNELS;

	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(flags);
	oracle_wasapi_trace("release_buffer");
	playback_output_frames = frames;
	playback_output_checksum = 0.0;
	for (i = 0; i < samples; i++)
		playback_output_checksum += (double)playback_output[i];
	return playback_release_buffer_hr;
}

static IMMDeviceEnumeratorVtbl enumerator_vtbl;
static IMMDeviceVtbl device_vtbl;
static IAudioClient3Vtbl client_vtbl;
static IAudioRenderClientVtbl render_vtbl;

static void init_vtables(void)
{
	enumerator_vtbl.QueryInterface = enumerator_qi;
	enumerator_vtbl.AddRef = enumerator_add_ref;
	enumerator_vtbl.Release = enumerator_release;
	enumerator_vtbl.EnumAudioEndpoints = enumerator_enum;
	enumerator_vtbl.GetDefaultAudioEndpoint = enumerator_default_endpoint;
	enumerator_vtbl.GetDevice = enumerator_get_device;
	enumerator_vtbl.RegisterEndpointNotificationCallback = enumerator_register;
	enumerator_vtbl.UnregisterEndpointNotificationCallback = enumerator_unregister;

	device_vtbl.QueryInterface = device_qi;
	device_vtbl.AddRef = device_add_ref;
	device_vtbl.Release = device_release;
	device_vtbl.Activate = device_activate;
	device_vtbl.OpenPropertyStore = device_open_store;
	device_vtbl.GetId = device_get_id;
	device_vtbl.GetState = device_get_state;

	client_vtbl.QueryInterface = client_qi;
	client_vtbl.AddRef = client_add_ref;
	client_vtbl.Release = client_release;
	client_vtbl.Initialize = client_initialize;
	client_vtbl.GetBufferSize = client_get_buffer_size;
	client_vtbl.GetStreamLatency = client_get_stream_latency;
	client_vtbl.GetCurrentPadding = client_get_current_padding;
	client_vtbl.IsFormatSupported = client_is_format_supported;
	client_vtbl.GetMixFormat = client_get_mix_format;
	client_vtbl.GetDevicePeriod = client_get_device_period;
	client_vtbl.Start = client_start;
	client_vtbl.Stop = client_stop;
	client_vtbl.Reset = client_reset;
	client_vtbl.SetEventHandle = client_set_event_handle;
	client_vtbl.GetService = client_get_service;
	client_vtbl.IsOffloadCapable = client_is_offload_capable;
	client_vtbl.SetClientProperties = client_set_properties;
	client_vtbl.GetBufferSizeLimits = client_get_buffer_size_limits;
	client_vtbl.GetSharedModeEnginePeriod = client_get_shared_period;
	client_vtbl.GetCurrentSharedModeEnginePeriod = client_get_current_shared_period;
	client_vtbl.InitializeSharedAudioStream = client_initialize_shared;

	render_vtbl.QueryInterface = render_qi;
	render_vtbl.AddRef = render_add_ref;
	render_vtbl.Release = render_release;
	render_vtbl.GetBuffer = render_get_buffer;
	render_vtbl.ReleaseBuffer = render_release_buffer;

	fake_enumerator_object.lpVtbl = &enumerator_vtbl;
	fake_device_object.lpVtbl = &device_vtbl;
	fake_client_object.lpVtbl = &client_vtbl;
	fake_client3_object.lpVtbl = &client_vtbl;
	fake_render_object.lpVtbl = &render_vtbl;
}

/* The file's two COM entry points. wasapi_output_host.h renames the calls
 * after the real declarations, which keep their `dllimport`, so these plain
 * definitions never meet them. */
HRESULT oracle_wasapi_co_create_instance(REFCLSID clsid, LPUNKNOWN outer, DWORD clsctx, REFIID iid, void **out)
{
	UNUSED_PARAMETER(clsid);
	UNUSED_PARAMETER(outer);
	UNUSED_PARAMETER(clsctx);
	UNUSED_PARAMETER(iid);
	oracle_wasapi_trace("create_enumerator");
	if (!out)
		return E_POINTER;
	if (fail_step == STEP_ENUMERATOR)
		return E_FAIL;
	init_vtables();
	*out = (IMMDeviceEnumerator *)&fake_enumerator_object;
	return S_OK;
}

void oracle_wasapi_co_task_mem_free(void *mem)
{
	free(mem);
}

/* ---- the file under test -------------------------------------------- */

/* The two steps of the files that have no call of their own: `deque_free()` is
 * a static inline and `da_free()` a macro, so their calls are routed through
 * these wrappers, which record them. The files are included last so that every
 * fake above is defined before them, and the lifecycle half first so that its
 * two definitions the playback half calls are in place before it. */
void oracle_wasapi_free_buffer(struct darray *buf)
{
	oracle_wasapi_trace("buffer_free");
	darray_free(buf);
}

void oracle_wasapi_deque_free(struct deque *dq)
{
	oracle_wasapi_trace("deque_free");
	deque_free(dq);
}

/* `DARRAY(T)` is a struct type of its own per expansion, so the buffer wrapper
 * takes the `struct darray` that `da_free(monitor->buf)` - the same
 * `darray_free(&(monitor->buf).da)` - would hand to `darray_free()`. */
/* `da_free()` comes from darray.h, which the pch includes. */
#undef da_free
#define deque_free(dq) oracle_wasapi_deque_free(dq)
#define da_free(d) oracle_wasapi_free_buffer(&(d).da)

#include "audio-monitoring/win32/wasapi-output-monitor.c.h"
#include "audio-monitoring/win32/wasapi-output.c.h"

/* ---- the driver ----------------------------------------------------- */

static int field_sample_rate;
static int field_channels;
static int field_has_client;
static int field_has_render;
static int field_has_resampler;
static int field_ignored;
static int field_source_has_video;
static int field_callback;
static int field_registered;
static int field_created;
static int field_stream_lost;
static int64_t field_retry_wait;
static int64_t field_retry_at;

static void record(void)
{
	if (!fake_monitor) {
		field_sample_rate = 0;
		field_channels = 0;
		field_has_client = 0;
		field_has_render = 0;
		field_has_resampler = 0;
		field_ignored = 0;
		field_source_has_video = 0;
		field_callback = 0;
		field_registered = 0;
		field_created = 0;
		field_stream_lost = 0;
		field_retry_wait = 0;
		field_retry_at = 0;
		return;
	}
	field_created = 1;
	field_sample_rate = (int)fake_monitor->sample_rate;
	field_channels = (int)fake_monitor->channels;
	field_has_client = fake_monitor->client != NULL;
	field_has_render = fake_monitor->render != NULL;
	field_has_resampler = fake_monitor->resampler != NULL;
	field_ignored = fake_monitor->ignore;
	field_source_has_video = fake_monitor->source_has_video;
	field_callback = fake_callback;
	field_registered = (int)obs->audio.monitors.num;
	field_stream_lost = fake_monitor->stream_lost;
	field_retry_wait = (int64_t)fake_monitor->retry_wait;
	field_retry_at = (int64_t)fake_monitor->retry_at;
}

/* The host every scenario starts from: one core, one source without video, a
 * stereo 48 kHz mix format and a 44.1 kHz output, with the probe's window
 * shut. */
static void setup_host(void)
{
	trace_len = 0;
	playback_now_ns = 1000000000;
	fake_monitor = NULL;
	fake_callback = 0;
	fail_step = STEP_NONE;
	device_change_on_get_device = 0;
	device_fail_once = 0;
	device_change_on_start = 0;
	opened_device_id[0] = '\0';
	probe_window = 0;
	probe_requested = 0;
	init_vtables();

	fake_core = calloc(1, sizeof(struct obs_core));
	obs = fake_core;

	fake_source = calloc(1, sizeof(struct obs_source));
	fake_source->info.output_flags = 0;

	fake_format.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
	fake_format.Format.nChannels = 2;
	fake_format.Format.nSamplesPerSec = 48000;
	fake_format.Format.wBitsPerSample = 32;
	fake_format.Format.cbSize = (WORD)(sizeof(WAVEFORMATEXTENSIBLE) - sizeof(WAVEFORMATEX));
	fake_format.Samples.wValidBitsPerSample = 32;
	fake_format.dwChannelMask = 0;

	fake_info.samples_per_sec = 44100;
	fake_info.speakers = SPEAKERS_STEREO;
	fake_info.format = AUDIO_FORMAT_FLOAT_PLANAR;

	fake_settings_device_id = NULL;
}

static void teardown_host(void)
{
	free(fake_source);
	free(fake_core);
	obs = NULL;
}

void oracle_wasapi_run(int scenario)
{
	setup_host();

	switch (scenario) {
	case ORACLE_WASAPI_INIT_FAILS_AT_BUFFER_SIZE:
		obs->audio.monitoring_device_id = default_id;
		fail_step = STEP_BUFFER_SIZE;
		break;
	case ORACLE_WASAPI_IGNORED_SELF_MONITOR:
		obs->audio.monitoring_device_id = default_id;
		fake_source->info.output_flags = OBS_SOURCE_DO_NOT_SELF_MONITOR;
		fake_settings_device_id = "default";
		break;
	case ORACLE_WASAPI_NO_DEVICE_ID:
		obs->audio.monitoring_device_id = NULL;
		break;
	case ORACLE_WASAPI_EXPLICIT_ENDPOINT_FAILS:
		obs->audio.monitoring_device_id = speaker_id;
		fail_step = STEP_DEVICE;
		break;
	case ORACLE_WASAPI_CREATE_RETRIES_ON_DEVICE_CHANGE:
		obs->audio.monitoring_device_id = speaker_id;
		device_change_on_start = 1;
		break;
	case ORACLE_WASAPI_RESET_RETRIES_ON_DEVICE_CHANGE:
		obs->audio.monitoring_device_id = speaker_id;
		break;
	case ORACLE_WASAPI_CREATE_OPEN_FAILS_THEN_DEVICE_CHANGES:
		obs->audio.monitoring_device_id = speaker_id;
		device_fail_once = 1;
		device_change_on_get_device = 1;
		break;
	default:
		obs->audio.monitoring_device_id = default_id;
		break;
	}

	fake_monitor = oracle_wasapi_monitor_create(fake_source);
	record();

	if (fake_monitor) {
		if (scenario == ORACLE_WASAPI_CREATE_AND_DESTROY) {
			oracle_wasapi_monitor_reset(fake_monitor);
			record();
		} else if (scenario == ORACLE_WASAPI_RESET_RETRIES_ON_DEVICE_CHANGE) {
			trace_len = 0;
			device_change_on_start = 1;
			oracle_wasapi_monitor_reset(fake_monitor);
			record();
		}
		oracle_wasapi_monitor_destroy(fake_monitor);
	}

	teardown_host();
}

/* ---- the probe's driver --------------------------------------------- */

static int probe_initialized;

/* One audio_monitor_init_wasapi() of the C reference on a zeroed monitor, from
 * the default endpoint, with the probe's knobs set as the scenario asks. The
 * probe block it runs is the one wasapi-output-probe.c.h holds, and only the
 * probe's own steps stay in the trace. */
void oracle_wasapi_probe_run(int scenario)
{
	struct audio_monitor monitor;

	setup_host();
	obs->audio.monitoring_device_id = default_id;

	probe_has_client3 = 1;
	probe_engine_period_hr = S_OK;
	probe_min_period = 0;
	probe_shared_hr = E_NOTIMPL;
	probe_shared_period = 0;
	probe_legacy_duration = 0;
	initialize_stream_ok = 1;
	last_log[0] = 0;

	switch (scenario) {
	case ORACLE_WASAPI_PROBE_LOW_LATENCY:
		probe_min_period = 240;
		probe_shared_hr = S_OK;
		break;
	case ORACLE_WASAPI_PROBE_NO_CLIENT3:
		probe_has_client3 = 0;
		break;
	case ORACLE_WASAPI_PROBE_ENGINE_PERIOD_FAILS:
		probe_min_period = 240;
		probe_engine_period_hr = E_FAIL;
		break;
	case ORACLE_WASAPI_PROBE_NO_MIN_PERIOD:
		break;
	case ORACLE_WASAPI_PROBE_SHARED_STREAM_FAILS:
		probe_min_period = 240;
		probe_shared_hr = E_FAIL;
		break;
	case ORACLE_WASAPI_PROBE_LEGACY_FAILS:
		initialize_stream_ok = 0;
		break;
	}

	probe_requested = 1;

	memset(&monitor, 0, sizeof(monitor));
	monitor.source = fake_source;
	probe_initialized = oracle_wasapi_audio_monitor_init_wasapi(&monitor) ? 1 : 0;

	/* The probe's window shuts here: what the C does to give the monitor back
	 * is not part of the comparison. */
	probe_requested = 0;
	probe_window = 2;

	if (monitor.render)
		monitor.render->lpVtbl->Release(monitor.render);
	if (monitor.client)
		monitor.client->lpVtbl->Release(monitor.client);
	bfree(monitor.device_id);

	teardown_host();
}

int oracle_wasapi_probe_initialized(void)
{
	return probe_initialized;
}

const char *oracle_wasapi_probe_log(void)
{
	return last_log;
}

unsigned oracle_wasapi_probe_shared_period(void)
{
	return probe_shared_period;
}

int64_t oracle_wasapi_probe_legacy_duration(void)
{
	return probe_legacy_duration;
}

/* ---- the playback path's driver ------------------------------------- */

/* The monitor the last scenario left behind, in the order of
 * enum oracle_wasapi_playback_field. */
enum { PLAYBACK_FIELD_COUNT = 14 };

static int64_t playback_fields[PLAYBACK_FIELD_COUNT];

/* One packet the way wasapi_playback_push_packet() queues it: the timestamp,
 * the frame count and the resampled floats, which the Rust fake queues the
 * same way. */
static void playback_queue_packet(struct audio_monitor *monitor, uint64_t ts, uint32_t frames)
{
	float samples[PLAYBACK_MAX_SAMPLES];
	uint32_t i;

	for (i = 0; i < frames * PLAYBACK_CHANNELS; i++)
		samples[i] = (float)(i + 1);

	deque_push_back(&monitor->delay_buffer, &ts, sizeof(ts));
	deque_push_back(&monitor->delay_buffer, &frames, sizeof(frames));
	deque_push_back(&monitor->delay_buffer, samples, frames * PLAYBACK_CHANNELS * sizeof(float));
}

static void record_playback(struct audio_monitor *monitor)
{
	uint64_t front_ts = 0;

	if (monitor->delay_buffer.size)
		deque_peek_front(&monitor->delay_buffer, &front_ts, sizeof(front_ts));
	playback_fields[ORACLE_WASAPI_PLAYBACK_QUEUE_SIZE] = (int64_t)monitor->delay_buffer.size;
	playback_fields[ORACLE_WASAPI_PLAYBACK_QUEUE_FRONT_TS] = (int64_t)front_ts;
	playback_fields[ORACLE_WASAPI_PLAYBACK_LAST_RECV_TIME] = (int64_t)monitor->last_recv_time;
	playback_fields[ORACLE_WASAPI_PLAYBACK_PREV_VIDEO_TS] = (int64_t)monitor->prev_video_ts;
	playback_fields[ORACLE_WASAPI_PLAYBACK_TIME_SINCE_PREV] = (int64_t)monitor->time_since_prev;
	playback_fields[ORACLE_WASAPI_PLAYBACK_HAS_CLIENT] = monitor->client != NULL;
	playback_fields[ORACLE_WASAPI_PLAYBACK_HAS_RENDER] = monitor->render != NULL;
	playback_fields[ORACLE_WASAPI_PLAYBACK_HAS_RESAMPLER] = monitor->resampler != NULL;
	playback_fields[ORACLE_WASAPI_PLAYBACK_BUF_SIZE] = (int64_t)monitor->buf.num;
	playback_fields[ORACLE_WASAPI_PLAYBACK_OUTPUT_FRAMES] = (int64_t)playback_output_frames;
	playback_fields[ORACLE_WASAPI_PLAYBACK_OUTPUT_CHECKSUM] = (int64_t)playback_output_checksum;
	playback_fields[ORACLE_WASAPI_PLAYBACK_STREAM_LOST] = monitor->stream_lost;
	playback_fields[ORACLE_WASAPI_PLAYBACK_RETRY_WAIT] = (int64_t)monitor->retry_wait;
	playback_fields[ORACLE_WASAPI_PLAYBACK_RETRY_AT] = (int64_t)monitor->retry_at;
}

/* One on_audio_playback() of the C reference on a monitor with a live client,
 * render client and resampler, from the same knobs the Rust fake carries. The
 * lifecycle half is not re-entered: the client is already there, so the C
 * never runs its init. */
void oracle_wasapi_playback_run(int scenario)
{
	struct audio_monitor monitor;
	struct audio_data audio;

	setup_host();
	obs->audio.monitoring_device_id = default_id;

	playback_try_lock = 1;
	playback_activate_refs = 1;
	playback_user_volume = 1.0f;
	playback_resample = 1;
	playback_resample_frames = 64;
	playback_ts_offset = 0;
	playback_padding_hr = S_OK;
	playback_padding = 0;
	playback_source_has_video = 0;
	playback_decoupled = 0;
	playback_get_buffer_hr = S_OK;
	playback_release_buffer_hr = S_OK;
	playback_now_ns = 1000000000;
	playback_last_frame_ts = 0;
	playback_sync_offset = 0;
	playback_timestamp = 1000000000;
	playback_output_frames = 0;
	playback_output_checksum = 0.0;

	fake_source->activate_refs = playback_activate_refs;
	fake_source->user_volume = playback_user_volume;
	fake_source->last_frame_ts = playback_last_frame_ts;
	fake_source->async_unbuffered = false;
	fake_source->async_decoupled = false;

	memset(&monitor, 0, sizeof(monitor));
	monitor.source = fake_source;
	monitor.client = (IAudioClient *)&fake_client_object;
	monitor.render = (IAudioRenderClient *)&fake_render_object;
	monitor.resampler = (audio_resampler_t *)fake_resampler;
	monitor.sample_rate = 48000;
	monitor.channels = PLAYBACK_CHANNELS;
	/* The playback half reads the monitor-owned snapshot, not the global. */
	monitor.device_id = default_id;
	InitializeSRWLock(&monitor.playback_mutex);
	switch (scenario) {
	case ORACLE_WASAPI_PLAYBACK_VOLUME:
		playback_user_volume = 0.5f;
		fake_source->user_volume = playback_user_volume;
		break;
	case ORACLE_WASAPI_PLAYBACK_VOLUME_WITHIN_EPSILON:
		playback_user_volume = 1.0f + 5e-5f;
		fake_source->user_volume = playback_user_volume;
		break;
	case ORACLE_WASAPI_PLAYBACK_TRY_LOCK_FAILS:
		playback_try_lock = 0;
		break;
	case ORACLE_WASAPI_PLAYBACK_NO_ACTIVATE_REFS:
		playback_activate_refs = 0;
		fake_source->activate_refs = 0;
		break;
	case ORACLE_WASAPI_PLAYBACK_RESAMPLE_FAILS:
		playback_resample = 0;
		break;
	case ORACLE_WASAPI_PLAYBACK_PADDING_FAILS:
		playback_padding_hr = E_FAIL;
		break;
	case ORACLE_WASAPI_PLAYBACK_GET_BUFFER_FAILS:
		playback_get_buffer_hr = E_FAIL;
		break;
	case ORACLE_WASAPI_PLAYBACK_RELEASE_BUFFER_FAILS:
		playback_release_buffer_hr = E_FAIL;
		break;
	case ORACLE_WASAPI_PLAYBACK_DECOUPLED:
		monitor.source_has_video = true;
		fake_source->async_unbuffered = true;
		fake_source->async_decoupled = true;
		break;
	case ORACLE_WASAPI_PLAYBACK_HOLD:
		/* The front packet is 100 ms ahead of the video: within the sync
		 * gate, so it is held rather than played. */
		monitor.source_has_video = true;
		playback_last_frame_ts = 900000000;
		fake_source->last_frame_ts = playback_last_frame_ts;
		break;
	case ORACLE_WASAPI_PLAYBACK_DRAG:
		/* The queued packet is 200 ms behind the video and another is
		 * queued after it, so it is dropped and the new one plays. */
		monitor.source_has_video = true;
		playback_last_frame_ts = 1000000000;
		fake_source->last_frame_ts = playback_last_frame_ts;
		playback_queue_packet(&monitor, 800000000, 64);
		break;
	case ORACLE_WASAPI_PLAYBACK_STALE:
		/* The queued packet arrived more than a second ago: the queue is
		 * cut before the new packet is queued. */
		monitor.source_has_video = true;
		playback_last_frame_ts = 1000000000;
		fake_source->last_frame_ts = playback_last_frame_ts;
		playback_now_ns = 1000000001;
		monitor.last_recv_time = 0;
		playback_queue_packet(&monitor, 700000000, 64);
		break;
	case ORACLE_WASAPI_PLAYBACK_STALLED:
		/* The video stood still for more than 100 ms, so the audio plays
		 * without being synced to it. */
		monitor.source_has_video = true;
		playback_last_frame_ts = 500000000;
		fake_source->last_frame_ts = playback_last_frame_ts;
		monitor.prev_video_ts = 500000000;
		monitor.time_since_prev = 100000001;
		break;
	case ORACLE_WASAPI_PLAYBACK_GET_BUFFER_FAILS_AGAIN:
		playback_get_buffer_hr = E_FAIL;
		monitor.stream_lost = true;
		break;
	case ORACLE_WASAPI_PLAYBACK_PLAYS_AGAIN:
		monitor.stream_lost = true;
		monitor.retry_wait = 4000000000;
		monitor.retry_at = 1000000000;
		break;
	case ORACLE_WASAPI_PLAYBACK_WAITS:
	case ORACLE_WASAPI_PLAYBACK_OPEN_FAILS:
	case ORACLE_WASAPI_PLAYBACK_OPEN_FAILS_AGAIN:
		fail_step = STEP_DEVICE;
		monitor.client = NULL;
		monitor.render = NULL;
		monitor.resampler = NULL;
		monitor.stream_lost = true;
		if (scenario != ORACLE_WASAPI_PLAYBACK_OPEN_FAILS) {
			monitor.retry_wait = 1000000000;
			monitor.retry_at = scenario == ORACLE_WASAPI_PLAYBACK_WAITS ? 1000000001 : 1000000000;
		}
		break;
	}

	memset(&audio, 0, sizeof(audio));
	audio.frames = 1024;
	audio.timestamp = playback_timestamp;
	audio.data[0] = playback_input;

	fake_monitor = &monitor;
	/* The scenario that wants TryAcquireSRWLockExclusive() to fail holds the
	 * real lock across the call; every other scenario finds it free. */
	if (!playback_try_lock)
		AcquireSRWLockExclusive(&monitor.playback_mutex);
	oracle_wasapi_on_audio_playback(&monitor, fake_source, &audio, false);
	if (!playback_try_lock)
		ReleaseSRWLockExclusive(&monitor.playback_mutex);
	record_playback(&monitor);

	fake_monitor = NULL;
	teardown_host();
}

int64_t oracle_wasapi_playback_field(size_t which)
{
	if (which >= PLAYBACK_FIELD_COUNT)
		return -1;
	return playback_fields[which];
}

int oracle_wasapi_sample_rate(void)
{
	return field_sample_rate;
}

int oracle_wasapi_channels(void)
{
	return field_channels;
}

int oracle_wasapi_has_client(void)
{
	return field_has_client;
}

int oracle_wasapi_has_render(void)
{
	return field_has_render;
}

int oracle_wasapi_has_resampler(void)
{
	return field_has_resampler;
}

int oracle_wasapi_ignored(void)
{
	return field_ignored;
}

int oracle_wasapi_source_has_video(void)
{
	return field_source_has_video;
}

int oracle_wasapi_callback_added(void)
{
	return field_callback;
}

int oracle_wasapi_registered(void)
{
	return field_registered;
}

int oracle_wasapi_created(void)
{
	return field_created;
}

int oracle_wasapi_stream_lost(void)
{
	return field_stream_lost;
}

int64_t oracle_wasapi_retry_wait(void)
{
	return field_retry_wait;
}

int64_t oracle_wasapi_retry_at(void)
{
	return field_retry_at;
}

const char *oracle_wasapi_opened_device_id(void)
{
	return opened_device_id;
}
