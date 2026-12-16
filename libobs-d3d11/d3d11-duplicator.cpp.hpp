/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs-d3d11/build/d3d11.pch.hpp"

static inline uint64_t pack_dxgi_luid(const LUID &luid)
{
	return (static_cast<uint64_t>(static_cast<uint32_t>(luid.HighPart)) << 32) |
	       static_cast<uint64_t>(luid.LowPart);
}

static inline bool find_monitor_on_adapter(IDXGIAdapter1 *candAdapter, int targetIdx, int &seen, IDXGIOutput **outFound)
{
	for (UINT outIdx = 0;; outIdx++) {
		ComPtr<IDXGIOutput> candOut;
		if (candAdapter->EnumOutputs(outIdx, candOut.Assign()) == DXGI_ERROR_NOT_FOUND) {
			return false;
		}
		if (seen++ == targetIdx) {
			*outFound = candOut.Detach();
			return true;
		}
	}
}

static inline bool get_monitor_on_any_adapter(gs_device_t *device, int monitor_idx, IDXGIOutput **dxgiOutput,
					      ComPtr<ID3D11Device> &captureDeviceOut,
					      obs_d3d11::DuplicatorCapturePlan *planOut)
{
	if (monitor_idx < 0 || !device || !device->factory) {
		return false;
	}

	DXGI_ADAPTER_DESC obsDesc{};
	const uint64_t obsLuid = SUCCEEDED(device->adapter->GetDesc(&obsDesc)) ? pack_dxgi_luid(obsDesc.AdapterLuid)
									       : 0ULL;

	int seen = 0;
	for (UINT adapterIdx = 0;; adapterIdx++) {
		ComPtr<IDXGIAdapter1> candAdapter;
		if (device->factory->EnumAdapters1(adapterIdx, candAdapter.Assign()) == DXGI_ERROR_NOT_FOUND) {
			break;
		}
		ComPtr<IDXGIOutput> candOut;
		if (!find_monitor_on_adapter(candAdapter, monitor_idx, seen, candOut.Assign())) {
			continue;
		}
		DXGI_ADAPTER_DESC1 candDesc{};
		if (FAILED(candAdapter->GetDesc1(&candDesc))) {
			return false;
		}
		const uint64_t candLuid = pack_dxgi_luid(candDesc.AdapterLuid);
		const auto plan = obs_d3d11::SelectDuplicatorCapturePlan(obsLuid, adapterIdx, candLuid, true);
		if (plan.mode != obs_d3d11::DuplicatorCaptureMode::CoLocatedCrossAdapterRing) {
			return false;
		}
		ComPtr<ID3D11Device> helperDev;
		ComPtr<ID3D11DeviceContext> helperCtx;
		const D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_0};
		if (FAILED(D3D11CreateDevice(candAdapter, D3D_DRIVER_TYPE_UNKNOWN, nullptr, 0, levels, 1,
					     D3D11_SDK_VERSION, helperDev.Assign(), nullptr, helperCtx.Assign()))) {
			return false;
		}
		blog(LOG_INFO,
		     "d3d11-duplicator: monitor %d owned by adapter %u (LUID 0x%llx != OBS LUID 0x%llx); "
		     "starting co-located cross-adapter capture helper (ring=%u)",
		     monitor_idx, plan.owner_adapter_index, static_cast<unsigned long long>(plan.owner_adapter_luid),
		     static_cast<unsigned long long>(obsLuid), plan.ring_capacity);
		captureDeviceOut = std::move(helperDev);
		if (planOut) {
			*planOut = plan;
		}
		*dxgiOutput = candOut.Detach();
		return true;
	}
	return false;
}

static inline bool get_monitor(gs_device_t *device, int monitor_idx, IDXGIOutput **dxgiOutput)
{
	HRESULT hr;

	hr = device->adapter->EnumOutputs(static_cast<UINT>(monitor_idx), dxgiOutput);
	if (FAILED(hr)) {
		if (hr == DXGI_ERROR_NOT_FOUND) {
			return false;
		}

		throw HRError("Failed to get output", hr);
	}

	return true;
}

