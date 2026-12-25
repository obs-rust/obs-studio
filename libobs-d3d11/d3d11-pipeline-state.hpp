/* Platform-neutral D3D11 pipeline state tracker (obs-rust/obs-studio#6562).
 * Tracks logical vs hardware-bound vertex/pixel shaders, samplers, SRVs, and
 * render targets so consecutive draws defer redundant unbinds while strictly
 * resolving RTV/SRV hazards (including paired NV12/P010 planes sharing one
 * underlying ID3D11Resource) and resource-destruction invalidations.
 *
 * Platform neutral, so Linux/macOS/Windows cmocka lanes test it directly
 * (test/cmocka/test_d3d11_upload_and_pipeline_state.cpp). */

#pragma once

#include <cstddef>
#include <cstdint>

struct D3D11PipelineState {
	static constexpr size_t kMaxTextures = 8;

	struct SlotRange {
		uint32_t start = 0;
		uint32_t count = 0;
	};

	const void *curVertexShader = nullptr;
	const void *boundVertexShader = nullptr;
	const void *curPixelShader = nullptr;
	const void *boundPixelShader = nullptr;

	const void *desiredSamplers[kMaxTextures] = {};
	const void *boundSamplers[kMaxTextures] = {};
	uint32_t samplerDirtyMask = 0;

	const void *boundTextures[kMaxTextures] = {};
	const void *boundTextureViews[kMaxTextures] = {};
	const void *boundTextureResources[kMaxTextures] = {};
	uint32_t boundTextureMask = 0;

	const void *boundRenderTargetResource = nullptr;

	void Reset()
	{
		curVertexShader = nullptr;
		boundVertexShader = nullptr;
		curPixelShader = nullptr;
		boundPixelShader = nullptr;
		for (size_t i = 0; i < kMaxTextures; i++) {
			desiredSamplers[i] = nullptr;
			boundSamplers[i] = nullptr;
			boundTextures[i] = nullptr;
			boundTextureViews[i] = nullptr;
			boundTextureResources[i] = nullptr;
		}
		samplerDirtyMask = 0;
		boundTextureMask = 0;
		boundRenderTargetResource = nullptr;
	}

	/* Updates logical VS without issuing D3D11 unbinds on NULL; hardware bind
	 * is deferred until FlushVertexShader() at draw time. */
	void SetVertexShader(const void *vs) { curVertexShader = vs; }

	bool FlushVertexShader(const void *&outVS)
	{
		if (boundVertexShader == curVertexShader) {
			return false;
		}
		boundVertexShader = curVertexShader;
		outVS = curVertexShader;
		return true;
	}

	/* Returns true if the caller must unbind VS/InputLayout/CB on D3D11. */
	bool InvalidateVertexShader(const void *vs)
	{
		if (!vs) {
			return false;
		}
		if (curVertexShader == vs) {
			curVertexShader = nullptr;
		}
		if (boundVertexShader == vs) {
			boundVertexShader = nullptr;
			return true;
		}
		return false;
	}

	/* Updates logical PS and desired default samplers without issuing D3D11
	 * unbinds or clearing SRVs on NULL. */
	void SetPixelShader(const void *ps, const void *const *defaultSamplers)
	{
		curPixelShader = ps;
		if (!ps || !defaultSamplers) {
			return;
		}
		for (size_t i = 0; i < kMaxTextures; i++) {
			desiredSamplers[i] = defaultSamplers[i];
			if (desiredSamplers[i] != boundSamplers[i]) {
				samplerDirtyMask |= (uint32_t{1} << i);
			} else {
				samplerDirtyMask &= ~(uint32_t{1} << i);
			}
		}
	}

	bool FlushPixelShader(const void *&outPS)
	{
		if (boundPixelShader == curPixelShader) {
			return false;
		}
		boundPixelShader = curPixelShader;
		outPS = curPixelShader;
		return true;
	}

	/* Returns true if the caller must unbind PS/CB on D3D11. */
	bool InvalidatePixelShader(const void *ps)
	{
		if (!ps) {
			return false;
		}
		if (curPixelShader == ps) {
			curPixelShader = nullptr;
		}
		if (boundPixelShader == ps) {
			boundPixelShader = nullptr;
			return true;
		}
		return false;
	}

	void SetDesiredSampler(size_t unit, const void *samplerState)
	{
		if (unit >= kMaxTextures) {
			return;
		}
		desiredSamplers[unit] = samplerState;
		if (desiredSamplers[unit] != boundSamplers[unit]) {
			samplerDirtyMask |= (uint32_t{1} << unit);
		} else {
			samplerDirtyMask &= ~(uint32_t{1} << unit);
		}
	}

	/* Returns true with the minimal contiguous dirty slot span [start, start+count)
	 * when at least one sampler slot differs from hardware-bound state. */
	bool FlushSamplers(SlotRange &range)
	{
		if (samplerDirtyMask == 0) {
			return false;
		}
		uint32_t first = static_cast<uint32_t>(kMaxTextures);
		uint32_t last = 0;
		for (uint32_t i = 0; i < static_cast<uint32_t>(kMaxTextures); i++) {
			if ((samplerDirtyMask & (uint32_t{1} << i)) != 0) {
				if (first == static_cast<uint32_t>(kMaxTextures)) {
					first = i;
				}
				last = i;
			}
		}
		for (uint32_t i = first; i <= last; i++) {
			boundSamplers[i] = desiredSamplers[i];
		}
		samplerDirtyMask = 0;
		range.start = first;
		range.count = (last - first) + 1u;
		return true;
	}

