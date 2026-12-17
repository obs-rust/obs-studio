/* Test-only oracle: the unmodified
 * libobs/audio-monitoring/win32/wasapi-enum-devices.c.h (#7051), the Windows
 * WASAPI monitor's device enumeration and devices_match(), over a fake COM
 * host: the IMMDeviceEnumerator, IMMDeviceCollection, IMMDevice and
 * IPropertyStore are plain structs whose first member is their vtable, so the
 * file's real COM calls run against them and every call it makes is recorded
 * in order.
 *
 * The driver runs one scenario from a clean host and leaves the trace, the
 * number of callbacks it delivered and its one result behind for the parity
 * test, which runs the same scenario through the Rust core.
 *
 * The renamed calls' declarations come from the real headers through
 * wasapi_enum_devices_host.h, so their signatures cannot drift from libobs. */
#include "wasapi_enum_devices_host.h"

/* ---- the trace ------------------------------------------------------ */

#define ORACLE_ENUM_TRACE_MAX 256
#define ORACLE_ENUM_EVENT_MAX 256
#define ORACLE_ENUM_MAX_DEVICES 2

static char trace_events[ORACLE_ENUM_TRACE_MAX][ORACLE_ENUM_EVENT_MAX];
static size_t trace_len;

void oracle_wasapi_enum_trace(const char *event)
{
	size_t len;

	if (trace_len >= ORACLE_ENUM_TRACE_MAX)
		return;
	len = strlen(event);
	if (len >= ORACLE_ENUM_EVENT_MAX)
		len = ORACLE_ENUM_EVENT_MAX - 1;
	memcpy(trace_events[trace_len], event, len);
	trace_events[trace_len][len] = '\0';
	trace_len++;
}

size_t oracle_wasapi_enum_trace_len(void)
{
	return trace_len;
}

const char *oracle_wasapi_enum_trace_at(size_t index)
{
	return index < trace_len ? trace_events[index] : "";
}

/* ---- the knobs ------------------------------------------------------ */

/* The endpoints the fake collection holds. The names and ids are mutable
 * arrays because IPropertyStore::GetValue() hands the name out as LPWSTR,
 * and the C only reads it. */
static WCHAR device_names[ORACLE_ENUM_MAX_DEVICES][32] = {{L"Speakers"}, {L"Headphones"}};
static WCHAR device_ids[ORACLE_ENUM_MAX_DEVICES][32] = {{L"id-0"}, {L"id-1"}};
/* Not `default_id`: devices_match() has a local of that name, and /W4 /WX
 * makes the shadowing C4459 fatal. */
static WCHAR default_endpoint_id[32] = L"id-0";
static UINT device_count = (UINT)ORACLE_ENUM_MAX_DEVICES;
static bool item_fails[ORACLE_ENUM_MAX_DEVICES];
static bool get_id_fails[ORACLE_ENUM_MAX_DEVICES];
static bool open_store_fails[ORACLE_ENUM_MAX_DEVICES];
static bool get_value_fails[ORACLE_ENUM_MAX_DEVICES];
static bool create_fails;
static bool enum_fails;
static bool count_fails;
static bool default_endpoint_fails;
static bool default_get_id_fails;
static bool callback_continue = true;
static bool match_result;
static size_t callback_count;

/* ---- the fake COM objects ------------------------------------------- */

struct oracle_enum_device_object {
	const IMMDeviceVtbl *lpVtbl;
	UINT index;
	bool is_default;
};

struct oracle_enum_store_object {
	const IPropertyStoreVtbl *lpVtbl;
	UINT index;
};

static IMMDeviceEnumeratorVtbl enumerator_vtbl;
static IMMDeviceCollectionVtbl collection_vtbl;
static IMMDeviceVtbl device_vtbl;
static IPropertyStoreVtbl store_vtbl;

static struct {
	const IMMDeviceEnumeratorVtbl *lpVtbl;
} fake_enumerator;

static struct {
	const IMMDeviceCollectionVtbl *lpVtbl;
} fake_collection;

static struct oracle_enum_device_object device_objects[ORACLE_ENUM_MAX_DEVICES];
static struct oracle_enum_device_object default_device_object;
static struct oracle_enum_store_object store_objects[ORACLE_ENUM_MAX_DEVICES];

