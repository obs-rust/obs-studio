#pragma once

#include <obs.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The obs-websocket vendor of the source profiler runs (#5947): clients call
 * CallVendorRequest with vendorName "obs-studio-rust" and one of the request
 * types below; the frontend maps them to the global procs of #5939
 * (docs/source-profiler.md). Free of Qt so a C test can build it alone. */

#define SOURCE_PROFILER_VENDOR_NAME "obs-studio-rust"
#define SOURCE_PROFILER_VENDOR_START "StartSourceProfilerRun"
#define SOURCE_PROFILER_VENDOR_STOP "StopSourceProfilerRun"
#define SOURCE_PROFILER_VENDOR_STATUS "GetSourceProfilerRunStatus"
#define SOURCE_PROFILER_VENDOR_RESULTS "GetSourceProfilerRunResults"
/* The vendor event at the end of a timed run, with the status */
#define SOURCE_PROFILER_VENDOR_FINISHED "SourceProfilerRunFinished"

/* Reads StartSourceProfilerRun's request data: gpu (bool, default false) and
 * seconds (integer from 0 to UINT32_MAX, default 0). Returns NULL, or the
 * reason the data is invalid. */
const char *source_profiler_vendor_start_args(obs_data_t *request, bool *gpu, uint32_t *seconds);

/* Answers one vendor request into response. Returns false for a request type
 * that is not one of the four. */
bool source_profiler_vendor_handle(const char *request_type, obs_data_t *request, obs_data_t *response);

/* Registers the vendor and its requests when obs-websocket is loaded, and
 * connects the run-finished signal to the vendor event. Returns false without
 * obs-websocket. */
bool source_profiler_vendor_register(void);

/* Disconnects the signal; before obs-websocket unloads. */
void source_profiler_vendor_unregister(void);

#ifdef __cplusplus
}
#endif
