/* Precompiled header (BUILD.md) for the two libobs unity groups of the Windows
 * core module loader (#7073): libobs.ported-core-module-loader-win. C, the C
 * reference, and libobs.rust-core-module-loader-win. C, the adapter the hybrid
 * keeps. Every implementation file in either group includes this header and
 * nothing else: the includes below are theirs, in group and file order. */

#pragma once

#include "obs-core-modules.h"

#include <obs-internal.h>
#include <obs.h>
#include <util/dstr.h>
#include <util/platform.h>

#include "obs-core-modules-loader-win-adapter.h"
