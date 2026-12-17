/* Precompiled header (BUILD.md) for the two libobs unity groups of the Windows
 * WASAPI monitor device enumeration (#7051): libobs.ported-wasapi-enum-devices.
 * C, the C reference, and libobs.rust-wasapi-enum-devices. C, the adapter the
 * hybrid keeps. Every implementation file in either group includes this header
 * and nothing else: the includes and macro setup below are theirs, in group
 * and file order. */

#pragma once

#include "obs-internal.h"

#include "audio-monitoring/win32/wasapi-output.h"
#include "audio-monitoring/win32/wasapi-enum-devices-adapter.h"

/* The adapter defines the key itself on MinGW. */
#ifndef __MINGW32__
#include <functiondiscoverykeys_devpkey.h>
#endif
