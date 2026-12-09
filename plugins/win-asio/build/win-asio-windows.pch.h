/* Precompiled header (BUILD.md) for the win-asio unity group win-asio.windows. C.
 * Every implementation file in this group includes this header and nothing else. */

#pragma once

#include <windows.h>

#include <guiddef.h>
#include <limits.h>
#include <objbase.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strsafe.h>

#include <media-io/audio-io.h>
#include <media-io/audio-resampler.h>
#include <obs-frontend-api.h>
#include <obs-module.h>
#include <util/darray.h>
#include <util/dstr.h>
#include <util/platform.h>
#include <util/threading.h>

#include "plugins/win-asio/asio-callbacks.h"
#include "plugins/win-asio/asio-common.h"
#include "plugins/win-asio/asio-compat.h"
#include "plugins/win-asio/asio-device-list.h"
#include "plugins/win-asio/asio-device.h"
#include "plugins/win-asio/asio-format.h"
#include "plugins/win-asio/iasiodrv.h"
#include "plugins/win-asio/obs-asio-rust.h"
#include "plugins/win-asio/win-asio.h"
