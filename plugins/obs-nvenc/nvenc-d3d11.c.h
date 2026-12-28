#include "plugins/obs-nvenc/build/obs-nvenc.pch.h"

/*
 * NVENC implementation using Direct3D 11 context and textures
 */

/* ------------------------------------------------------------------------- */
/* D3D11 Context/Device management                                           */

static HANDLE get_lib(struct nvenc_data *enc, const char *lib)
{
	HMODULE mod = GetModuleHandleA(lib);
	if (mod)
		return mod;

	mod = LoadLibraryA(lib);
	if (!mod)
		error("Failed to load %s", lib);
	return mod;
}

typedef HRESULT(WINAPI *CREATEDXGIFACTORY1PROC)(REFIID, void **);

static IDXGIAdapter *nvenc_find_adapter_by_luid(IDXGIFactory1 *factory, uint64_t target_luid)
{
	IDXGIAdapter *cand = NULL;
	for (UINT idx = 0; factory->lpVtbl->EnumAdapters(factory, idx, &cand) == S_OK; idx++) {
		DXGI_ADAPTER_DESC desc;
		if (SUCCEEDED(cand->lpVtbl->GetDesc(cand, &desc))) {
			const uint64_t luid =
				obs_gpu_offload_pack_luid(desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart);
			if (luid == target_luid) {
				return cand;
			}
		}
		cand->lpVtbl->Release(cand);
		cand = NULL;
	}
	return NULL;
}

bool d3d11_init(struct nvenc_data *enc, obs_data_t *settings)
{
	HMODULE dxgi = get_lib(enc, "DXGI.dll");
	HMODULE d3d11 = get_lib(enc, "D3D11.dll");
	CREATEDXGIFACTORY1PROC create_dxgi;
	PFN_D3D11_CREATE_DEVICE create_device;
	IDXGIFactory1 *factory;
	IDXGIAdapter *adapter = NULL;
	ID3D11Device *device;
	ID3D11DeviceContext *context;
	HRESULT hr;

	if (!dxgi || !d3d11) {
		return false;
	}

	create_dxgi = (CREATEDXGIFACTORY1PROC)GetProcAddress(dxgi, "CreateDXGIFactory1");
	create_device = (PFN_D3D11_CREATE_DEVICE)GetProcAddress(d3d11, "D3D11CreateDevice");

	if (!create_dxgi || !create_device) {
		error("Failed to load D3D11/DXGI procedures");
		return false;
	}

	hr = create_dxgi(&IID_IDXGIFactory1, (void **)&factory);
	if (FAILED(hr)) {
		error_hr("CreateDXGIFactory1 failed");
		return false;
	}

	struct obs_video_info ovi;
	UINT render_adapter_idx = 0;
	if (obs_get_video_info(&ovi)) {
		render_adapter_idx = ovi.adapter;
	}
	enc->offload_source_luid = 0ULL;
	enc->offload_target_luid = 0ULL;
	enc->offload_cross_adapter = false;
	enc->offload_transport = OBS_GPU_OFFLOAD_TRANSPORT_DISABLED;

	IDXGIAdapter *render_adapter = NULL;
	if (SUCCEEDED(factory->lpVtbl->EnumAdapters(factory, render_adapter_idx, &render_adapter)) && render_adapter) {
		DXGI_ADAPTER_DESC render_desc;
		if (SUCCEEDED(render_adapter->lpVtbl->GetDesc(render_adapter, &render_desc))) {
			enc->offload_source_luid = obs_gpu_offload_pack_luid(render_desc.AdapterLuid.LowPart,
									     render_desc.AdapterLuid.HighPart);
		}
	}

	const uint64_t target_luid = settings ? (uint64_t)obs_data_get_int(settings, "gpu_offload_luid") : 0ULL;
	const bool offload_enabled = (settings && obs_data_get_bool(settings, "gpu_offload_enabled")) ||
				     (target_luid != 0ULL);
	if (target_luid != 0ULL) {
		adapter = nvenc_find_adapter_by_luid(factory, target_luid);
		if (!adapter) {
			if (render_adapter)
				render_adapter->lpVtbl->Release(render_adapter);
			factory->lpVtbl->Release(factory);
			error("Requested NVENC offload adapter LUID 0x%" PRIx64 " not found", target_luid);
			return false;
		}
		info("Bound NVENC D3D11 device to explicit offload adapter LUID 0x%" PRIx64, target_luid);
	} else {
		hr = factory->lpVtbl->EnumAdapters(factory, render_adapter_idx, &adapter);
		if (FAILED(hr) && render_adapter_idx != 0) {
			hr = factory->lpVtbl->EnumAdapters(factory, 0, &adapter);
		}
		if (FAILED(hr)) {
			if (render_adapter)
				render_adapter->lpVtbl->Release(render_adapter);
			factory->lpVtbl->Release(factory);
			error_hr("EnumAdapters failed");
			return false;
		}
	}
	factory->lpVtbl->Release(factory);

	DXGI_ADAPTER_DESC bound_desc;
	if (SUCCEEDED(adapter->lpVtbl->GetDesc(adapter, &bound_desc))) {
		enc->offload_target_luid =
			obs_gpu_offload_pack_luid(bound_desc.AdapterLuid.LowPart, bound_desc.AdapterLuid.HighPart);
	}
	if (offload_enabled && enc->offload_target_luid != 0ULL &&
	    enc->offload_source_luid != enc->offload_target_luid) {
		enc->offload_cross_adapter = true;
		enc->offload_transport = OBS_GPU_OFFLOAD_TRANSPORT_D3D11_ASYNC_STAGING;
		hr = create_device(render_adapter, D3D_DRIVER_TYPE_UNKNOWN, NULL, 0, NULL, 0, D3D11_SDK_VERSION,
				   &enc->offload_staging.device, NULL, &enc->offload_staging.context);
	}
	if (render_adapter)
		render_adapter->lpVtbl->Release(render_adapter);
	if (FAILED(hr)) {
		adapter->lpVtbl->Release(adapter);
		error_hr("D3D11CreateDevice failed on the render adapter");
		return false;
	}

	hr = create_device(adapter, D3D_DRIVER_TYPE_UNKNOWN, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &device, NULL,
			   &context);
	adapter->lpVtbl->Release(adapter);
	if (FAILED(hr)) {
		error_hr("D3D11CreateDevice failed");
		return false;
	}

	enc->device = device;
	enc->context = context;
	return true;
}

