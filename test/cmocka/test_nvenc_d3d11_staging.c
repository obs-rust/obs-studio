/* Split-GPU NVENC: a frame shared on the render GPU must reach the encoding GPU
 * intact. Uses two hardware adapters when the host has them, else one device
 * pair on the same adapter (WARP on hosts without a GPU). */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <string.h>
#include <cmocka.h>

#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dxgi.h>
#include <d3d11.h>

#include "plugins/obs-nvenc/nvenc-d3d11-staging.h"

/* Not a multiple of the usual row alignment, so RowPitch differs from CX. */
#define CX 1366
#define CY 770

#define assert_ok(expr) assert_true(SUCCEEDED(expr))

/* NULL on hosts without DXGI, such as headless Wine; the tests then skip. */
static IDXGIFactory1 *factory;

static int open_dxgi(void **state)
{
	(void)state;
	const HRESULT hr = CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&factory);
	if (FAILED(hr)) {
		factory = NULL;
		print_message("no DXGI factory (0x%08lx), skipping the GPU tests\n", (unsigned long)hr);
	}
	return 0;
}

static int close_dxgi(void **state)
{
	(void)state;
	if (factory)
		IDXGIFactory1_Release(factory);
	return 0;
}

static void make_device(IDXGIAdapter *adapter, ID3D11Device **device, ID3D11DeviceContext **context)
{
	assert_ok(D3D11CreateDevice(adapter, adapter ? D3D_DRIVER_TYPE_UNKNOWN : D3D_DRIVER_TYPE_WARP, NULL, 0, NULL, 0,
				    D3D11_SDK_VERSION, device, NULL, context));
}

static void pop_wait(struct nvenc_d3d11_staging *st, ID3D11DeviceContext *ctx, ID3D11Texture2D *dst,
		     struct nvenc_d3d11_staging_slot *out)
{
	HRESULT hr;
	const ULONGLONG give_up = GetTickCount64() + 10000;
	while ((hr = nvenc_d3d11_staging_pop(st, ctx, dst, out)) == S_FALSE && GetTickCount64() < give_up)
		Sleep(1);
	assert_int_equal(hr, S_OK);
}

