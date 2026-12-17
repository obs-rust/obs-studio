#include "build/libobs-ported-wasapi-enum-devices.pch.h"

/* The C half of the WASAPI monitor device enumeration (#7051). Every COM
 * call, conversion and callback of audio-monitoring/win32/wasapi-enum-devices.c.h
 * is one step here, so the reference file and the safe core in
 * rust/obs-audio-monitoring/src/wasapi_enum_devices.rs ask for the same work
 * in the same order. The steps are not static because the Rust half of the
 * unit links against them; they carry no EXPORT and stay inside libobs. */

#ifdef __MINGW32__

#ifdef DEFINE_PROPERTYKEY
#undef DEFINE_PROPERTYKEY
#endif
#define DEFINE_PROPERTYKEY(id, a, b, c, d, e, f, g, h, i, j, k, l) \
	const PROPERTYKEY id = {{a,                                \
				 b,                                \
				 c,                                \
				 {                                 \
					 d,                        \
					 e,                        \
					 f,                        \
					 g,                        \
					 h,                        \
					 i,                        \
					 j,                        \
					 k,                        \
				 }},                               \
				l};
DEFINE_PROPERTYKEY(PKEY_Device_FriendlyName, 0xa45c254e, 0xdf1c, 0x4efd, 0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0,
		   14);

#endif

HRESULT wasapi_enum_create_enumerator(IMMDeviceEnumerator **enumerator)
{
	return CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &IID_IMMDeviceEnumerator,
				(void **)enumerator);
}

HRESULT wasapi_enum_enum_endpoints(IMMDeviceEnumerator *enumerator, IMMDeviceCollection **collection)
{
	return enumerator->lpVtbl->EnumAudioEndpoints(enumerator, eRender, DEVICE_STATE_ACTIVE, collection);
}

HRESULT wasapi_enum_endpoint_count(IMMDeviceCollection *collection, UINT *count)
{
	return collection->lpVtbl->GetCount(collection, count);
}

void wasapi_enum_release_enumerator(IMMDeviceEnumerator *enumerator)
{
	safe_release(enumerator);
}

void wasapi_enum_release_collection(IMMDeviceCollection *collection)
{
	safe_release(collection);
}

HRESULT wasapi_enum_item(IMMDeviceCollection *collection, UINT index, IMMDevice **device)
{
	return collection->lpVtbl->Item(collection, index, device);
}

HRESULT wasapi_enum_device_id(IMMDevice *device, WCHAR **id)
{
	return device->lpVtbl->GetId(device, id);
}

HRESULT wasapi_enum_open_property_store(IMMDevice *device, IPropertyStore **store)
{
	return device->lpVtbl->OpenPropertyStore(device, STGM_READ, store);
}

/* The C's stack PROPVARIANT, zeroed the way PropVariantInit() does. A failed
 * GetValue() frees it without clearing, as the C's fail label skipped
 * PropVariantClear() on the stack copy. */
PROPVARIANT *wasapi_enum_friendly_name(IPropertyStore *store)
{
	PROPVARIANT *name = bzalloc(sizeof(*name));
	HRESULT hr = store->lpVtbl->GetValue(store, &PKEY_Device_FriendlyName, name);

	if (FAILED(hr)) {
		bfree(name);
		return NULL;
	}

	return name;
}

bool wasapi_enum_call_callback(obs_enum_audio_device_cb cb, void *data, PROPVARIANT *name, WCHAR *id)
{
	char utf8_name[512];
	char utf8_id[512];

	os_wcs_to_utf8(id, 0, utf8_id, 512);
	os_wcs_to_utf8(name->pwszVal, 0, utf8_name, 512);

	return cb(data, utf8_name, utf8_id);
}

void wasapi_enum_clear_name(PROPVARIANT *name)
{
	PropVariantClear(name);
	bfree(name);
}

void wasapi_enum_release_store(IPropertyStore *store)
{
	safe_release(store);
}

void wasapi_enum_release_device(IMMDevice *device)
{
	safe_release(device);
}

void wasapi_enum_free_id(WCHAR *id)
{
	if (id) {
		CoTaskMemFree(id);
	}
}

HRESULT wasapi_enum_default_endpoint(IMMDeviceEnumerator *enumerator, IMMDevice **device)
{
	return enumerator->lpVtbl->GetDefaultAudioEndpoint(enumerator, eRender, eConsole, device);
}

void wasapi_enum_id_text(WCHAR *id, char **text)
{
	os_wcs_to_utf8_ptr(id, 0, text);
}

void wasapi_enum_free_text(char *text)
{
	bfree(text);
}

#ifdef __MINGW32__
#undef DEFINE_PROPERTYKEY
#endif