void d3d11_free(struct nvenc_data *enc)
{
	for (size_t i = 0; i < enc->input_textures.num; i++) {
		ID3D11Texture2D *tex = enc->input_textures.array[i].tex;
		IDXGIKeyedMutex *km = enc->input_textures.array[i].km;
		tex->lpVtbl->Release(tex);
		km->lpVtbl->Release(km);
	}
	nvenc_d3d11_staging_free(&enc->offload_staging);
	if (enc->context) {
		enc->context->lpVtbl->Release(enc->context);
	}
	if (enc->device) {
		enc->device->lpVtbl->Release(enc->device);
	}
}

/* ------------------------------------------------------------------------- */
/* D3D11 Surface management                                                  */

static bool d3d11_texture_init(struct nvenc_data *enc, struct nv_texture *nvtex)
{
	const bool p010 = obs_encoder_video_tex_active(enc->encoder, VIDEO_FORMAT_P010);

	D3D11_TEXTURE2D_DESC desc = {0};
	desc.Width = enc->cx;
	desc.Height = enc->cy;
	desc.MipLevels = 1;
	desc.ArraySize = 1;
	desc.Format = p010 ? DXGI_FORMAT_P010 : DXGI_FORMAT_NV12;
	desc.SampleDesc.Count = 1;
	desc.BindFlags = D3D11_BIND_RENDER_TARGET;

	ID3D11Device *const device = enc->device;
	ID3D11Texture2D *tex;
	HRESULT hr = device->lpVtbl->CreateTexture2D(device, &desc, NULL, &tex);
	if (FAILED(hr)) {
		error_hr("Failed to create texture");
		return false;
	}

	tex->lpVtbl->SetEvictionPriority(tex, DXGI_RESOURCE_PRIORITY_MAXIMUM);

	NV_ENC_REGISTER_RESOURCE res = {NV_ENC_REGISTER_RESOURCE_VER};
	res.resourceType = NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX;
	res.resourceToRegister = tex;
	res.width = enc->cx;
	res.height = enc->cy;
	res.bufferFormat = p010 ? NV_ENC_BUFFER_FORMAT_YUV420_10BIT : NV_ENC_BUFFER_FORMAT_NV12;

	if (NV_FAILED(nv.nvEncRegisterResource(enc->session, &res))) {
		tex->lpVtbl->Release(tex);
		return false;
	}

	nvtex->res = res.registeredResource;
	nvtex->tex = tex;
	nvtex->mapped_res = NULL;
	return true;
}