void gs_duplicator::Start()
{
	ComPtr<IDXGIOutput5> output5;
	ComPtr<IDXGIOutput1> output1;
	ComPtr<IDXGIOutput> output;
	ComPtr<ID3D11Device> helperDevice;
	ID3D11Device *dupDevice = device->device;
	HRESULT hr;

	if (!get_monitor(device, idx, output.Assign())) {
		obs_d3d11::DuplicatorCapturePlan plan{};
		if (!get_monitor_on_any_adapter(device, idx, output.Assign(), helperDevice, &plan)) {
			throw "Invalid monitor index";
		}
		dupDevice = helperDevice;
	}

	hr = output->QueryInterface(IID_PPV_ARGS(output5.Assign()));
	hdr = false;
	sdr_white_nits = 80.f;
	if (SUCCEEDED(hr)) {
		constexpr DXGI_FORMAT supportedFormats[]{
			DXGI_FORMAT_R16G16B16A16_FLOAT,
			DXGI_FORMAT_B8G8R8A8_UNORM,
		};
		hr = output5->DuplicateOutput1(dupDevice, 0, _countof(supportedFormats), supportedFormats,
					       duplicator.Assign());
		if (FAILED(hr)) {
			throw HRError("Failed to DuplicateOutput1", hr);
		}
		DXGI_OUTPUT_DESC desc;
		if (SUCCEEDED(output->GetDesc(&desc))) {
			gs_monitor_color_info info = device->GetMonitorColorInfo(desc.Monitor);
			hdr = info.hdr;
			sdr_white_nits = (float)info.sdr_white_nits;
		}
	} else {
		hr = output->QueryInterface(IID_PPV_ARGS(output1.Assign()));
		if (FAILED(hr)) {
			throw HRError("Failed to query IDXGIOutput1", hr);
		}

		hr = output1->DuplicateOutput(dupDevice, duplicator.Assign());
		if (FAILED(hr)) {
			throw HRError("Failed to DuplicateOutput", hr);
		}
	}
}

gs_duplicator::gs_duplicator(gs_device_t *device_, int monitor_idx)
	: gs_obj(device_, gs_type::gs_duplicator),
	  texture(nullptr),
	  idx(monitor_idx),
	  refs(1),
	  updated(false)
{
	Start();
}

gs_duplicator::~gs_duplicator()
{
	delete texture;
}

