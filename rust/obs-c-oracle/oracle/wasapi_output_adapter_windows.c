/* Test-only oracle: the hybrid adapter, in its own translation unit, so the
 * shims in rust/obs-audio-monitoring/src/ffi/wasapi_monitor.rs link against
 * the real C adapter while the oracle's copy of the unit runs unchanged next
 * to it. wasapi_output_host.h renames the libobs and COM calls to the
 * oracle's fakes, so this file needs none of its own; the adapter's own
 * wasapi_monitor_* names stay as they are. Windows-only. */

/* wasapi_output_windows.c defines the same four GUIDs from the inline copy
 * of this code. MSVC folds DECLSPEC_SELECTANY duplicates; GCC drops the
 * attribute from an initialized extern, so the windows-gnu link of the test
 * binaries would see two strong definitions of each. Give this unit's copies
 * names of their own: IsEqualIID() compares the values, not the addresses. */
#define CLSID_MMDeviceEnumerator oracle_adapter_CLSID_MMDeviceEnumerator
#define IID_IMMDeviceEnumerator oracle_adapter_IID_IMMDeviceEnumerator
#define IID_IAudioClient oracle_adapter_IID_IAudioClient
#define IID_IAudioRenderClient oracle_adapter_IID_IAudioRenderClient

#include "wasapi_output_host.h"
/* The adapter's two inline frees record steps like the reference units': the
 * playback half's stale cut empties the queue, and the lifecycle steps free
 * the queue and the scratch buffer. */
#undef da_free
#define deque_free(dq) oracle_wasapi_deque_free(dq)
#define da_free(d) oracle_wasapi_free_buffer(&(d).da)
#include "audio-monitoring/win32/wasapi-output-adapter.c.h"