static ULONG STDMETHODCALLTYPE enumerator_release(IMMDeviceEnumerator *self)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_enum_trace("release_enumerator");
	return 1;
}

static HRESULT STDMETHODCALLTYPE enumerator_enum(IMMDeviceEnumerator *self, EDataFlow flow, DWORD state,
						 IMMDeviceCollection **out)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(flow);
	UNUSED_PARAMETER(state);
	oracle_wasapi_enum_trace("enum_endpoints");
	if (!out)
		return E_POINTER;
	*out = NULL;
	if (enum_fails)
		return E_FAIL;
	*out = (IMMDeviceCollection *)&fake_collection;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE enumerator_default_endpoint(IMMDeviceEnumerator *self, EDataFlow flow, ERole role,
							     IMMDevice **out)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(flow);
	UNUSED_PARAMETER(role);
	oracle_wasapi_enum_trace("default_endpoint");
	if (!out)
		return E_POINTER;
	*out = NULL;
	if (default_endpoint_fails)
		return E_FAIL;
	*out = (IMMDevice *)&default_device_object;
	return S_OK;
}

static ULONG STDMETHODCALLTYPE collection_release(IMMDeviceCollection *self)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_enum_trace("release_collection");
	return 1;
}

static HRESULT STDMETHODCALLTYPE collection_get_count(IMMDeviceCollection *self, UINT *count)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_enum_trace("endpoint_count");
	if (!count)
		return E_POINTER;
	if (count_fails)
		return E_FAIL;
	*count = device_count;
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE collection_item(IMMDeviceCollection *self, UINT index, IMMDevice **device)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_enum_trace("item");
	if (!device)
		return E_POINTER;
	*device = NULL;
	if (index >= device_count)
		return E_INVALIDARG;
	if (item_fails[index])
		return E_FAIL;
	*device = (IMMDevice *)&device_objects[index];
	return S_OK;
}

static ULONG STDMETHODCALLTYPE device_release(IMMDevice *self)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_enum_trace("release_device");
	return 1;
}

/* The id CoTaskMemFree() gets back is a malloc'd copy, as the real
 * CoTaskMemAlloc() would be; the fake free is plain free(). */
static HRESULT STDMETHODCALLTYPE device_get_id(IMMDevice *self, LPWSTR *id)
{
	struct oracle_enum_device_object *device = (struct oracle_enum_device_object *)self;
	const WCHAR *text;
	size_t len;

	oracle_wasapi_enum_trace("device_id");
	if (!id)
		return E_POINTER;
	*id = NULL;
	if (device->is_default) {
		if (default_get_id_fails)
			return E_FAIL;
		text = default_endpoint_id;
	} else {
		if (get_id_fails[device->index])
			return E_FAIL;
		text = device_ids[device->index];
	}
	len = wcslen(text) + 1;
	*id = malloc(len * sizeof(WCHAR));
	if (!*id)
		return E_OUTOFMEMORY;
	memcpy(*id, text, len * sizeof(WCHAR));
	return S_OK;
}

static HRESULT STDMETHODCALLTYPE device_open_store(IMMDevice *self, DWORD access, IPropertyStore **out)
{
	struct oracle_enum_device_object *device = (struct oracle_enum_device_object *)self;

	UNUSED_PARAMETER(access);
	oracle_wasapi_enum_trace("open_property_store");
	if (!out)
		return E_POINTER;
	*out = NULL;
	if (device->is_default)
		return E_UNEXPECTED;
	if (open_store_fails[device->index])
		return E_FAIL;
	*out = (IPropertyStore *)&store_objects[device->index];
	return S_OK;
}

static ULONG STDMETHODCALLTYPE store_release(IPropertyStore *self)
{
	UNUSED_PARAMETER(self);
	oracle_wasapi_enum_trace("release_store");
	return 1;
}

static HRESULT STDMETHODCALLTYPE store_get_value(IPropertyStore *self, REFPROPERTYKEY key, PROPVARIANT *value)
{
	struct oracle_enum_store_object *store = (struct oracle_enum_store_object *)self;

	UNUSED_PARAMETER(key);
	oracle_wasapi_enum_trace("friendly_name");
	if (!value)
		return E_POINTER;
	if (get_value_fails[store->index])
		return E_FAIL;
	value->vt = VT_LPWSTR;
	value->pwszVal = device_names[store->index];
	return S_OK;
}