bool d3d11_init_textures(struct nvenc_data *enc)
{
	//blog(LOG_DEBUG, "buf count: %d", enc->buf_count);
	da_reserve(enc->textures, enc->buf_count);
	for (uint32_t i = 0; i < enc->buf_count; i++) {
		struct nv_texture texture;
		if (!d3d11_texture_init(enc, &texture)) {
			return false;
		}

		da_push_back(enc->textures, &texture);
	}

	if (enc->offload_cross_adapter) {
		D3D11_TEXTURE2D_DESC desc;
		ID3D11Texture2D *const tex = enc->textures.array[0].tex;
		tex->lpVtbl->GetDesc(tex, &desc);
		const HRESULT hr = nvenc_d3d11_staging_init(&enc->offload_staging, &desc);
		if (FAILED(hr)) {
			error_hr("Failed to create staging textures");
			return false;
		}
	}

	return true;
}

static void d3d11_texture_free(struct nvenc_data *enc, struct nv_texture *nvtex)
{

	if (nvtex->res) {
		if (nvtex->mapped_res) {
			nv.nvEncUnmapInputResource(enc->session, nvtex->mapped_res);
		}
		nv.nvEncUnregisterResource(enc->session, nvtex->res);
		nvtex->tex->lpVtbl->Release(nvtex->tex);
	}
}

void d3d11_free_textures(struct nvenc_data *enc)
{
	for (size_t i = 0; i < enc->textures.num; i++) {
		d3d11_texture_free(enc, &enc->textures.array[i]);
	}
}

/* ------------------------------------------------------------------------- */
/* Actual encoding stuff                                                     */

static ID3D11Texture2D *get_tex_from_handle(struct nvenc_data *enc, uint32_t handle, IDXGIKeyedMutex **km_out)
{
	/* The shared texture only opens on the adapter that made it. */
	ID3D11Device *device = enc->offload_cross_adapter ? enc->offload_staging.device : enc->device;
	IDXGIKeyedMutex *km;
	ID3D11Texture2D *input_tex;
	HRESULT hr;

	for (size_t i = 0; i < enc->input_textures.num; i++) {
		struct handle_tex *ht = &enc->input_textures.array[i];
		if (ht->handle == handle) {
			*km_out = ht->km;
			return ht->tex;
		}
	}

	hr = device->lpVtbl->OpenSharedResource(device, (HANDLE)(uintptr_t)handle, &IID_ID3D11Texture2D,
						(void **)&input_tex);
	if (FAILED(hr)) {
		error_hr("OpenSharedResource failed");
		return NULL;
	}

	hr = input_tex->lpVtbl->QueryInterface(input_tex, &IID_IDXGIKeyedMutex, (void **)&km);
	if (FAILED(hr)) {
		error_hr("QueryInterface(IDXGIKeyedMutex) failed");
		input_tex->lpVtbl->Release(input_tex);
		return NULL;
	}

	input_tex->lpVtbl->SetEvictionPriority(input_tex, DXGI_RESOURCE_PRIORITY_MAXIMUM);

	*km_out = km;

	struct handle_tex new_ht = {handle, input_tex, km};
	da_push_back(enc->input_textures, &new_ht);
	return input_tex;
}

bool d3d11_encode(void *data, struct encoder_texture *texture, int64_t pts, uint64_t lock_key, uint64_t *next_key,
		  struct encoder_packet *packet, bool *received_packet)
{
	struct nvenc_data *enc = data;
	ID3D11DeviceContext *context = enc->context;
	ID3D11Texture2D *input_tex;
	ID3D11Texture2D *output_tex;
	IDXGIKeyedMutex *km;
	struct nv_texture *nvtex;
	struct nv_bitstream *bs;
	HRESULT hr;

