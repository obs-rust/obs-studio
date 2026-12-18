#include "libobs/build/libobs-ported-device-enum.pch.h"

/* The C half of the graphics device enumeration (#7145): the DXGI calls of
 * util/windows/device-enum.c.h, kept in C because they are COM calls with
 * vtable layouts Rust must not mirror. The safe core in
 * rust/obs-util/src/device_enum.rs decides which one runs, in what order, and
 * whether an adapter's LUID is offered to the caller. */

void *device_enum_factory_create(void)
{
	IDXGIFactory1 *factory;

	if (FAILED(CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&factory)))
		return NULL;

	return factory;
}

enum device_enum_adapter device_enum_adapter_at(void *factory_ptr, uint32_t index, uint64_t *luid)
{
	IDXGIFactory1 *factory = factory_ptr;
	IDXGIAdapter1 *adapter;
	DXGI_ADAPTER_DESC desc;

	if (factory->lpVtbl->EnumAdapters1(factory, index, &adapter) != S_OK)
		return DEVICE_ENUM_ADAPTER_NONE;

	if (FAILED(adapter->lpVtbl->GetDesc(adapter, &desc))) {
		adapter->lpVtbl->Release(adapter);
		return DEVICE_ENUM_ADAPTER_UNDESCRIBED;
	}

	adapter->lpVtbl->Release(adapter);
	*luid = *(uint64_t *)&desc.AdapterLuid;
	return DEVICE_ENUM_ADAPTER_DESCRIBED;
}

void device_enum_factory_release(void *factory_ptr)
{
	IDXGIFactory1 *factory = factory_ptr;

	factory->lpVtbl->Release(factory);
}