	/* Immediate sampler override (param.nextSampler) inside UploadParams().
	 * Returns true only when hardware slot `unit` actually changes. */
	bool SetSamplerImmediate(size_t unit, const void *samplerState)
	{
		if (unit >= kMaxTextures) {
			return false;
		}
		desiredSamplers[unit] = samplerState;
		samplerDirtyMask &= ~(uint32_t{1} << unit);
		if (boundSamplers[unit] == samplerState) {
			return false;
		}
		boundSamplers[unit] = samplerState;
		return true;
	}

	/* Returns bitmask of hardware sampler slots that held `samplerState` and
	 * must be unbound on D3D11. */
	uint32_t InvalidateSampler(const void *samplerState)
	{
		if (!samplerState) {
			return 0;
		}
		uint32_t unboundMask = 0;
		for (size_t i = 0; i < kMaxTextures; i++) {
			if (desiredSamplers[i] == samplerState) {
				desiredSamplers[i] = nullptr;
			}
			if (boundSamplers[i] == samplerState) {
				boundSamplers[i] = nullptr;
				unboundMask |= (uint32_t{1} << i);
			}
			if (desiredSamplers[i] != boundSamplers[i]) {
				samplerDirtyMask |= (uint32_t{1} << i);
			} else {
				samplerDirtyMask &= ~(uint32_t{1} << i);
			}
		}
		return unboundMask;
	}

	/* Tracks both texture handle and exact SRV pointer (so sRGB vs linear view
	 * switches on the same texture are never skipped). Returns true when the
	 * caller must emit PSSetShaderResources(unit, 1, &view). */
	bool BindTexture(size_t unit, const void *tex, const void *view, const void *resource)
	{
		if (unit >= kMaxTextures) {
			return false;
		}
		if (boundTextures[unit] == tex && boundTextureViews[unit] == view &&
		    boundTextureResources[unit] == resource) {
			return false;
		}
		boundTextures[unit] = tex;
		boundTextureViews[unit] = view;
		boundTextureResources[unit] = resource;
		if (view != nullptr && resource != nullptr && boundRenderTargetResource == resource) {
			boundRenderTargetResource = nullptr;
		}
		if (view != nullptr) {
			boundTextureMask |= (uint32_t{1} << unit);
		} else {
			boundTextureMask &= ~(uint32_t{1} << unit);
		}
		return true;
	}

	bool IsResourceBoundAsRenderTarget(const void *resource) const
	{
		return resource != nullptr && boundRenderTargetResource == resource;
	}

	/* Scans only currently-bound SRV slots and clears every slot whose
	 * underlying ID3D11Resource matches `rtvResource` (catching both direct
	 * textures and paired NV12/P010 Y/UV planes). Returns the bitmask of slots
	 * the caller must unbind BEFORE calling OMSetRenderTargets. */
	uint32_t UnbindHazardSRVsForRenderTarget(const void *rtvResource)
	{
		if (!rtvResource || boundTextureMask == 0) {
			return 0;
		}
		uint32_t clearedMask = 0;
		for (uint32_t i = 0; i < static_cast<uint32_t>(kMaxTextures); i++) {
			const uint32_t bit = uint32_t{1} << i;
			if ((boundTextureMask & bit) == 0) {
				continue;
			}
			if (boundTextureResources[i] == rtvResource) {
				boundTextures[i] = nullptr;
				boundTextureViews[i] = nullptr;
				boundTextureResources[i] = nullptr;
				boundTextureMask &= ~bit;
				clearedMask |= bit;
			}
		}
		return clearedMask;
	}

	void SetBoundRenderTarget(const void *rtvResource) { boundRenderTargetResource = rtvResource; }

	void ClearBoundRenderTarget() { boundRenderTargetResource = nullptr; }

	/* Unbinds any SRV slots referencing `tex` or underlying `resource`
	 * (texture destruction, swapchain resize, keyed-mutex release). */
	uint32_t UnbindTexture(const void *tex, const void *resource)
	{
		if ((!tex && !resource) || boundTextureMask == 0) {
			return 0;
		}
		uint32_t clearedMask = 0;
		for (uint32_t i = 0; i < static_cast<uint32_t>(kMaxTextures); i++) {
			const uint32_t bit = uint32_t{1} << i;
			if ((boundTextureMask & bit) == 0) {
				continue;
			}
			if ((tex && boundTextures[i] == tex) || (resource && boundTextureResources[i] == resource)) {
				boundTextures[i] = nullptr;
				boundTextureViews[i] = nullptr;
				boundTextureResources[i] = nullptr;
				boundTextureMask &= ~bit;
				clearedMask |= bit;
			}
		}
		return clearedMask;
	}

	/* Clears all currently-bound SRVs (e.g. device_begin_scene). Returns false
	 * when no SRV is bound, or true with the minimal occupied slot range. */
	bool ClearAllBoundTextures(SlotRange &range)
	{
		if (boundTextureMask == 0) {
			return false;
		}
		uint32_t first = static_cast<uint32_t>(kMaxTextures);
		uint32_t last = 0;
		for (uint32_t i = 0; i < static_cast<uint32_t>(kMaxTextures); i++) {
			if ((boundTextureMask & (uint32_t{1} << i)) != 0) {
				if (first == static_cast<uint32_t>(kMaxTextures)) {
					first = i;
				}
				last = i;
			}
		}
		for (uint32_t i = first; i <= last; i++) {
			boundTextures[i] = nullptr;
			boundTextureViews[i] = nullptr;
			boundTextureResources[i] = nullptr;
		}
		boundTextureMask = 0;
		range.start = first;
		range.count = (last - first) + 1u;
		return true;
	}
};
