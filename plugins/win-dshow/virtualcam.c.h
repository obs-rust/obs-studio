#include "plugins/win-dshow/build/win-dshow-virtualcam.pch.h"

struct virtualcam_data {
	obs_output_t *output;
	video_queue_t *vq;
	volatile bool active;
	volatile bool stopping;

	/* Virtual Camera audio to a virtual cable (#3183, #6436). */
	bool audio_enabled;
	size_t audio_mixer;
	char *audio_device;
	char *audio_backend;
	enum vmic_win_backend active_backend;
	struct spsc_fifo ring;
	obs_output_t *asio_bridge;
	HANDLE render_event;
	HANDLE stop_event;
	pthread_t render_thread;
	bool render_thread_started;
	os_event_t *render_ready;
	volatile bool render_active;
	volatile bool render_stop;
};

#define VMIC_RATE 48000
#define VMIC_CHANNELS 2
#define VMIC_RING_SECONDS 1

typedef HANDLE(WINAPI *vmic_av_set_mm_fn)(LPCWSTR, LPDWORD);
typedef BOOL(WINAPI *vmic_av_revert_mm_fn)(HANDLE);

/* Local copies of the WASAPI GUIDs, so the group needs no uuid libraries. */
static const CLSID vmic_clsid_enumerator = {0xbcde0395,
					    0xe52f,
					    0x467c,
					    {0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e}};
static const IID vmic_iid_enumerator = {0xa95664d2, 0x9614, 0x4f35, {0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6}};
static const IID vmic_iid_audio_client = {0x1cb9ad4c, 0xdbfa, 0x4c32, {0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2}};
static const IID vmic_iid_audio_client3 = {0x7ed4ee07, 0x8e67, 0x4cd4, {0x8c, 0x1a, 0x2b, 0x7a, 0x59, 0x87, 0xad, 0x42}};
static const IID vmic_iid_render_client = {0xf294acfc, 0x3146, 0x4483, {0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2}};
static const PROPERTYKEY vmic_pkey_friendly_name = {
	{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}},
	14};

static void vmic_read_settings(struct virtualcam_data *vcam, obs_data_t *settings)
{
	vcam->audio_enabled = !obs_data_has_user_value(settings, "audio_enabled") ||
			      obs_data_get_bool(settings, "audio_enabled");
	long long track = obs_data_get_int(settings, "audio_track");
	vcam->audio_mixer = track >= 1 && track <= MAX_AUDIO_MIXES ? (size_t)(track - 1) : 0;
	bfree(vcam->audio_device);
	vcam->audio_device = bstrdup(obs_data_get_string(settings, "audio_device"));
	bfree(vcam->audio_backend);
	const char *backend = obs_data_get_string(settings, "audio_backend");
	vcam->audio_backend = bstrdup((backend && *backend) ? backend : "auto");
}

/* The friendly names and ids of the active render endpoints. */
struct vmic_endpoints {
	char **names;
	char **ids;
	size_t count;
};

static void vmic_endpoints_free(struct vmic_endpoints *list)
{
	for (size_t i = 0; i < list->count; i++) {
		bfree(list->names[i]);
		bfree(list->ids[i]);
	}
	bfree(list->names);
	bfree(list->ids);
	memset(list, 0, sizeof(*list));
}

static void vmic_endpoints_list(IMMDeviceEnumerator *en, struct vmic_endpoints *out)
{
	IMMDeviceCollection *list = NULL;
	UINT count = 0;

	memset(out, 0, sizeof(*out));
	if (FAILED(IMMDeviceEnumerator_EnumAudioEndpoints(en, eRender, DEVICE_STATE_ACTIVE, &list))) {
		return;
	}
	IMMDeviceCollection_GetCount(list, &count);

	out->names = bzalloc(sizeof(char *) * (count + 1));
	out->ids = bzalloc(sizeof(char *) * (count + 1));
	out->count = count;
	for (UINT i = 0; i < count; i++) {
		IMMDevice *dev = NULL;
		IPropertyStore *props = NULL;
		LPWSTR wid = NULL;
		PROPVARIANT pv;
		PropVariantInit(&pv);
		if (SUCCEEDED(IMMDeviceCollection_Item(list, i, &dev))) {
			if (SUCCEEDED(IMMDevice_GetId(dev, &wid))) {
				os_wcs_to_utf8_ptr(wid, 0, &out->ids[i]);
				CoTaskMemFree(wid);
			}
			if (SUCCEEDED(IMMDevice_OpenPropertyStore(dev, STGM_READ, &props))) {
				if (SUCCEEDED(IPropertyStore_GetValue(props, &vmic_pkey_friendly_name, &pv)) &&
				    pv.vt == VT_LPWSTR) {
					os_wcs_to_utf8_ptr(pv.pwszVal, 0, &out->names[i]);
				}
				PropVariantClear(&pv);
				IPropertyStore_Release(props);
			}
			IMMDevice_Release(dev);
		}
		if (!out->ids[i]) {
			out->ids[i] = bstrdup("");
		}
		if (!out->names[i]) {
			out->names[i] = bstrdup("");
		}
	}
	IMMDeviceCollection_Release(list);
}

