/* Test-only oracle: the unmodified libobs/util/windows/device-enum.c.h
 * (#7145), the graphics device enumeration, over a fake DXGI factory and fake
 * adapters: CreateDXGIFactory1(), EnumAdapters1(), GetDesc() and Release()
 * land in one ordered trace, and the caller's callback records every adapter
 * it is offered.
 *
 * The driver runs one scenario from a clean host and leaves the trace and its
 * result behind for the parity test, which runs the same scenario through the
 * Rust core over an equivalent fake.
 *
 * The adapter's device_enum_* steps are defined by
 * oracle/device_enum_adapter_windows.c, which this file's reference calls;
 * the fakes those steps reach are here. Windows-only. */
#include "device_enum_host.h"

#include <stdio.h>
#include <string.h>

/* ---- the fake DXGI objects ------------------------------------------ */

#define ORACLE_DEVICE_ENUM_MAX_ADAPTERS 6

/* One fake adapter: the LUID its description carries and whether GetDesc()
 * succeeds. */
struct fake_adapter {
	DXGI_ADAPTER_DESC desc;
	bool described;
};

static struct fake_adapter adapters[ORACLE_DEVICE_ENUM_MAX_ADAPTERS];
static UINT adapter_count;
static bool factory_fails;
static bool factory_created;
static bool factory_released;
static IDXGIFactory1 factory_object;
static IDXGIAdapter1 adapter_objects[ORACLE_DEVICE_ENUM_MAX_ADAPTERS];

/* The scenario's stop index: the callback refuses that adapter. */
static uint32_t stop_index;

static int adapter_index(IDXGIAdapter1 *self)
{
	for (UINT i = 0; i < adapter_count; i++) {
		if (self == &adapter_objects[i])
			return (int)i;
	}
	return -1;
}

static HRESULT STDMETHODCALLTYPE fake_adapter_get_desc(IDXGIAdapter1 *self, DXGI_ADAPTER_DESC *desc)
{
	int index = adapter_index(self);
	char event[64];

	if (index < 0)
		return E_FAIL;
	snprintf(event, sizeof(event), "desc:%d:%s", index, adapters[index].described ? "ok" : "failed");
	oracle_device_enum_trace(event);
	if (!adapters[index].described)
		return E_FAIL;
	*desc = adapters[index].desc;
	return S_OK;
}

static ULONG STDMETHODCALLTYPE fake_adapter_release(IDXGIAdapter1 *self)
{
	char event[64];

	snprintf(event, sizeof(event), "release-adapter:%d", adapter_index(self));
	oracle_device_enum_trace(event);
	return 1;
}

static HRESULT STDMETHODCALLTYPE fake_factory_enum(IDXGIFactory1 *self, UINT index, IDXGIAdapter1 **adapter)
{
	char event[64];

	(void)self;
	snprintf(event, sizeof(event), "enum:%u:%s", index, index < adapter_count ? "ok" : "end");
	oracle_device_enum_trace(event);
	if (index >= adapter_count) {
		*adapter = NULL;
		return E_FAIL;
	}
	*adapter = &adapter_objects[index];
	return S_OK;
}

static ULONG STDMETHODCALLTYPE fake_factory_release(IDXGIFactory1 *self)
{
	(void)self;
	oracle_device_enum_trace("release-factory");
	factory_released = true;
	return 1;
}

/* Only the slots the reference calls are set; the rest stay NULL, so a call
 * the reference does not make would crash rather than pass silently. */
static struct IDXGIFactory1Vtbl factory_vtbl = {
	.Release = fake_factory_release,
	.EnumAdapters1 = fake_factory_enum,
};

static struct IDXGIAdapter1Vtbl adapter_vtbl = {
	.Release = fake_adapter_release,
	.GetDesc = fake_adapter_get_desc,
};

const IID oracle_device_enum_iid_factory = {0x770aae78,
					    0xf61f,
					    0x4dba,
					    {0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x18}};

HRESULT WINAPI oracle_device_enum_create_dxgi_factory(REFIID riid, void **out)
{
	(void)riid;
	oracle_device_enum_trace(factory_fails ? "factory:failed" : "factory:ok");
	if (factory_fails) {
		*out = NULL;
		return E_FAIL;
	}
	factory_object.lpVtbl = &factory_vtbl;
	factory_created = true;
	*out = &factory_object;
	return S_OK;
}

