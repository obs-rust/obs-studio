/* Draws that bypass device_draw (obs-rust/obs-studio#7424).
 * device_load_vertexshader and device_load_pixelshader only record the wanted
 * shader in D3D11PipelineState. FlushVertexShader, FlushPixelShader and
 * FlushSamplers bind it, and device_draw is the only caller that makes them.
 * Code that calls ID3D11DeviceContext::Draw itself, like the NV12 probe in
 * HasBadNV12Output, must flush first: a draw with no shaders bound hangs some
 * drivers (DXGI_ERROR_DEVICE_HUNG).
 *
 * Platform neutral, so the Linux cmocka lane tests it directly
 * (test/cmocka/test_d3d11_direct_draw.cpp). */

#pragma once

#include <utility>

namespace obs_d3d11 {

/* Binds the recorded shaders and samplers, then draws. Each flush does
 * nothing when its state has not changed since the last flush. */
template<typename FlushVSFn, typename FlushPSFn, typename FlushSamplersFn, typename DrawFn>
inline void FlushThenDraw(FlushVSFn &&flush_vs, FlushPSFn &&flush_ps, FlushSamplersFn &&flush_samplers, DrawFn &&draw)
{
	flush_vs();
	flush_ps();
	flush_samplers();
	draw();
}

/* Runs an unbind step once: on Run(), or else when it goes out of scope,
 * including during a throw. Declare it after the shaders a direct draw uses,
 * so it unbinds them before they are destroyed. */
template<typename UnbindFn> class UnbindOnce {
public:
	explicit UnbindOnce(UnbindFn unbind) : unbind_(std::move(unbind)) {}
	UnbindOnce(const UnbindOnce &) = delete;
	UnbindOnce &operator=(const UnbindOnce &) = delete;
	~UnbindOnce() { Run(); }

	void Run()
	{
		if (done_) {
			return;
		}
		done_ = true;
		unbind_();
	}

private:
	UnbindFn unbind_;
	bool done_ = false;
};

/* Unbinds every pipeline stage a direct draw (such as HasBadNV12Output)
 * touches before stack-allocated shaders, vertex buffers, and render targets
 * are staged or destroyed (obs-rust/obs-studio#7545).
 * RED stub: mirrors master before the fix (only unbinds shaders). */
template<typename UnbindShadersFn, typename UnbindVertexBufferFn, typename UnbindRenderTargetFn>
inline void CleanupDirectDrawProbe(UnbindShadersFn &&unbind_shaders, UnbindVertexBufferFn &&, UnbindRenderTargetFn &&)
{
	unbind_shaders();
}

/* Returns true when an HRESULT from ID3D11Device::GetDeviceRemovedReason()
 * indicates device removal/hang/reset (anything other than S_OK / 0).
 * RED stub: mirrors master before the fix (never checks removed reason). */
inline bool IsDeviceRemovedReason(long)
{
	return false;
}

} // namespace obs_d3d11