/* Opens the render endpoint vmic_route_pick chooses among the active ones,
 * with its friendly name in *name. NULL when there is none. */
static IMMDevice *vmic_open_endpoint(IMMDeviceEnumerator *en, const char *saved, char **name)
{
	struct vmic_endpoints list;
	IMMDevice *found = NULL;

	vmic_endpoints_list(en, &list);
	const char *id =
		vmic_route_pick(saved, (const char *const *)list.names, (const char *const *)list.ids, list.count);
	for (size_t i = 0; id && i < list.count; i++) {
		if (list.ids[i] != id) {
			continue;
		}
		wchar_t *wid = NULL;
		os_utf8_to_wcs_ptr(id, 0, &wid);
		if (wid && SUCCEEDED(IMMDeviceEnumerator_GetDevice(en, wid, &found))) {
			*name = bstrdup(list.names[i]);
		}
		bfree(wid);
	}
	vmic_endpoints_free(&list);
	return found;
}

/* The device list of the Virtual Camera dialog: "Automatic" (empty id, a
 * virtual cable when one is installed), then every active render endpoint. */
static obs_properties_t *virtualcam_properties(void *data)
{
	UNUSED_PARAMETER(data);
	obs_properties_t *props = obs_properties_create();
	obs_property_t *p = obs_properties_add_list(props, "audio_device", obs_module_text("VirtualCam.AudioDevice"),
						    OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);
	obs_property_list_add_string(p, obs_module_text("VirtualCam.AudioDevice.Automatic"), "");

	HRESULT com = CoInitializeEx(NULL, COINIT_MULTITHREADED);
	IMMDeviceEnumerator *en = NULL;
	if (SUCCEEDED(CoCreateInstance(&vmic_clsid_enumerator, NULL, CLSCTX_ALL, &vmic_iid_enumerator, (void **)&en))) {
		struct vmic_endpoints list;
		vmic_endpoints_list(en, &list);
		for (size_t i = 0; i < list.count; i++) {
			obs_property_list_add_string(p, list.names[i], list.ids[i]);
		}
		vmic_endpoints_free(&list);
		IMMDeviceEnumerator_Release(en);
	}
	if (SUCCEEDED(com)) {
		CoUninitialize();
	}

	obs_property_t *b = obs_properties_add_list(props, "audio_backend", "Audio Backend", OBS_COMBO_TYPE_LIST,
						    OBS_COMBO_FORMAT_STRING);
	obs_property_list_add_string(b, "Auto (WASAPI Low-Latency)", "auto");
	obs_property_list_add_string(b, "WASAPI Low-Latency (IAudioClient3 + Event)", "wasapi_low_latency");
	if (obs_output_get_display_name("asio_output") != NULL) {
		obs_property_list_add_string(b, "ASIO (Pro Audio / Virtual Cable)", "asio");
	}
	obs_property_list_add_string(b, "WASAPI Legacy (100 ms Shared)", "wasapi_legacy");
	return props;
}

/* Initializes a shared-mode client for float stereo at VMIC_RATE: prefers
 * IAudioClient3::InitializeSharedAudioStream with event-driven signaling
 * (typically 2-10 ms), falling back cleanly to legacy 100 ms shared mode (#6436). */