static void round_trip(DXGI_FORMAT format, size_t bytes_per_sample)
{
	if (!factory)
		skip();

	IDXGIAdapter *adapters[2] = {NULL, NULL};
	size_t found = 0;
	IDXGIAdapter *cand;
	for (UINT i = 0; found < 2 && IDXGIFactory1_EnumAdapters(factory, i, &cand) == S_OK; i++) {
		DXGI_ADAPTER_DESC desc;
		assert_ok(IDXGIAdapter_GetDesc(cand, &desc));
		if (desc.VendorId == 0x1414) /* Microsoft Basic Render Driver */
			IDXGIAdapter_Release(cand);
		else
			adapters[found++] = cand;
	}
	print_message("hardware adapters used: %zu\n", found);

	/* The render device makes the texture, as libobs does; staging opens it. */
	ID3D11Device *render, *encode;
	ID3D11DeviceContext *render_ctx, *encode_ctx;
	struct nvenc_d3d11_staging st = {0};
	make_device(adapters[0], &render, &render_ctx);
	make_device(adapters[0], &st.device, &st.context);
	make_device(adapters[1] ? adapters[1] : adapters[0], &encode, &encode_ctx);

	const size_t pitch = CX * bytes_per_sample;
	const size_t size = pitch * CY * 3 / 2;
	uint8_t *frame = test_malloc(size);
	for (size_t i = 0; i < size; i++)
		frame[i] = (uint8_t)(i * 31 + i / pitch * 7);

	D3D11_TEXTURE2D_DESC desc = {
		.Width = CX,
		.Height = CY,
		.MipLevels = 1,
		.ArraySize = 1,
		.Format = format,
		.SampleDesc.Count = 1,
		.BindFlags = D3D11_BIND_RENDER_TARGET,
	};
	ID3D11Texture2D *dst, *shared, *input, *readback;
	assert_ok(ID3D11Device_CreateTexture2D(encode, &desc, NULL, &dst));
	assert_ok(nvenc_d3d11_staging_init(&st, &desc));
	desc.MiscFlags = D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX;
	assert_ok(ID3D11Device_CreateTexture2D(render, &desc, NULL, &shared));

	IDXGIResource *res;
	IDXGIKeyedMutex *render_km, *km;
	HANDLE handle;
	assert_ok(ID3D11Texture2D_QueryInterface(shared, &IID_IDXGIResource, (void **)&res));
	assert_ok(IDXGIResource_GetSharedHandle(res, &handle));
	assert_ok(ID3D11Texture2D_QueryInterface(shared, &IID_IDXGIKeyedMutex, (void **)&render_km));
	assert_int_equal(IDXGIKeyedMutex_AcquireSync(render_km, 0, INFINITE), S_OK);
	ID3D11DeviceContext_UpdateSubresource(render_ctx, (ID3D11Resource *)shared, 0, NULL, frame, (UINT)pitch, 0);
	assert_ok(IDXGIKeyedMutex_ReleaseSync(render_km, 1));

	assert_ok(ID3D11Device_OpenSharedResource(st.device, handle, &IID_ID3D11Texture2D, (void **)&input));
	assert_ok(ID3D11Texture2D_QueryInterface(input, &IID_IDXGIKeyedMutex, (void **)&km));
	assert_int_equal(IDXGIKeyedMutex_AcquireSync(km, 1, INFINITE), S_OK);
	nvenc_d3d11_staging_push(&st, input, 0, 1);
	assert_ok(IDXGIKeyedMutex_ReleaseSync(km, 0));
	struct nvenc_d3d11_staging_slot out;
	pop_wait(&st, encode_ctx, dst, &out);

	desc.Usage = D3D11_USAGE_STAGING;
	desc.BindFlags = 0;
	desc.MiscFlags = 0;
	desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
	assert_ok(ID3D11Device_CreateTexture2D(encode, &desc, NULL, &readback));
	ID3D11DeviceContext_CopyResource(encode_ctx, (ID3D11Resource *)readback, (ID3D11Resource *)dst);
	D3D11_MAPPED_SUBRESOURCE map;
	assert_ok(ID3D11DeviceContext_Map(encode_ctx, (ID3D11Resource *)readback, 0, D3D11_MAP_READ, 0, &map));
	for (size_t y = 0; y < CY * 3 / 2; y++)
		assert_memory_equal((uint8_t *)map.pData + y * map.RowPitch, frame + y * pitch, pitch);
	ID3D11DeviceContext_Unmap(encode_ctx, (ID3D11Resource *)readback, 0);

	test_free(frame);
	ID3D11Texture2D_Release(readback);
	IDXGIKeyedMutex_Release(km);
	ID3D11Texture2D_Release(input);
	IDXGIKeyedMutex_Release(render_km);
	IDXGIResource_Release(res);
	ID3D11Texture2D_Release(shared);
	ID3D11Texture2D_Release(dst);
	nvenc_d3d11_staging_free(&st);
	assert_null(st.device);
	ID3D11DeviceContext_Release(encode_ctx);
	ID3D11Device_Release(encode);
	ID3D11DeviceContext_Release(render_ctx);
	ID3D11Device_Release(render);
	for (size_t i = 0; i < found; i++)
		IDXGIAdapter_Release(adapters[i]);
}

static void nv12_frame_survives(void **state)
{
	(void)state;
	round_trip(DXGI_FORMAT_NV12, 1);
}

static void p010_frame_survives(void **state)
{
	(void)state;
	round_trip(DXGI_FORMAT_P010, 2);
}

/* The ring on a real GPU, which may finish a copy at any time: every frame must
 * come out in order with its own pixels, pts and fence. */
