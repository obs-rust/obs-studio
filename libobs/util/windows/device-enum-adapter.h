#pragma once

#include <stdint.h>

/* The DXGI calls behind the three steps (#7145). This is the platform-named
 * half, so the shared group PCH does not name a Windows header. */
#include <dxgi.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The C half of the graphics device enumeration (#7145). Creating the DXGI
 * factory, finding the adapter at an index and reading its description are
 * three steps here, so the reference file and the safe core in
 * rust/obs-util/src/device_enum.rs ask for the same work in the same order.
 * The steps are not static because the Rust half of the unit links against
 * them; they carry no EXPORT and stay inside libobs. */

/* What device_enum_adapter_at() found at one index. */
enum device_enum_adapter {
	/* EnumAdapters1() found no adapter: the walk is over. */
	DEVICE_ENUM_ADAPTER_NONE,
	/* The adapter exists but its description could not be read: skip it. */
	DEVICE_ENUM_ADAPTER_UNDESCRIBED,
	/* The description was read and its LUID written. */
	DEVICE_ENUM_ADAPTER_DESCRIBED,
};

/* CreateDXGIFactory1(): the factory, or NULL when it failed. */
void *device_enum_factory_create(void);

/* EnumAdapters1(factory, index), then GetDesc() and Release() on the
 * adapter. Writes the adapter's LUID to *luid when it returns
 * DEVICE_ENUM_ADAPTER_DESCRIBED. */
enum device_enum_adapter device_enum_adapter_at(void *factory, uint32_t index, uint64_t *luid);

/* The factory's Release(). */
void device_enum_factory_release(void *factory);

#ifdef __cplusplus
}
#endif