extern "C" {

EXPORT bool device_get_duplicator_monitor_info(gs_device_t *device, int monitor_idx, struct gs_monitor_info *info)
{
	DXGI_OUTPUT_DESC desc;
	HRESULT hr;

	try {
		ComPtr<IDXGIOutput> output;

		if (!get_monitor(device, monitor_idx, output.Assign())) {
			return false;
		}

		hr = output->GetDesc(&desc);
		if (FAILED(hr)) {
			throw HRError("GetDesc failed", hr);
		}

	} catch (const HRError &error) {
		blog(LOG_ERROR,
		     "device_get_duplicator_monitor_info: "
		     "%s (%08lX)",
		     error.str, error.hr);
		return false;
	}

	switch (desc.Rotation) {
	case DXGI_MODE_ROTATION_UNSPECIFIED:
	case DXGI_MODE_ROTATION_IDENTITY:
		info->rotation_degrees = 0;
		break;

	case DXGI_MODE_ROTATION_ROTATE90:
		info->rotation_degrees = 90;
		break;

	case DXGI_MODE_ROTATION_ROTATE180:
		info->rotation_degrees = 180;
		break;

	case DXGI_MODE_ROTATION_ROTATE270:
		info->rotation_degrees = 270;
		break;
	}

	info->x = desc.DesktopCoordinates.left;
	info->y = desc.DesktopCoordinates.top;
	info->cx = desc.DesktopCoordinates.right - info->x;
	info->cy = desc.DesktopCoordinates.bottom - info->y;

	return true;
}

EXPORT int device_duplicator_get_monitor_index(gs_device_t *device, void *monitor)
{
	const HMONITOR handle = (HMONITOR)monitor;

	int index = -1;

	UINT output = 0;
	while (index == -1) {
		IDXGIOutput *pOutput;
		const HRESULT hr = device->adapter->EnumOutputs(output, &pOutput);
		if (hr == DXGI_ERROR_NOT_FOUND) {
			break;
		}

		if (SUCCEEDED(hr)) {
			DXGI_OUTPUT_DESC desc;
			if (SUCCEEDED(pOutput->GetDesc(&desc))) {
				if (desc.Monitor == handle) {
					// DXGI indexes use UINT; the C API uses the same-width int.
					index = static_cast<int>(output);
				}
			} else {
				blog(LOG_ERROR,
				     "device_duplicator_get_monitor_index: "
				     "Failed to get desc (%08lX)",
				     hr);
			}

			pOutput->Release();
		} else if (hr == DXGI_ERROR_NOT_FOUND) {
			blog(LOG_ERROR,
			     "device_duplicator_get_monitor_index: "
			     "Failed to get output (%08lX)",
			     hr);
		}

		++output;
	}

	return index;
}

static std::unordered_map<int, gs_duplicator *> instances;

void reset_duplicators(void)
{
	for (std::pair<const int, gs_duplicator *> &pair : instances) {
		pair.second->updated = false;
	}
}

EXPORT gs_duplicator_t *device_duplicator_create(gs_device_t *device, int monitor_idx)
{
	gs_duplicator *duplicator = nullptr;

	const auto it = instances.find(monitor_idx);
	if (it != instances.end()) {
		duplicator = it->second;
		duplicator->refs++;
		return duplicator;
	}

	try {
		duplicator = new gs_duplicator(device, monitor_idx);
		instances[monitor_idx] = duplicator;

	} catch (const char *error) {
		blog(LOG_DEBUG, "device_duplicator_create: %s", error);
		return nullptr;

	} catch (const HRError &error) {
		blog(LOG_DEBUG, "device_duplicator_create: %s (%08lX)", error.str, error.hr);
		return nullptr;
	}

	return duplicator;
}

EXPORT void gs_duplicator_destroy(gs_duplicator_t *duplicator)
{
	if (--duplicator->refs == 0) {
		instances.erase(duplicator->idx);
		delete duplicator;
	}
}

static inline void copy_texture(gs_duplicator_t *d, ID3D11Texture2D *tex)
{
	D3D11_TEXTURE2D_DESC desc;
	tex->GetDesc(&desc);
	const gs_color_format format = ConvertDXGITextureFormat(desc.Format);
	const gs_color_format general_format = gs_generalize_format(format);

	if (!d->texture || (d->texture->width != desc.Width) || (d->texture->height != desc.Height) ||
	    (d->texture->format != general_format)) {

		delete d->texture;
		d->texture = (gs_texture_2d *)gs_texture_create(desc.Width, desc.Height, general_format, 1, nullptr, 0);
		d->color_space =
			d->hdr ? GS_CS_709_SCRGB
			       : ((desc.Format == DXGI_FORMAT_R16G16B16A16_FLOAT) ? GS_CS_SRGB_16F : GS_CS_SRGB);
	}

	if (d->texture) {
		d->device->context->CopyResource(d->texture->texture, tex);
	}
}

EXPORT bool gs_duplicator_update_frame(gs_duplicator_t *d)
{
	DXGI_OUTDUPL_FRAME_INFO info;
	ComPtr<ID3D11Texture2D> tex;
	ComPtr<IDXGIResource> res;
	HRESULT hr;

	if (!d->duplicator) {
		return false;
	}
	if (d->updated) {
		return true;
	}

	hr = d->duplicator->AcquireNextFrame(0, &info, res.Assign());
	if (hr == DXGI_ERROR_ACCESS_LOST) {
		return false;

	} else if (hr == DXGI_ERROR_WAIT_TIMEOUT) {
		return true;

	} else if (FAILED(hr)) {
		blog(LOG_ERROR,
		     "gs_duplicator_update_frame: Failed to update "
		     "frame (%08lX)",
		     hr);
		return false;
	}

	if (d->texture && info.LastPresentTime.QuadPart == 0 && info.AccumulatedFrames == 0) {
		/* Cursor-only metadata update: no desktop pixels changed since
		 * the previous frame, so skip the full-desktop GPU copy (#6567). */
		d->duplicator->ReleaseFrame();
		d->updated = true;
		return true;
	}

	hr = res->QueryInterface(__uuidof(ID3D11Texture2D), (void **)tex.Assign());
	if (FAILED(hr)) {
		blog(LOG_ERROR,
		     "gs_duplicator_update_frame: Failed to query "
		     "ID3D11Texture2D (%08lX)",
		     hr);
		d->duplicator->ReleaseFrame();
		return true;
	}

	copy_texture(d, tex);
	d->duplicator->ReleaseFrame();
	d->updated = true;
	return true;
}

EXPORT gs_texture_t *gs_duplicator_get_texture(gs_duplicator_t *duplicator)
{
	return duplicator->texture;
}

EXPORT enum gs_color_space gs_duplicator_get_color_space(gs_duplicator_t *duplicator)
{
	return duplicator->color_space;
}

EXPORT float gs_duplicator_get_sdr_white_level(gs_duplicator_t *duplicator)
{
	return duplicator->sdr_white_nits;
}
}
