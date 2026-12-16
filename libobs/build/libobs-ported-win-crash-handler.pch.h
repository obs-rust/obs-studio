/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.ported-win-crash-handler. C, the C reference of the crash handler
 * body. The hybrid group libobs.rust-win-crash-handler includes this header
 * with the adapter's calls external. The crash handler is built with
 * OBS_VERSION defined on the command line, so it must not see obsversion.h
 * (through obs-internal.h) the way libobs-windows.pch.h's files do.
 * Its implementation file includes this header and nothing else. */

#pragma once

#include <windows.h>
#include <time.h>
#include <dbghelp.h>
#include <shellapi.h>
#include <tlhelp32.h>
#include <inttypes.h>

#include "obs-config.h"
#include "util/dstr.h"
#include "util/platform.h"
#include "util/windows/win-version.h"

/* obs-win-crash-handler.c calls the crash report rules (obs-win-crash-report.c)
 * and the report's text (obs-win-crash-handler-text.c). */
#include "libobs/obs-win-crash-report.h"
#include "libobs/obs-win-crash-handler-text.h"

/* and the crash handler's own rules (obs-win-crash-handler-rules.c). */
#include "libobs/obs-win-crash-handler-rules.h"

/* and the private Windows adapter (obs-win-crash-handler-adapter.h), which
 * owns exception_handler_data and every Win32/DbgHelp/toolhelp call. */
#include "libobs/obs-win-crash-handler-adapter.h"
