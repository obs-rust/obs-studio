#include "libobs/build/libobs-ported-device-enum.pch.h"

/* The graphics device enumeration (#7145): creating the DXGI factory,
 * reading each adapter's description and offering its index and LUID to the
 * caller are device_enum_* steps of util/windows/device-enum-adapter.c.h, so
 * the safe core in rust/obs-util/src/device_enum.rs can ask for the same
 * work in the same order. */

void enum_graphics_device_luids(device_luid_cb device_luid, void *param)
{
	void *factory = device_enum_factory_create();

	if (!factory)
		return;

	for (uint32_t i = 0;; i++) {
		uint64_t luid = 0;
		enum device_enum_adapter adapter = device_enum_adapter_at(factory, i, &luid);

		if (adapter == DEVICE_ENUM_ADAPTER_NONE)
			break;

		if (adapter == DEVICE_ENUM_ADAPTER_DESCRIBED && !device_luid(param, i, luid))
			break;
	}

	device_enum_factory_release(factory);
}
