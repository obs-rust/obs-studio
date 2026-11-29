#include "frontend/build/frontend-utility-source-profiler-vendor.pch.h"

/* RED stubs (#5947) */
const char *source_profiler_vendor_start_args(obs_data_t *request, bool *gpu, uint32_t *seconds)
{
	UNUSED_PARAMETER(request);
	*gpu = false;
	*seconds = 0;
	return NULL;
}

bool source_profiler_vendor_handle(const char *request_type, obs_data_t *request, obs_data_t *response)
{
	UNUSED_PARAMETER(request_type);
	UNUSED_PARAMETER(request);
	UNUSED_PARAMETER(response);
	return false;
}

bool source_profiler_vendor_register(void)
{
	return false;
}

void source_profiler_vendor_unregister(void) {}
