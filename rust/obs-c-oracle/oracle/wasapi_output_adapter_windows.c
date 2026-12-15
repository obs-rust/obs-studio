/* Test-only oracle: the hybrid adapter, in its own translation unit, so the
 * shims in rust/obs-audio-monitoring/src/ffi/wasapi_monitor.rs link against
 * the real C adapter while the oracle's copy of the unit runs unchanged next
 * to it. wasapi_output_host.h renames the libobs and COM calls to the
 * oracle's fakes, so this file needs none of its own; the adapter's own
 * wasapi_monitor_* names stay as they are. Windows-only. */

#include "wasapi_output_host.h"
#include "audio-monitoring/win32/wasapi-output-adapter.c.h"