static IAudioClient *vmic_open_client(IMMDevice *dev, bool allow_low_latency, HANDLE event_handle,
				      bool *out_event_driven, enum vmic_win_backend *out_backend,
				      UINT32 *out_period_frames)
{
	IAudioClient *client = NULL;
	*out_event_driven = false;
	*out_backend = VMIC_WIN_BACKEND_WASAPI_LEGACY;
	*out_period_frames = 0;

	if (FAILED(IMMDevice_Activate(dev, &vmic_iid_audio_client, CLSCTX_ALL, NULL, (void **)&client))) {
		return NULL;
	}

	WAVEFORMATEX wfx = {0};
	wfx.wFormatTag = WAVE_FORMAT_IEEE_FLOAT;
	wfx.nChannels = VMIC_CHANNELS;
	wfx.nSamplesPerSec = VMIC_RATE;
	wfx.wBitsPerSample = 32;
	wfx.nBlockAlign = VMIC_CHANNELS * sizeof(float);
	wfx.nAvgBytesPerSec = VMIC_RATE * wfx.nBlockAlign;

	DWORD base_flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
	DWORD event_flags = event_handle ? (base_flags | AUDCLNT_STREAMFLAGS_EVENTCALLBACK) : base_flags;

	if (allow_low_latency) {
		IAudioClient3 *client3 = NULL;
		if (SUCCEEDED(IAudioClient_QueryInterface(client, &vmic_iid_audio_client3, (void **)&client3)) &&
		    client3) {
			UINT32 def_period = 0;
			UINT32 fund_period = 0;
			UINT32 min_period = 0;
			UINT32 max_period = 0;
			WAVEFORMATEX *mix_fmt = NULL;
			if (SUCCEEDED(IAudioClient_GetMixFormat(client, &mix_fmt)) && mix_fmt) {
				const WAVEFORMATEX *probe_fmt =
					(mix_fmt->nSamplesPerSec == VMIC_RATE && mix_fmt->nChannels == VMIC_CHANNELS)
						? mix_fmt
						: &wfx;
				if (SUCCEEDED(IAudioClient3_GetSharedModeEnginePeriod(
					    client3, probe_fmt, &def_period, &fund_period, &min_period, &max_period)) &&
				    min_period > 0) {
					HRESULT hr3 = IAudioClient3_InitializeSharedAudioStream(client3, event_flags,
												min_period, &wfx, NULL);
					if (SUCCEEDED(hr3)) {
						if (!event_handle ||
						    SUCCEEDED(IAudioClient_SetEventHandle(client, event_handle))) {
							*out_event_driven = (event_handle != NULL);
							*out_backend = VMIC_WIN_BACKEND_WASAPI_LOW_LATENCY;
							*out_period_frames = min_period;
							CoTaskMemFree(mix_fmt);
							IAudioClient3_Release(client3);
							return client;
						}
					}
				}
				CoTaskMemFree(mix_fmt);
			}
			IAudioClient3_Release(client3);
		}
	}

	/* Legacy 100 ms shared-mode fallback (still event-driven when supported). */
	if (event_handle &&
	    SUCCEEDED(IAudioClient_Initialize(client, AUDCLNT_SHAREMODE_SHARED, event_flags, 1000000, 0, &wfx, NULL)) &&
	    SUCCEEDED(IAudioClient_SetEventHandle(client, event_handle))) {
		*out_event_driven = true;
		*out_backend = VMIC_WIN_BACKEND_WASAPI_LEGACY;
		return client;
	}

	if (FAILED(IAudioClient_Initialize(client, AUDCLNT_SHAREMODE_SHARED, base_flags, 1000000, 0, &wfx, NULL))) {
		IAudioClient_Release(client);
		return NULL;
	}
	*out_backend = VMIC_WIN_BACKEND_WASAPI_LEGACY;
	return client;
}

/* Copies the lock-free SPSC ring into the endpoint, woken by the WASAPI event
 * handle (or 5 ms fallback timer) with MMCSS "Pro Audio" priority (#6436). */
