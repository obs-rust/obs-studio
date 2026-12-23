#pragma once

#include <d3d11.h>
#include <stdbool.h>
#include <stdint.h>

/* OBS_GPU_OFFLOAD_DEFAULT_RING_CAPACITY, so the telemetry ring matches */
#define NVENC_D3D11_STAGING_SLOTS 3

struct nvenc_d3d11_staging_slot {
	ID3D11Texture2D *tex;
	int64_t pts;
	uint64_t fence;
};

/* Split-GPU encoding: a D3D11 shared texture only opens on the adapter that
 * made it, so frames are read back on the render GPU and uploaded to the
 * encoding GPU. A frame is encoded some calls after its copy was queued, once
 * the render GPU has finished it, so the encode thread never waits for that GPU.
 * All of it stays zeroed when both are the same GPU. */
struct nvenc_d3d11_staging {
	/* Device on the render GPU, which owns the shared textures */
	ID3D11Device *device;
	ID3D11DeviceContext *context;
	struct nvenc_d3d11_staging_slot slots[NVENC_D3D11_STAGING_SLOTS];
	size_t oldest;
	size_t pending;
};

/* encoder_desc: the encoder's NV12 or P010 input texture. */
static inline HRESULT nvenc_d3d11_staging_init(struct nvenc_d3d11_staging *st, const D3D11_TEXTURE2D_DESC *encoder_desc)
{
	D3D11_TEXTURE2D_DESC desc = *encoder_desc;
	desc.Usage = D3D11_USAGE_STAGING;
	desc.BindFlags = 0;
	desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
	desc.MiscFlags = 0;
	for (size_t i = 0; i < NVENC_D3D11_STAGING_SLOTS; i++) {
		const HRESULT hr = st->device->lpVtbl->CreateTexture2D(st->device, &desc, NULL, &st->slots[i].tex);
		if (FAILED(hr))
			return hr;
	}
	return S_OK;
}

static inline bool nvenc_d3d11_staging_full(const struct nvenc_d3d11_staging *st)
{
	return st->pending == NVENC_D3D11_STAGING_SLOTS;
}

/* Queues the copy of a frame. The ring must not be full. */
static inline void nvenc_d3d11_staging_push(struct nvenc_d3d11_staging *st, ID3D11Texture2D *src, int64_t pts,
					    uint64_t fence)
{
	struct nvenc_d3d11_staging_slot *const slot =
		&st->slots[(st->oldest + st->pending) % NVENC_D3D11_STAGING_SLOTS];
	st->context->lpVtbl->CopyResource(st->context, (ID3D11Resource *)slot->tex, (ID3D11Resource *)src);
	slot->pts = pts;
	slot->fence = fence;
	st->pending++;
}

/* Uploads the oldest frame into dst, a texture of dst_context's device.
 * S_OK: *out is that frame. S_FALSE: no frame is ready yet. */
static inline HRESULT nvenc_d3d11_staging_pop(struct nvenc_d3d11_staging *st, ID3D11DeviceContext *dst_context,
					      ID3D11Texture2D *dst, struct nvenc_d3d11_staging_slot *out)
{
	if (!st->pending)
		return S_FALSE;

	const struct nvenc_d3d11_staging_slot *const slot = &st->slots[st->oldest];
	ID3D11Resource *const src = (ID3D11Resource *)slot->tex;
	D3D11_MAPPED_SUBRESOURCE map;
	const HRESULT hr =
		st->context->lpVtbl->Map(st->context, src, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, &map);
	if (hr == DXGI_ERROR_WAS_STILL_DRAWING)
		return S_FALSE;
	if (FAILED(hr))
		return hr;

	/* Subresource 0 holds both planes, chroma right after luma. */
	dst_context->lpVtbl->UpdateSubresource(dst_context, (ID3D11Resource *)dst, 0, NULL, map.pData, map.RowPitch, 0);
	st->context->lpVtbl->Unmap(st->context, src, 0);
	*out = *slot;
	st->oldest = (st->oldest + 1) % NVENC_D3D11_STAGING_SLOTS;
	st->pending--;
	return S_OK;
}

static inline void nvenc_d3d11_staging_free(struct nvenc_d3d11_staging *st)
{
	for (size_t i = 0; i < NVENC_D3D11_STAGING_SLOTS; i++) {
		if (st->slots[i].tex)
			st->slots[i].tex->lpVtbl->Release(st->slots[i].tex);
	}
	if (st->context)
		st->context->lpVtbl->Release(st->context);
	if (st->device)
		st->device->lpVtbl->Release(st->device);
	*st = (struct nvenc_d3d11_staging){0};
}