/* ---- the callback --------------------------------------------------- */

bool oracle_device_enum_record_callback(void *param, uint32_t index, uint64_t luid)
{
	char event[64];

	(void)param;
	snprintf(event, sizeof(event), "offer:%lu:%llu", (unsigned long)index, (unsigned long long)luid);
	oracle_device_enum_trace(event);
	return index != stop_index;
}

/* ---- the trace ------------------------------------------------------ */

#define ORACLE_DEVICE_ENUM_TRACE_MAX 256
#define ORACLE_DEVICE_ENUM_EVENT_MAX 64

static char trace_events[ORACLE_DEVICE_ENUM_TRACE_MAX][ORACLE_DEVICE_ENUM_EVENT_MAX];
static size_t trace_len;

void oracle_device_enum_trace(const char *event)
{
	size_t len;

	if (trace_len >= ORACLE_DEVICE_ENUM_TRACE_MAX)
		return;
	len = strlen(event);
	if (len >= ORACLE_DEVICE_ENUM_EVENT_MAX)
		len = ORACLE_DEVICE_ENUM_EVENT_MAX - 1;
	memcpy(trace_events[trace_len], event, len);
	trace_events[trace_len][len] = '\0';
	trace_len++;
}

size_t oracle_device_enum_trace_len(void)
{
	return trace_len;
}

const char *oracle_device_enum_trace_at(size_t index)
{
	return index < trace_len ? trace_events[index] : "";
}

/* ---- the driver ----------------------------------------------------- */

static void reset_host(void)
{
	memset(adapters, 0, sizeof(adapters));
	memset(adapter_objects, 0, sizeof(adapter_objects));
	adapter_count = 0;
	factory_fails = false;
	factory_created = false;
	factory_released = false;
	stop_index = UINT32_MAX;
	trace_len = 0;
}

/* Adds one adapter, described unless `described` is false. Its LUID is
 * derived from its index, so every scenario's offered values differ. */
static void add_adapter(bool described)
{
	UINT index = adapter_count;

	adapter_objects[index].lpVtbl = &adapter_vtbl;
	adapters[index].described = described;
	adapters[index].desc.AdapterLuid.LowPart = 0x1000u + index;
	adapters[index].desc.AdapterLuid.HighPart = (LONG)(0x2000 + index);
	adapter_count++;
}

void oracle_device_enum_arm(int scenario)
{
	reset_host();

	switch (scenario) {
	case ORACLE_DEVICE_ENUM_FACTORY_FAILS:
		factory_fails = true;
		break;
	case ORACLE_DEVICE_ENUM_NO_ADAPTERS:
		break;
	case ORACLE_DEVICE_ENUM_ONE_ADAPTER:
		add_adapter(true);
		break;
	case ORACLE_DEVICE_ENUM_STOPS_AT_SECOND:
		add_adapter(true);
		add_adapter(true);
		add_adapter(true);
		stop_index = 1;
		break;
	case ORACLE_DEVICE_ENUM_SKIPS_FAILED_DESC:
		add_adapter(false);
		add_adapter(true);
		break;
	case ORACLE_DEVICE_ENUM_SKIPS_THEN_STOPS:
		add_adapter(true);
		add_adapter(false);
		add_adapter(true);
		add_adapter(true);
		stop_index = 3;
		break;
	case ORACLE_DEVICE_ENUM_EVERY_ADAPTER:
		add_adapter(true);
		add_adapter(true);
		add_adapter(true);
		break;
	case ORACLE_DEVICE_ENUM_ALL_DESCS_FAIL:
		add_adapter(false);
		add_adapter(false);
		break;
	default:
		break;
	}
}

void oracle_device_enum_original(void)
{
	oracle_device_enum_reference(oracle_device_enum_record_callback, NULL);
}

void oracle_device_enum_run(int scenario)
{
	oracle_device_enum_arm(scenario);
	oracle_device_enum_original();
}

int oracle_device_enum_result(void)
{
	return factory_created ? 1 : 0;
}

int oracle_device_enum_factory_released(void)
{
	return factory_released ? 1 : 0;
}

/* The reference file itself, over the fake DXGI calls. */
#include "libobs/util/windows/device-enum.c.h"