static void vmic_render(struct virtualcam_data *vcam, IAudioClient *client, IAudioRenderClient *render,
			bool event_driven)
{
	UINT32 frames_total = 0;
	IAudioClient_GetBufferSize(client, &frames_total);

	HMODULE avrt = LoadLibraryW(L"avrt.dll");
	HANDLE mmcss_task = NULL;
	vmic_av_revert_mm_fn revert_mm = NULL;
	if (avrt) {
		vmic_av_set_mm_fn set_mm =
			(vmic_av_set_mm_fn)(void *)GetProcAddress(avrt, "AvSetMmThreadCharacteristicsW");
		revert_mm = (vmic_av_revert_mm_fn)(void *)GetProcAddress(avrt, "AvRevertMmThreadCharacteristics");
		if (set_mm) {
			DWORD task_idx = 0;
			mmcss_task = set_mm(L"Pro Audio", &task_idx);
		}
	}

	IAudioClient_Start(client);

	HANDLE waits[2] = {vcam->stop_event, vcam->render_event};
	while (!os_atomic_load_bool(&vcam->render_stop)) {
		UINT32 padding = 0;
		BYTE *buf = NULL;
		if (FAILED(IAudioClient_GetCurrentPadding(client, &padding))) {
			break;
		}
		UINT32 frames = frames_total > padding ? (frames_total - padding) : 0;
		if (frames && SUCCEEDED(IAudioRenderClient_GetBuffer(render, frames, &buf))) {
			const long want = (long)((size_t)frames * VMIC_CHANNELS);
			spsc_fifo_read(&vcam->ring, (float *)buf, want);
			IAudioRenderClient_ReleaseBuffer(render, frames, 0);
		}
		if (event_driven && vcam->render_event && vcam->stop_event) {
			DWORD w = WaitForMultipleObjects(2, waits, FALSE, 20);
			if (w == WAIT_OBJECT_0) {
				break;
			}
		} else {
			os_sleep_ms(5);
		}
	}
	IAudioClient_Stop(client);

	if (mmcss_task && revert_mm) {
		revert_mm(mmcss_task);
	}
	if (avrt) {
		FreeLibrary(avrt);
	}
}

static void *vmic_render_thread(void *data)
{
	struct virtualcam_data *vcam = (struct virtualcam_data *)data;
	HRESULT com = CoInitializeEx(NULL, COINIT_MULTITHREADED);
	IMMDeviceEnumerator *en = NULL;
	IMMDevice *dev = NULL;
	IAudioClient *client = NULL;
	IAudioRenderClient *render = NULL;
	char *name = NULL;
	bool event_driven = false;
	UINT32 period_frames = 0;
	const bool allow_low_latency = strcmp(vcam->audio_backend, "wasapi_legacy") != 0;

	os_set_thread_name("virtualcam: audio");

	if (SUCCEEDED(CoCreateInstance(&vmic_clsid_enumerator, NULL, CLSCTX_ALL, &vmic_iid_enumerator, (void **)&en))) {
		dev = vmic_open_endpoint(en, vcam->audio_device, &name);
	}
	if (dev) {
		client = vmic_open_client(dev, allow_low_latency, vcam->render_event, &event_driven,
					  &vcam->active_backend, &period_frames);
	}
	if (client && FAILED(IAudioClient_GetService(client, &vmic_iid_render_client, (void **)&render))) {
		render = NULL;
	}

	if (render) {
		blog(LOG_INFO, "Virtual camera audio: track %zu to '%s' (%s, %u frames, event=%d)",
		     vcam->audio_mixer + 1, name, vmic_win_backend_name(vcam->active_backend), period_frames,
		     (int)event_driven);
		os_atomic_set_bool(&vcam->render_active, true);
	} else {
		blog(LOG_WARNING, "Virtual camera audio: no virtual audio cable (CABLE Input, VoiceMeeter "
				  "Input) found, video only");
	}
	os_event_signal(vcam->render_ready);

	if (render) {
		vmic_render(vcam, client, render, event_driven);
	}

	os_atomic_set_bool(&vcam->render_active, false);
	if (render) {
		IAudioRenderClient_Release(render);
	}
	if (client) {
		IAudioClient_Release(client);
	}
	if (dev) {
		IMMDevice_Release(dev);
	}
	if (en) {
		IMMDeviceEnumerator_Release(en);
	}
	bfree(name);
	if (SUCCEEDED(com)) {
		CoUninitialize();
	}
	return NULL;
}

