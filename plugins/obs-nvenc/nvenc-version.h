#pragma once

#include <stdbool.h>
#include <stdint.h>

/* Picks the NVENC API version to speak, for the plugin and obs-nvenc-test
 * (#4853). Kept free of ffnvcodec and libobs headers so cmocka tests can
 * build it alone. */

/* A version as NvEncodeAPIGetMaxSupportedVersion reports it. */
#define NVENC_VER(major, minor) (((uint32_t)(major) << 4) | (uint32_t)(minor))

/* The version to use with a driver that supports up to `driver`, for a build
 * on `compiled` headers whose structs `oldest` also accepts. 0 when the driver
 * is too old. */
static inline uint32_t nvenc_negotiate_version(uint32_t compiled, uint32_t oldest, uint32_t driver)
{
	if (driver >= compiled)
		return compiled;
	return driver >= oldest ? driver : 0;
}

/* The same version as NVENCAPI_VERSION encodes it. */
static inline uint32_t nvenc_api_version(uint32_t version)
{
	return (version >> 4) | ((version & 0xFU) << 24);
}

/* Whether fields and values added in SDK 13.0 may be used. Older versions
 * require those fields to be zero. */
static inline bool nvenc_version_has_13_0(uint32_t version)
{
	return version >= NVENC_VER(13, 0);
}