static void init_vtables(void)
{
	UINT i;

	enumerator_vtbl.Release = enumerator_release;
	enumerator_vtbl.EnumAudioEndpoints = enumerator_enum;
	enumerator_vtbl.GetDefaultAudioEndpoint = enumerator_default_endpoint;

	collection_vtbl.Release = collection_release;
	collection_vtbl.GetCount = collection_get_count;
	collection_vtbl.Item = collection_item;

	device_vtbl.Release = device_release;
	device_vtbl.OpenPropertyStore = device_open_store;
	device_vtbl.GetId = device_get_id;

	store_vtbl.Release = store_release;
	store_vtbl.GetValue = store_get_value;

	fake_enumerator.lpVtbl = &enumerator_vtbl;
	fake_collection.lpVtbl = &collection_vtbl;

	for (i = 0; i < (UINT)ORACLE_ENUM_MAX_DEVICES; i++) {
		device_objects[i].lpVtbl = &device_vtbl;
		device_objects[i].index = i;
		device_objects[i].is_default = false;
		store_objects[i].lpVtbl = &store_vtbl;
		store_objects[i].index = i;
	}

	default_device_object.lpVtbl = &device_vtbl;
	default_device_object.index = 0;
	default_device_object.is_default = true;
}

/* ---- the file's COM entry points and the propsys call --------------- */

HRESULT oracle_wasapi_enum_co_create_instance(REFCLSID clsid, LPUNKNOWN outer, DWORD clsctx, REFIID iid, void **out)
{
	UNUSED_PARAMETER(clsid);
	UNUSED_PARAMETER(outer);
	UNUSED_PARAMETER(clsctx);
	UNUSED_PARAMETER(iid);
	oracle_wasapi_enum_trace("create_enumerator");
	if (!out)
		return E_POINTER;
	*out = NULL;
	if (create_fails)
		return E_FAIL;
	init_vtables();
	*out = (IMMDeviceEnumerator *)&fake_enumerator;
	return S_OK;
}

void oracle_wasapi_enum_co_task_mem_free(void *mem)
{
	oracle_wasapi_enum_trace("free_id");
	free(mem);
}

/* The name's string is a static array here, not a CoTaskMemAlloc(), so
 * clearing the variant only empties it; the C's own bfree() of the variant
 * still runs in the adapter. */
HRESULT WINAPI oracle_wasapi_enum_prop_variant_clear(PROPVARIANT *pvar)
{
	oracle_wasapi_enum_trace("clear_name");
	if (pvar) {
		pvar->vt = VT_EMPTY;
		pvar->pwszVal = NULL;
	}
	return S_OK;
}

/* ---- the driver ----------------------------------------------------- */

static void trace_callback(const char *name, const char *id)
{
	char event[ORACLE_ENUM_EVENT_MAX];
	const char *parts[4];
	size_t len = 0;
	size_t i;

	parts[0] = "callback:";
	parts[1] = name;
	parts[2] = ":";
	parts[3] = id;
	for (i = 0; i < 4; i++) {
		size_t part_len = strlen(parts[i]);
		if (part_len > ORACLE_ENUM_EVENT_MAX - 1 - len)
			part_len = ORACLE_ENUM_EVENT_MAX - 1 - len;
		memcpy(event + len, parts[i], part_len);
		len += part_len;
	}
	event[len] = '\0';
	oracle_wasapi_enum_trace(event);
}

static bool enum_callback(void *data, const char *name, const char *id)
{
	UNUSED_PARAMETER(data);
	trace_callback(name, id);
	callback_count++;
	return callback_continue;
}

static void reset_host(void)
{
	UINT i;

	trace_len = 0;
	callback_count = 0;
	match_result = false;
	device_count = (UINT)ORACLE_ENUM_MAX_DEVICES;
	create_fails = false;
	enum_fails = false;
	count_fails = false;
	default_endpoint_fails = false;
	default_get_id_fails = false;
	callback_continue = true;
	for (i = 0; i < (UINT)ORACLE_ENUM_MAX_DEVICES; i++) {
		item_fails[i] = false;
		get_id_fails[i] = false;
		open_store_fails[i] = false;
		get_value_fails[i] = false;
	}
}