static void vmic_start(struct virtualcam_data *vcam)
{
	if (!vcam->audio_enabled) {
		return;
	}

	const bool has_asio = obs_output_get_display_name("asio_output") != NULL;
	const enum vmic_win_backend chosen = vmic_win_resolve_backend(vcam->audio_backend, true, has_asio, false);
	if (chosen == VMIC_WIN_BACKEND_ASIO && has_asio) {
		obs_data_t *asio_cfg = obs_data_create();
		if (vcam->audio_device && *vcam->audio_device) {
			obs_data_set_string(asio_cfg, "device_name", vcam->audio_device);
		}
		vcam->asio_bridge = obs_output_create("asio_output", "virtualcam_asio_audio", asio_cfg, NULL);
		obs_data_release(asio_cfg);
		if (vcam->asio_bridge && obs_output_start(vcam->asio_bridge)) {
			vcam->active_backend = VMIC_WIN_BACKEND_ASIO;
			os_atomic_set_bool(&vcam->render_active, true);
			blog(LOG_INFO, "Virtual camera audio: routed via ASIO output");
			return;
		}
		if (vcam->asio_bridge) {
			obs_output_release(vcam->asio_bridge);
			vcam->asio_bridge = NULL;
		}
		blog(LOG_WARNING, "Virtual camera audio: ASIO backend unavailable, falling back to WASAPI Low-Latency");
	}

	struct audio_convert_info aci = {0};
	aci.samples_per_sec = VMIC_RATE;
	aci.format = AUDIO_FORMAT_FLOAT;
	aci.speakers = SPEAKERS_STEREO;
	obs_output_set_audio_conversion(vcam->output, &aci);
	obs_output_set_mixer(vcam->output, vcam->audio_mixer);

	if (!spsc_fifo_init(&vcam->ring, (long)(VMIC_RATE * VMIC_CHANNELS * VMIC_RING_SECONDS))) {
		return;
	}
	vcam->render_event = CreateEventW(NULL, FALSE, FALSE, NULL);
	vcam->stop_event = CreateEventW(NULL, TRUE, FALSE, NULL);

	os_atomic_set_bool(&vcam->render_stop, false);
	if (os_event_init(&vcam->render_ready, OS_EVENT_TYPE_MANUAL) != 0) {
		return;
	}
	vcam->render_thread_started = pthread_create(&vcam->render_thread, NULL, vmic_render_thread, vcam) == 0;
	/* The frontend asks right after start whether audio runs. */
	if (vcam->render_thread_started) {
		os_event_timedwait(vcam->render_ready, 3000);
	}
}

static void vmic_stop(struct virtualcam_data *vcam)
{
	if (vcam->asio_bridge) {
		obs_output_stop(vcam->asio_bridge);
		obs_output_release(vcam->asio_bridge);
		vcam->asio_bridge = NULL;
		os_atomic_set_bool(&vcam->render_active, false);
	}
	if (vcam->render_thread_started) {
		os_atomic_set_bool(&vcam->render_stop, true);
		if (vcam->stop_event) {
			SetEvent(vcam->stop_event);
		}
		pthread_join(vcam->render_thread, NULL);
		vcam->render_thread_started = false;
	}
	if (vcam->render_event) {
		CloseHandle(vcam->render_event);
		vcam->render_event = NULL;
	}
	if (vcam->stop_event) {
		CloseHandle(vcam->stop_event);
		vcam->stop_event = NULL;
	}
	if (vcam->render_ready) {
		os_event_destroy(vcam->render_ready);
		vcam->render_ready = NULL;
	}
	spsc_fifo_free(&vcam->ring);
}

static void virtualcam_audio_proc(void *data, calldata_t *cd)
{
	struct virtualcam_data *vcam = (struct virtualcam_data *)data;
	calldata_set_bool(cd, "active", os_atomic_load_bool(&vcam->render_active));
	calldata_set_string(cd, "backend", vmic_win_backend_name(vcam->active_backend));
}

static const char *virtualcam_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "Virtual Camera Output";
}

static void virtualcam_destroy(void *data)
{
	struct virtualcam_data *vcam = (struct virtualcam_data *)data;
	video_queue_close(vcam->vq);
	vmic_stop(vcam);
	bfree(vcam->audio_device);
	bfree(vcam->audio_backend);
	bfree(data);
}