	if (texture->handle == GS_INVALID_HANDLE) {
		error("Encode failed: bad texture handle");
		*next_key = lock_key;
		return false;
	}

	bs = &enc->bitstreams.array[enc->next_bitstream];
	nvtex = &enc->textures.array[enc->next_bitstream];

	input_tex = get_tex_from_handle(enc, texture->handle, &km);
	output_tex = nvtex->tex;

	if (!input_tex) {
		*next_key = lock_key;
		return false;
	}

	/* ------------------------------------ */
	/* copy to output tex                   */

	if (enc->offload_cross_adapter) {
		struct nvenc_d3d11_staging *const staging = &enc->offload_staging;
		struct nvenc_d3d11_staging_slot ready;
		const HRESULT pop_hr = nvenc_d3d11_staging_pop(staging, context, output_tex, &ready);
		hr = pop_hr;
		if (FAILED(hr)) {
			error_hr("Failed to read back the frame from the render GPU");
			*next_key = lock_key;
			return false;
		}
		/* Not after the encode call: a full telemetry ring needs this slot
		 * back before the new frame's transfer begins. */
		if (pop_hr == S_OK && ready.fence)
			obs_gpu_offload_encoder_complete_transfer(&enc->offload, ready.fence, os_gettime_ns());

		/* The new frame is dropped if every slot is still being copied, or
		 * its texture is busy: neither may stall the encode thread. */
		const uint64_t t_start = os_gettime_ns();
		video_t *video = obs_encoder_video(enc->encoder);
		if (video) {
			obs_gpu_offload_encoder_sync_skipped_frames(&enc->offload,
								    video_output_get_skipped_frames(video),
								    &enc->offload_last_skipped, t_start);
		}
		hr = nvenc_d3d11_staging_full(staging) ? (HRESULT)WAIT_TIMEOUT
						       : km->lpVtbl->AcquireSync(km, lock_key, 0);
		if (FAILED(hr)) {
			error_hr("AcquireSync failed");
			*next_key = lock_key;
			return false;
		}
		if (hr == S_OK) {
			uint64_t fence = 0ULL;
			obs_gpu_offload_encoder_begin_transfer(&enc->offload, pts, (uint64_t)texture->handle, t_start,
							       NULL, &fence);
			nvenc_d3d11_staging_push(staging, input_tex, pts, fence);
			km->lpVtbl->ReleaseSync(km, *next_key);
		} else {
			obs_gpu_offload_encoder_drop_frame(&enc->offload, t_start);
			*next_key = lock_key;
		}

		if (pop_hr != S_OK) {
			*received_packet = false;
			return true;
		}
		pts = ready.pts;
		deque_push_back(&enc->dts_list, &pts, sizeof(pts));
	} else {
		deque_push_back(&enc->dts_list, &pts, sizeof(pts));
		km->lpVtbl->AcquireSync(km, lock_key, INFINITE);

		context->lpVtbl->CopyResource(context, (ID3D11Resource *)output_tex, (ID3D11Resource *)input_tex);

		km->lpVtbl->ReleaseSync(km, *next_key);
	}

	/* ------------------------------------ */
	/* map output tex so nvenc can use it   */

	NV_ENC_MAP_INPUT_RESOURCE map = {NV_ENC_MAP_INPUT_RESOURCE_VER};
	map.registeredResource = nvtex->res;
	if (NV_FAILED(nv.nvEncMapInputResource(enc->session, &map))) {
		if (enc->offload.active) {
			obs_gpu_offload_encoder_drop_frame(&enc->offload, os_gettime_ns());
		}
		return false;
	}

	nvtex->mapped_res = map.mappedResource;

	/* ------------------------------------ */
	/* do actual encode call                */

	const bool ok = nvenc_encode_base(enc, bs, nvtex->mapped_res, pts, packet, received_packet);
	if (!ok && enc->offload.active) {
		obs_gpu_offload_encoder_drop_frame(&enc->offload, os_gettime_ns());
	}
	return ok;
}
