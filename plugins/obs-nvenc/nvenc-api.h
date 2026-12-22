#pragma once

/* The NVENC API at the version the driver supports, for the plugin and
 * obs-nvenc-test (#4853). Include this instead of nvEncodeAPI.h. */

#include <ffnvcodec/nvEncodeAPI.h>
#include "plugins/obs-nvenc/nvenc-version.h"

#define NVCODEC_CONFIGURED_VERSION NVENC_VER(NVENCAPI_MAJOR_VERSION, NVENCAPI_MINOR_VERSION)

/* SDK 13 filled in reserved fields of SDK 12.2 and kept every struct version
 * and size, so a build on it can also speak 12.2 (driver 551.76 on Windows,
 * 550.54.14 on Linux). Check a new major version before adding it here. */
#if NVENCAPI_MAJOR_VERSION == 13
#define NVENC_OLDEST_VERSION NVENC_VER(12, 2)

#ifdef __cplusplus
#define NVENC_ASSERT static_assert
#else
#define NVENC_ASSERT _Static_assert
#endif

#define NVENC_ASSERT_STRUCT(name, revision, size)                                                                    \
	NVENC_ASSERT(((name##_VER >> 16) & 0xFFU) == (revision) && (sizeof(void *) != 8 || sizeof(name) == (size)), \
		     #name " differs from SDK 12.2")

NVENC_ASSERT_STRUCT(NV_ENC_CAPS_PARAM, 1, 256);
NVENC_ASSERT_STRUCT(NV_ENC_CONFIG, 9, 3584);
NVENC_ASSERT_STRUCT(NV_ENC_CREATE_BITSTREAM_BUFFER, 1, 776);
NVENC_ASSERT_STRUCT(NV_ENC_INITIALIZE_PARAMS, 7, 1800);
NVENC_ASSERT_STRUCT(NV_ENC_LOCK_BITSTREAM, 2, 1544);
NVENC_ASSERT_STRUCT(NV_ENC_MAP_INPUT_RESOURCE, 4, 1544);
NVENC_ASSERT_STRUCT(NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS, 1, 1552);
NVENC_ASSERT_STRUCT(NV_ENC_PIC_PARAMS, 7, 3360);
NVENC_ASSERT_STRUCT(NV_ENC_PRESET_CONFIG, 5, 5128);
NVENC_ASSERT_STRUCT(NV_ENC_RECONFIGURE_PARAMS, 2, 1816);
NVENC_ASSERT_STRUCT(NV_ENC_REGISTER_RESOURCE, 5, 1536);
NVENC_ASSERT_STRUCT(NV_ENC_SEQUENCE_PARAM_PAYLOAD, 1, 1544);
NVENC_ASSERT_STRUCT(NV_ENCODE_API_FUNCTION_LIST, 2, 2552);

#undef NVENC_ASSERT_STRUCT
#undef NVENC_ASSERT
#else
#define NVENC_OLDEST_VERSION NVCODEC_CONFIGURED_VERSION
#endif

/* The negotiated version, 0 until it is known. Set it before the first use of
 * an NV_ENC_*_VER macro: they all expand NVENCAPI_VERSION where they are used,
 * so they carry this version instead of the headers' one. */
extern uint32_t nvenc_version;

#undef NVENCAPI_VERSION
#define NVENCAPI_VERSION nvenc_api_version(nvenc_version)
