/* Precompiled header (BUILD.md) for the two libobs unity groups of the
 * graphics device enumeration (#7145): libobs.ported-device-enum. C, the C
 * reference, and libobs.rust-device-enum. C, the adapter the hybrid keeps.
 * Every implementation file in either group includes this header and nothing
 * else: the includes and macro setup below are theirs, in group and file
 * order. */

#pragma once

/* util/windows/device-enum.c */
#include "util/windows/device-enum.h"
#include "util/windows/device-enum-adapter.h"

#include <dxgi.h>
