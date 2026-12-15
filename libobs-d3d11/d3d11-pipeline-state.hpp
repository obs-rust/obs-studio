/* Platform-neutral D3D11 pipeline state tracker (obs-rust/obs-studio#6562).
 * Tracks logical vs hardware-bound vertex/pixel shaders, samplers, SRVs, and
 * render targets so consecutive draws can defer redundant unbinds while
 * strictly resolving RTV/SRV hazards and resource-destruction invalidations.
 *
 * Platform neutral, so Linux/macOS/Windows cmocka lanes test it directly
 * (test/cmocka/test_d3d11_upload_and_pipeline_state.cpp). */

#pragma once

#include <cstddef>
#include <cstdint>

struct D3D11PipelineState {
	static constexpr size_t kMaxTextures = 16;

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

	/* Baseline behavior (RED): unloading sets bound state immediately so
	 * every gs_technique_end() -> gs_technique_begin_pass() churns D3D11. */
	void SetVertexShader(const void *vs)
	{
		curVertexShader = vs;
		if (!vs) {
			boundVertexShader = nullptr;
		}
	}

	bool FlushVertexShader(const void *&outVS)
	{
		if (boundVertexShader == curVertexShader) {
			return false;
		}
		boundVertexShader = curVertexShader;
		outVS = curVertexShader;
		return true;
	}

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

	void SetPixelShader(const void *ps, const void *const *defaultSamplers)
	{
		curPixelShader = ps;
		if (!ps) {
			boundPixelShader = nullptr;
			for (size_t i = 0; i < kMaxTextures; i++) {
				desiredSamplers[i] = nullptr;
				boundSamplers[i] = nullptr;
				boundTextures[i] = nullptr;
				boundTextureViews[i] = nullptr;
				boundTextureResources[i] = nullptr;
			}
			samplerDirtyMask = (uint32_t{1} << kMaxTextures) - 1u;
			boundTextureMask = 0;
			return;
		}
		if (defaultSamplers) {
			for (size_t i = 0; i < kMaxTextures; i++) {
				desiredSamplers[i] = defaultSamplers[i];
				samplerDirtyMask |= (uint32_t{1} << i);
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

	uint32_t UnbindHazardSRVsForRenderTarget(const void *rtvResource)
	{
		(void)rtvResource;
		return 0;
	}

	void SetBoundRenderTarget(const void *rtvResource) { boundRenderTargetResource = rtvResource; }

	void ClearBoundRenderTarget() { boundRenderTargetResource = nullptr; }

	uint32_t UnbindTexture(const void *tex, const void *resource)
	{
		(void)tex;
		(void)resource;
		return 0;
	}

	bool ClearAllBoundTextures(SlotRange &range)
	{
		for (size_t i = 0; i < kMaxTextures; i++) {
			boundTextures[i] = nullptr;
			boundTextureViews[i] = nullptr;
			boundTextureResources[i] = nullptr;
		}
		boundTextureMask = 0;
		range.start = 0;
		range.count = static_cast<uint32_t>(kMaxTextures);
		return true;
	}
};
