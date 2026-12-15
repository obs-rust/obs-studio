/* Test-only oracle: the unmodified
 * libobs/audio-monitoring/win32/wasapi-output.c.h (#6800, the lifecycle half),
 * with its three exported functions renamed to oracle_* so they can link next
 * to the Rust shims, over a fake COM host: the IMMDeviceEnumerator, IMMDevice,
 * IAudioClient3 (also used as the IAudioClient) and IAudioRenderClient are
 * plain structs whose first member is their vtable, so the file's real COM
 * calls run against them and every call it makes is recorded in order.
 *
 * What it does not exercise: the low-latency probe. The fake engine period is
 * 0, so the C takes its legacy Initialize() fallback every time and the two
 * blocks stay comparable without asserting the probe's internals (that is the
 * IAudioClient3 unit's test). The resampler, the audio output info and the
 * source settings are fakes because none of them is this unit: the file only
 * creates and destroys the resampler, and inits it from the output's format.
 *
 * The renamed calls' declarations come from the real headers through
 * wasapi_output_host.h, so their signatures cannot drift from libobs. */
#include "wasapi_output_host.h"

/* ---- the trace ------------------------------------------------------ */

#define ORACLE_WASAPI_TRACE_MAX 512

static const char *trace_events[ORACLE_WASAPI_TRACE_MAX];
static size_t trace_len;

void oracle_wasapi_trace(const char *event)
{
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

enum fail_step {
	STEP_NONE = 0,
	STEP_ENUMERATOR,
	STEP_DEVICE,
	STEP_ACTIVATE,
	STEP_MIX_FORMAT,
	STEP_BUFFER_SIZE,
};

static int fail_step;

/* The knob the Rust fake calls `initialize_stream`. */
static int initialize_stream_ok = 1;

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

void oracle_wasapi_blog(int level, const char *format, ...)
{
	UNUSED_PARAMETER(level);
	UNUSED_PARAMETER(format);
	oracle_wasapi_trace("log");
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

/* The playback half's calls into the resampler and the source's sync offset.
 * No scenario drives the playback path, so these exist to link it. */
bool oracle_wasapi_audio_resampler_resample(audio_resampler_t *resampler, uint8_t *output[], uint32_t *out_frames,
					    uint64_t *ts_offset, const uint8_t *const input[], uint32_t in_frames)
{
	UNUSED_PARAMETER(resampler);
	UNUSED_PARAMETER(output);
	UNUSED_PARAMETER(out_frames);
	UNUSED_PARAMETER(ts_offset);
	UNUSED_PARAMETER(input);
	UNUSED_PARAMETER(in_frames);
	return false;
}

int64_t oracle_wasapi_obs_source_get_sync_offset(const obs_source_t *source)
{
	UNUSED_PARAMETER(source);
	return 0;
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

static HRESULT STDMETHODCALLTYPE enumerator_default_endpoint(IMMDeviceEnumerator *self, EDataFlow flow, ERole role,
							     IMMDevice **out)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(flow);
	UNUSED_PARAMETER(role);
	oracle_wasapi_trace("get_default_endpoint");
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
	UNUSED_PARAMETER(id);
	oracle_wasapi_trace("get_device");
	if (!out)
		return E_POINTER;
	if (fail_step == STEP_DEVICE)
		return E_FAIL;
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
	if (IsEqualIID(riid, &IID_IAudioClient3)) {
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
	return unknown_release(self);
}

static HRESULT STDMETHODCALLTYPE client_initialize(IAudioClient3 *self, AUDCLNT_SHAREMODE mode, DWORD flags,
						   REFERENCE_TIME duration, REFERENCE_TIME periodicity,
						   const WAVEFORMATEX *format, LPCGUID session)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(mode);
	UNUSED_PARAMETER(flags);
	UNUSED_PARAMETER(duration);
	UNUSED_PARAMETER(periodicity);
	UNUSED_PARAMETER(format);
	UNUSED_PARAMETER(session);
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
	if (!padding)
		return E_POINTER;
	*padding = 0;
	return S_OK;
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

/* The fake engine period is 0, so the C's probe gate
 * (`SUCCEEDED(hr3) && min_period > 0`) is false and it takes the legacy
 * Initialize() every time. */
static HRESULT STDMETHODCALLTYPE client_get_shared_period(IAudioClient3 *self, const WAVEFORMATEX *format,
							  UINT32 *default_period, UINT32 *fundamental_period,
							  UINT32 *min_period, UINT32 *max_period)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(format);
	if (default_period)
		*default_period = 0;
	if (fundamental_period)
		*fundamental_period = 0;
	if (min_period)
		*min_period = 0;
	if (max_period)
		*max_period = 0;
	return S_OK;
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
	UNUSED_PARAMETER(period);
	UNUSED_PARAMETER(format);
	UNUSED_PARAMETER(session);
	return E_NOTIMPL;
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
	UNUSED_PARAMETER(frames);
	if (data)
		*data = NULL;
	return E_NOTIMPL;
}

static HRESULT STDMETHODCALLTYPE render_release_buffer(IAudioRenderClient *self, UINT32 frames, DWORD flags)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(frames);
	UNUSED_PARAMETER(flags);
	return S_OK;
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
}

void oracle_wasapi_run(int scenario)
{
	trace_len = 0;
	fake_monitor = NULL;
	fake_callback = 0;
	fail_step = STEP_NONE;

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
		}
		oracle_wasapi_monitor_destroy(fake_monitor);
	}

	free(fake_source);
	free(fake_core);
	obs = NULL;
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