static void *virtualcam_create(obs_data_t *settings, obs_output_t *output)
{
	struct virtualcam_data *vcam = (struct virtualcam_data *)bzalloc(sizeof(*vcam));
	vcam->output = output;
	vmic_read_settings(vcam, settings);

	/* The frontend asks after start whether audio runs, to tell the user
	 * when the camera fell back to video only (#3182). */
	if (output) {
		proc_handler_add(obs_output_get_proc_handler(output),
				 "void virtualcam_audio(out bool active, out string backend)", virtualcam_audio_proc,
				 vcam);
	}
	return vcam;
}

static void virtualcam_update(void *data, obs_data_t *settings)
{
	vmic_read_settings((struct virtualcam_data *)data, settings);
}

static bool virtualcam_start(void *data)
{
	struct virtualcam_data *vcam = (struct virtualcam_data *)data;
	uint32_t width = obs_output_get_width(vcam->output);
	uint32_t height = obs_output_get_height(vcam->output);

	struct obs_video_info ovi;
	obs_get_video_info(&ovi);

	uint64_t interval = ovi.fps_den * 10000000ULL / ovi.fps_num;

	char res[64];
	snprintf(res, sizeof(res), "%dx%dx%lld", (int)width, (int)height, (long long)interval);

	char *res_file = os_get_config_path_ptr("obs-virtualcam.txt");
	os_quick_write_utf8_file_safe(res_file, res, strlen(res), false, "tmp", NULL);
	bfree(res_file);

	vcam->vq = video_queue_create(width, height, interval);
	if (!vcam->vq) {
		blog(LOG_WARNING, "starting virtual-output failed");
		return false;
	}

	struct video_scale_info vsi = {0};
	vsi.format = VIDEO_FORMAT_NV12;
	vsi.width = width;
	vsi.height = height;
	obs_output_set_video_conversion(vcam->output, &vsi);
	vmic_start(vcam);

	os_atomic_set_bool(&vcam->active, true);
	os_atomic_set_bool(&vcam->stopping, false);
	blog(LOG_INFO, "Virtual output started");
	obs_output_begin_data_capture(vcam->output, 0);
	return true;
}

static void virtualcam_deactive(struct virtualcam_data *vcam)
{
	obs_output_end_data_capture(vcam->output);
	video_queue_close(vcam->vq);
	vcam->vq = NULL;
	vmic_stop(vcam);

	os_atomic_set_bool(&vcam->active, false);
	os_atomic_set_bool(&vcam->stopping, false);

	blog(LOG_INFO, "Virtual output stopped");
}

static void virtualcam_stop(void *data, uint64_t ts)
{
	struct virtualcam_data *vcam = (struct virtualcam_data *)data;
	os_atomic_set_bool(&vcam->stopping, true);

	blog(LOG_INFO, "Virtual output stopping");

	UNUSED_PARAMETER(ts);
}

static void virtual_video(void *param, struct video_data *frame)
{
	struct virtualcam_data *vcam = (struct virtualcam_data *)param;

	if (!vcam->vq) {
		return;
	}

	if (!os_atomic_load_bool(&vcam->active)) {
		return;
	}

	if (os_atomic_load_bool(&vcam->stopping)) {
		virtualcam_deactive(vcam);
		return;
	}

	video_queue_write(vcam->vq, frame->data, frame->linesize, frame->timestamp);
}

static void virtual_audio(void *param, struct audio_data *frames)
{
	struct virtualcam_data *vcam = (struct virtualcam_data *)param;
	if (!os_atomic_load_bool(&vcam->render_active) || vcam->asio_bridge) {
		return;
	}
	spsc_fifo_write(&vcam->ring, (const float *)frames->data[0], (long)((size_t)frames->frames * VMIC_CHANNELS));
}

struct obs_output_info virtualcam_info = {
	.id = "virtualcam_output",
	.flags = OBS_OUTPUT_AV,
	.get_name = virtualcam_name,
	.create = virtualcam_create,
	.update = virtualcam_update,
	.get_properties = virtualcam_properties,
	.destroy = virtualcam_destroy,
	.start = virtualcam_start,
	.stop = virtualcam_stop,
	.raw_video = virtual_video,
	.raw_audio = virtual_audio,
};

#undef VMIC_RATE
#undef VMIC_CHANNELS
#undef VMIC_RING_SECONDS
