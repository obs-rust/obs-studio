/* Precompiled header (BUILD.md) for the libobs unity groups libobs.windows. C.
 * Every implementation file in them includes this header and nothing else: the includes and macro setup below are
 * theirs, in group and file order. */

#pragma once

/* obs-core-modules-loader-win.c */
#include "obs-core-modules.h"

#include <obs-internal.h>
#include <obs.h>
#include <util/dstr.h>
#include <util/platform.h>

/* obs-windows.c */
#include "util/windows/win-registry.h"
#include "util/windows/win-version.h"
#include "util/dstr.h"
#include "obs.h"
#include "obs-host/com.h"
#include "obs-host/display-clear-workaround.h"
#include "obs-host/graphics-thread-hooks.h"
#include "obs-host/module-symbols.h"
#include "obs-host/shared-texture.h"
#include "obs-windows-keys.h"
#include "obs-windows-symbol-paths.h"
#include "obs-windows-system-info.h"

#include <windows.h>
#include <wscapi.h>
#include <iwscapi.h>

/* util/windows/device-enum.c */
#include "util/windows/device-enum.h"

#include <dxgi.h>