void oracle_wasapi_enum_run(int scenario)
{
	reset_host();

	switch (scenario) {
	case ORACLE_ENUM_TWO_DEVICES:
		oracle_wasapi_enum_devices(enum_callback, NULL);
		break;
	case ORACLE_ENUM_CALLBACK_STOPS:
		callback_continue = false;
		oracle_wasapi_enum_devices(enum_callback, NULL);
		break;
	case ORACLE_ENUM_CREATE_FAILS:
		create_fails = true;
		oracle_wasapi_enum_devices(enum_callback, NULL);
		break;
	case ORACLE_ENUM_ENDPOINTS_FAIL:
		enum_fails = true;
		oracle_wasapi_enum_devices(enum_callback, NULL);
		break;
	case ORACLE_ENUM_COUNT_FAILS:
		count_fails = true;
		oracle_wasapi_enum_devices(enum_callback, NULL);
		break;
	case ORACLE_ENUM_ITEM_FAILS:
		item_fails[0] = true;
		oracle_wasapi_enum_devices(enum_callback, NULL);
		break;
	case ORACLE_ENUM_GET_ID_FAILS:
		get_id_fails[0] = true;
		oracle_wasapi_enum_devices(enum_callback, NULL);
		break;
	case ORACLE_ENUM_OPEN_STORE_FAILS:
		open_store_fails[0] = true;
		oracle_wasapi_enum_devices(enum_callback, NULL);
		break;
	case ORACLE_ENUM_GET_VALUE_FAILS:
		get_value_fails[0] = true;
		oracle_wasapi_enum_devices(enum_callback, NULL);
		break;
	case ORACLE_ENUM_NO_DEVICES:
		device_count = 0;
		oracle_wasapi_enum_devices(enum_callback, NULL);
		break;
	case ORACLE_ENUM_MATCH_NULL_LEFT:
		match_result = oracle_wasapi_enum_devices_match(NULL, "id-0");
		break;
	case ORACLE_ENUM_MATCH_NULL_RIGHT:
		match_result = oracle_wasapi_enum_devices_match("id-0", NULL);
		break;
	case ORACLE_ENUM_MATCH_EQUAL:
		match_result = oracle_wasapi_enum_devices_match("id-0", "id-0");
		break;
	case ORACLE_ENUM_MATCH_DIFFERENT:
		match_result = oracle_wasapi_enum_devices_match("id-0", "id-1");
		break;
	case ORACLE_ENUM_MATCH_DEFAULT_LEFT:
		match_result = oracle_wasapi_enum_devices_match("default", "id-0");
		break;
	case ORACLE_ENUM_MATCH_DEFAULT_RIGHT:
		match_result = oracle_wasapi_enum_devices_match("id-0", "default");
		break;
	case ORACLE_ENUM_MATCH_DEFAULT_BOTH:
		match_result = oracle_wasapi_enum_devices_match("default", "default");
		break;
	case ORACLE_ENUM_MATCH_DEFAULT_MISMATCH:
		match_result = oracle_wasapi_enum_devices_match("default", "id-1");
		break;
	case ORACLE_ENUM_MATCH_DEFAULT_ENDPOINT_FAILS:
		default_endpoint_fails = true;
		match_result = oracle_wasapi_enum_devices_match("default", "");
		break;
	case ORACLE_ENUM_MATCH_DEFAULT_GET_ID_FAILS:
		default_get_id_fails = true;
		match_result = oracle_wasapi_enum_devices_match("default", "");
		break;
	case ORACLE_ENUM_MATCH_DEFAULT_CREATE_FAILS:
		create_fails = true;
		match_result = oracle_wasapi_enum_devices_match("default", "");
		break;
	case ORACLE_ENUM_AVAILABLE:
		match_result = oracle_wasapi_enum_available();
		break;
	default:
		break;
	}
}

int oracle_wasapi_enum_result(void)
{
	return match_result ? 1 : 0;
}

size_t oracle_wasapi_enum_callbacks(void)
{
	return callback_count;
}

/* ---- the file under test -------------------------------------------- */

/* The fakes above are defined first, so the file's calls resolve to them. */
#include "audio-monitoring/win32/wasapi-enum-devices.c.h"
#include "audio-monitoring/win32/wasapi-monitoring-available.c.h"
