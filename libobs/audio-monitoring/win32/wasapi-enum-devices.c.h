#include "build/libobs-ported-wasapi-enum-devices.pch.h"

/* The Windows WASAPI audio monitor's device enumeration (#7051): the endpoint
 * list the settings UI shows and devices_match(), which decides whether a
 * monitoring device id names the default endpoint. Every COM call, every
 * conversion and the callback are steps of wasapi-enum-devices-adapter.c.h,
 * so the core in rust/obs-audio-monitoring/src/wasapi_enum_devices.rs replaces
 * this file statement for statement. The locals the C keeps across those steps
 * -- the enumerator, the collection, the per-device objects and the converted
 * id -- stay in the C; the Rust half sees them as opaque handles. */

static bool get_device_info(obs_enum_audio_device_cb cb, void *data, IMMDeviceCollection *collection, UINT idx)
{
	IPropertyStore *store = NULL;
	IMMDevice *device = NULL;
	PROPVARIANT *name_var = NULL;
	WCHAR *w_id = NULL;
	bool cont = true;
	HRESULT hr;

	hr = wasapi_enum_item(collection, idx, &device);
	if (FAILED(hr)) {
		goto fail;
	}

	hr = wasapi_enum_device_id(device, &w_id);
	if (FAILED(hr)) {
		goto fail;
	}

	hr = wasapi_enum_open_property_store(device, &store);
	if (FAILED(hr)) {
		goto fail;
	}

	name_var = wasapi_enum_friendly_name(store);
	if (!name_var) {
		goto fail;
	}

	cont = wasapi_enum_call_callback(cb, data, name_var, w_id);
	wasapi_enum_clear_name(name_var);

fail:
	wasapi_enum_release_store(store);
	wasapi_enum_release_device(device);
	wasapi_enum_free_id(w_id);
	return cont;
}

void obs_enum_audio_monitoring_devices(obs_enum_audio_device_cb cb, void *data)
{
	IMMDeviceEnumerator *enumerator = NULL;
	IMMDeviceCollection *collection = NULL;
	UINT count;
	HRESULT hr;

	hr = wasapi_enum_create_enumerator(&enumerator);
	if (FAILED(hr)) {
		goto fail;
	}

	hr = wasapi_enum_enum_endpoints(enumerator, &collection);
	if (FAILED(hr)) {
		goto fail;
	}

	hr = wasapi_enum_endpoint_count(collection, &count);
	if (FAILED(hr)) {
		goto fail;
	}

	for (UINT i = 0; i < count; i++) {
		if (!get_device_info(cb, data, collection, i)) {
			break;
		}
	}

fail:
	wasapi_enum_release_enumerator(enumerator);
	wasapi_enum_release_collection(collection);
}

static void get_default_id(char **p_id)
{
	IMMDeviceEnumerator *immde = NULL;
	IMMDevice *device = NULL;
	WCHAR *w_id = NULL;
	HRESULT hr;

	if (*p_id)
		return;

	hr = wasapi_enum_create_enumerator(&immde);
	if (FAILED(hr)) {
		goto fail;
	}

	hr = wasapi_enum_default_endpoint(immde, &device);
	if (FAILED(hr)) {
		goto fail;
	}

	hr = wasapi_enum_device_id(device, &w_id);
	if (FAILED(hr)) {
		goto fail;
	}

	wasapi_enum_id_text(w_id, p_id);

fail:
	if (!*p_id)
		*p_id = bzalloc(1);
	wasapi_enum_release_enumerator(immde);
	wasapi_enum_release_device(device);
	wasapi_enum_free_id(w_id);
}

bool devices_match(const char *id1, const char *id2);

bool devices_match(const char *id1, const char *id2)
{
	char *default_id = NULL;
	bool match;

	if (!id1 || !id2)
		return false;

	if (strcmp(id1, "default") == 0) {
		get_default_id(&default_id);
		id1 = default_id;
	}
	if (strcmp(id2, "default") == 0) {
		get_default_id(&default_id);
		id2 = default_id;
	}

	match = strcmp(id1, id2) == 0;
	bfree(default_id);

	return match;
}