static void ring_keeps_frames_in_order(void **state)
{
	(void)state;
	if (!factory)
		skip();

	struct nvenc_d3d11_staging st = {0};
	IDXGIAdapter *adapter;
	assert_ok(IDXGIFactory1_EnumAdapters(factory, 0, &adapter));
	make_device(adapter, &st.device, &st.context);

	D3D11_TEXTURE2D_DESC desc = {
		.Width = 64,
		.Height = 64,
		.MipLevels = 1,
		.ArraySize = 1,
		.Format = DXGI_FORMAT_NV12,
		.SampleDesc.Count = 1,
		.BindFlags = D3D11_BIND_RENDER_TARGET,
	};
	ID3D11Texture2D *dst, *check, *inputs[NVENC_D3D11_STAGING_SLOTS];
	assert_ok(ID3D11Device_CreateTexture2D(st.device, &desc, NULL, &dst));
	assert_ok(nvenc_d3d11_staging_init(&st, &desc));
	for (size_t i = 0; i < NVENC_D3D11_STAGING_SLOTS; i++) {
		uint8_t pixels[64 * 96];
		memset(pixels, (int)(50 + i), sizeof(pixels));
		const D3D11_SUBRESOURCE_DATA init = {.pSysMem = pixels, .SysMemPitch = 64};
		assert_ok(ID3D11Device_CreateTexture2D(st.device, &desc, &init, &inputs[i]));
	}
	desc.Usage = D3D11_USAGE_STAGING;
	desc.BindFlags = 0;
	desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
	assert_ok(ID3D11Device_CreateTexture2D(st.device, &desc, NULL, &check));

	struct nvenc_d3d11_staging_slot out;
	assert_int_equal(nvenc_d3d11_staging_pop(&st, st.context, dst, &out), S_FALSE);

	/* Three rounds, so the ring wraps from different places */
	for (int64_t round = 0; round < 3; round++) {
		for (size_t i = 0; i < NVENC_D3D11_STAGING_SLOTS; i++) {
			assert_false(nvenc_d3d11_staging_full(&st));
			nvenc_d3d11_staging_push(&st, inputs[i], round * 10 + (int64_t)i, i + 1);
		}
		ID3D11DeviceContext_Flush(st.context);
		assert_true(nvenc_d3d11_staging_full(&st));

		for (size_t i = 0; i < NVENC_D3D11_STAGING_SLOTS; i++) {
			pop_wait(&st, st.context, dst, &out);
			assert_int_equal(out.pts, round * 10 + (int64_t)i);
			assert_int_equal(out.fence, i + 1);
			D3D11_MAPPED_SUBRESOURCE map;
			ID3D11DeviceContext_CopyResource(st.context, (ID3D11Resource *)check, (ID3D11Resource *)dst);
			assert_ok(ID3D11DeviceContext_Map(st.context, (ID3D11Resource *)check, 0, D3D11_MAP_READ, 0,
							  &map));
			assert_int_equal(*(uint8_t *)map.pData, 50 + i);
			ID3D11DeviceContext_Unmap(st.context, (ID3D11Resource *)check, 0);
		}
	}

	ID3D11Texture2D_Release(check);
	ID3D11Texture2D_Release(dst);
	for (size_t i = 0; i < NVENC_D3D11_STAGING_SLOTS; i++)
		ID3D11Texture2D_Release(inputs[i]);
	nvenc_d3d11_staging_free(&st);
	IDXGIAdapter_Release(adapter);
}

/* A device context whose copies finish when the test says so. A fake texture is
 * one int, its pixels. */
static bool fake_busy;
static int fake_maps, fake_unmaps, fake_uploads;

static void STDMETHODCALLTYPE fake_copy(ID3D11DeviceContext *ctx, ID3D11Resource *dst, ID3D11Resource *src)
{
	(void)ctx;
	*(int *)dst = *(int *)src;
}

