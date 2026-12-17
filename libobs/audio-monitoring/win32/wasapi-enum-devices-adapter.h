#pragma once

#include <windows.h>
#include <mmdeviceapi.h>
#include <propsys.h>

#include "obs.h"

/* The C half of audio-monitoring/win32/wasapi-enum-devices.c.h (#7051): the
 * COM calls, the wide-to-UTF-8 conversions and the device callback of the
 * monitor device enumeration, one step each. The reference file keeps the
 * control flow and the local pointers; the safe core in
 * rust/obs-audio-monitoring/src/wasapi_enum_devices.rs makes the decisions and
 * asks for these steps in the C's order, so the two can be compared call for
 * call.
 *
 * wasapi_enum_friendly_name() owns the PROPVARIANT the C kept on its stack:
 * the returned pointer is zeroed (PropVariantInit) before GetValue() and
 * freed by wasapi_enum_clear_name(), or by the call itself when GetValue()
 * fails, as the C never cleared a failed variant. */

HRESULT wasapi_enum_create_enumerator(IMMDeviceEnumerator **enumerator);
HRESULT wasapi_enum_enum_endpoints(IMMDeviceEnumerator *enumerator, IMMDeviceCollection **collection);
HRESULT wasapi_enum_endpoint_count(IMMDeviceCollection *collection, UINT *count);
void wasapi_enum_release_enumerator(IMMDeviceEnumerator *enumerator);
void wasapi_enum_release_collection(IMMDeviceCollection *collection);

HRESULT wasapi_enum_item(IMMDeviceCollection *collection, UINT index, IMMDevice **device);
HRESULT wasapi_enum_device_id(IMMDevice *device, WCHAR **id);
HRESULT wasapi_enum_open_property_store(IMMDevice *device, IPropertyStore **store);
PROPVARIANT *wasapi_enum_friendly_name(IPropertyStore *store);
bool wasapi_enum_call_callback(obs_enum_audio_device_cb cb, void *data, PROPVARIANT *name, WCHAR *id);
void wasapi_enum_clear_name(PROPVARIANT *name);
void wasapi_enum_release_store(IPropertyStore *store);
void wasapi_enum_release_device(IMMDevice *device);
void wasapi_enum_free_id(WCHAR *id);

HRESULT wasapi_enum_default_endpoint(IMMDeviceEnumerator *enumerator, IMMDevice **device);
void wasapi_enum_id_text(WCHAR *id, char **text);
void wasapi_enum_free_text(char *text);