static HRESULT STDMETHODCALLTYPE fake_map(ID3D11DeviceContext *ctx, ID3D11Resource *res, UINT sub, D3D11_MAP type,
					  UINT flags, D3D11_MAPPED_SUBRESOURCE *map)
{
	(void)ctx;
	assert_int_equal(sub, 0);
	assert_int_equal(type, D3D11_MAP_READ);
	assert_int_equal(flags, D3D11_MAP_FLAG_DO_NOT_WAIT);
	if (fake_busy)
		return DXGI_ERROR_WAS_STILL_DRAWING;
	fake_maps++;
	map->pData = res;
	map->RowPitch = sizeof(int);
	return S_OK;
}

static void STDMETHODCALLTYPE fake_unmap(ID3D11DeviceContext *ctx, ID3D11Resource *res, UINT sub)
{
	(void)ctx;
	(void)res;
	(void)sub;
	fake_unmaps++;
}

static void STDMETHODCALLTYPE fake_upload(ID3D11DeviceContext *ctx, ID3D11Resource *dst, UINT sub, const D3D11_BOX *box,
					  const void *data, UINT row_pitch, UINT depth_pitch)
{
	(void)ctx;
	(void)sub;
	(void)box;
	(void)row_pitch;
	(void)depth_pitch;
	*(int *)dst = *(const int *)data;
	fake_uploads++;
}

/* A busy render GPU: pop must say "not ready" without waiting or touching the
 * ring, which stays full until the copy is done. Needs no GPU. */
static void busy_gpu_leaves_the_ring_alone(void **state)
{
	(void)state;
	ID3D11DeviceContextVtbl vtbl = {
		.CopyResource = fake_copy,
		.Map = fake_map,
		.Unmap = fake_unmap,
		.UpdateSubresource = fake_upload,
	};
	ID3D11DeviceContext ctx = {.lpVtbl = &vtbl};
	int slots[NVENC_D3D11_STAGING_SLOTS] = {0};
	struct nvenc_d3d11_staging st = {.context = &ctx};
	for (size_t i = 0; i < NVENC_D3D11_STAGING_SLOTS; i++)
		st.slots[i].tex = (ID3D11Texture2D *)&slots[i];

	int dst = -1;
	int popped = 0;
	fake_maps = fake_unmaps = fake_uploads = 0;
	struct nvenc_d3d11_staging_slot out = {.pts = -1};
	for (int frame = 0; frame < 10; frame++) {
		while (!nvenc_d3d11_staging_full(&st)) {
			int src = popped + (int)st.pending;
			nvenc_d3d11_staging_push(&st, (ID3D11Texture2D *)&src, src * 2, (uint64_t)src + 1);
		}

		const struct nvenc_d3d11_staging before = st;
		const int64_t last_pts = out.pts;
		fake_busy = true;
		for (int i = 0; i < 3; i++)
			assert_int_equal(nvenc_d3d11_staging_pop(&st, &ctx, (ID3D11Texture2D *)&dst, &out), S_FALSE);
		assert_memory_equal(&st, &before, sizeof(st));
		assert_int_equal(out.pts, last_pts);
		assert_int_equal(fake_maps, popped);
		assert_int_equal(fake_uploads, popped);

		fake_busy = false;
		assert_int_equal(nvenc_d3d11_staging_pop(&st, &ctx, (ID3D11Texture2D *)&dst, &out), S_OK);
		assert_int_equal(dst, popped);
		assert_int_equal(out.pts, popped * 2);
		assert_int_equal(out.fence, popped + 1);
		popped++;
		assert_int_equal(fake_unmaps, popped);
		assert_false(nvenc_d3d11_staging_full(&st));
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(nv12_frame_survives),
		cmocka_unit_test(p010_frame_survives),
		cmocka_unit_test(ring_keeps_frames_in_order),
		cmocka_unit_test(busy_gpu_leaves_the_ring_alone),
	};
	return cmocka_run_group_tests(tests, open_dxgi, close_dxgi);
}
