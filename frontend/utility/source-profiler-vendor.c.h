#include "frontend/build/frontend-utility-source-profiler-vendor.pch.h"

static obs_websocket_vendor profiler_vendor;

/* A proc of the global handler that returns JSON, as response data. */
static void json_proc(const char *proc, obs_data_t *out, const char *key)
{
	calldata_t cd = {0};
	const char *json = NULL;
	obs_data_t *value = NULL;
	if (proc_handler_call(obs_get_proc_handler(), proc, &cd) && calldata_get_string(&cd, "json", &json) && json) {
		value = obs_data_create_from_json(json);
	}
	if (value) {
		if (key) {
			obs_data_set_obj(out, key, value);
		} else {
			obs_data_apply(out, value);
		}
		obs_data_release(value);
	} else {
		obs_data_set_string(out, "error", "libobs has no source profiler run procs");
	}
	calldata_free(&cd);
}

const char *source_profiler_vendor_start_args(obs_data_t *request, bool *gpu, uint32_t *seconds)
{
	*gpu = false;
	*seconds = 0;
	if (!request) {
		return NULL;
	}

	obs_data_item_t *item = obs_data_item_byname(request, "gpu");
	if (item) {
		const bool ok = obs_data_item_gettype(item) == OBS_DATA_BOOLEAN;
		if (ok) {
			*gpu = obs_data_item_get_bool(item);
		}
		obs_data_item_release(&item);
		if (!ok) {
			return "gpu must be a boolean";
		}
	}

	item = obs_data_item_byname(request, "seconds");
	if (item) {
		const bool number = obs_data_item_gettype(item) == OBS_DATA_NUMBER &&
				    obs_data_item_numtype(item) == OBS_DATA_NUM_INT;
		const long long value = number ? obs_data_item_get_int(item) : -1;
		obs_data_item_release(&item);
		if (!number) {
			return "seconds must be an integer";
		}
		if (value < 0 || (unsigned long long)value > UINT32_MAX) {
			return "seconds must be from 0 to 4294967295";
		}
		*seconds = (uint32_t)value;
	}
	return NULL;
}

static void handle_start(obs_data_t *request, obs_data_t *response)
{
	bool gpu = false;
	uint32_t seconds = 0;
	const char *error = source_profiler_vendor_start_args(request, &gpu, &seconds);
	bool started = false;
	if (!error) {
		calldata_t cd = {0};
		calldata_set_bool(&cd, "gpu", gpu);
		calldata_set_int(&cd, "seconds", (long long)seconds);
		if (!proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd)) {
			error = "libobs has no source profiler run procs";
		} else if (!(started = calldata_bool(&cd, "started"))) {
			error = "a timed run needs a frame rate: video is not initialized";
		}
		calldata_free(&cd);
	}
	obs_data_set_bool(response, "started", started);
	if (error) {
		obs_data_set_string(response, "error", error);
	}
	json_proc("source_profiler_run_status", response, "status");
}

/* The virtual camera output is created by BasicOutputHandler under this
 * name. Hold its reference across the proc query; never start a device.
 * Missing or unsupported state is distinct from a stopped microphone. */
static void handle_virtualcam_audio_status(obs_data_t *response)
{
	obs_output_t *output = obs_get_output_by_name("virtualcam_output");
	const char *id = output ? obs_output_get_id(output) : NULL;
	const bool configured = id && strcmp(id, "virtualcam_output") == 0;
	obs_data_set_bool(response, "configured", configured);
	obs_data_set_bool(response, "videoActive", configured && obs_output_active(output));
	obs_data_set_bool(response, "audioStatusSupported", false);
	if (configured) {
		calldata_t cd = {0};
		bool active;
		const char *backend = NULL;
		proc_handler_t *handler = obs_output_get_proc_handler(output);
		if (handler && proc_handler_call(handler, "virtualcam_audio", &cd) &&
		    calldata_get_bool(&cd, "active", &active)) {
			obs_data_set_bool(response, "audioStatusSupported", true);
			obs_data_set_bool(response, "audioActive", active);
			if (calldata_get_string(&cd, "backend", &backend) && backend && *backend) {
				obs_data_set_string(response, "audioBackend", backend);
			}
		}
		calldata_free(&cd);
	}
	obs_output_release(output);
}

bool source_profiler_vendor_handle(const char *request_type, obs_data_t *request, obs_data_t *response)
{
	if (!request_type || !response) {
		return false;
	}
	if (strcmp(request_type, SOURCE_PROFILER_VENDOR_START) == 0) {
		handle_start(request, response);
	} else if (strcmp(request_type, SOURCE_PROFILER_VENDOR_STOP) == 0) {
		calldata_t cd = {0};
		proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &cd);
		calldata_free(&cd);
		json_proc("source_profiler_run_status", response, "status");
	} else if (strcmp(request_type, SOURCE_PROFILER_VENDOR_STATUS) == 0) {
		json_proc("source_profiler_run_status", response, NULL);
	} else if (strcmp(request_type, "GetVirtualCamAudioStatus") == 0) {
		handle_virtualcam_audio_status(response);
	} else if (strcmp(request_type, SOURCE_PROFILER_VENDOR_RESULTS) == 0) {
		json_proc("source_profiler_run_results", response, NULL);
	} else {
		return false;
	}
	return true;
}

static const char *const vendor_requests[] = {
	SOURCE_PROFILER_VENDOR_START,   SOURCE_PROFILER_VENDOR_STOP, SOURCE_PROFILER_VENDOR_STATUS,
	SOURCE_PROFILER_VENDOR_RESULTS, "GetVirtualCamAudioStatus",
};
#define VENDOR_REQUEST_COUNT (sizeof(vendor_requests) / sizeof(vendor_requests[0]))

/* param is the request's index in vendor_requests */
static void on_request(obs_data_t *request, obs_data_t *response, void *param)
{
	const uintptr_t idx = (uintptr_t)param;
	if (idx < VENDOR_REQUEST_COUNT) {
		source_profiler_vendor_handle(vendor_requests[idx], request, response);
	}
}

/* The graphics thread emits the signal; obs-websocket queues the event. */
static void on_run_finished(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(cd);
	if (!profiler_vendor) {
		return;
	}
	obs_data_t *status = obs_data_create();
	json_proc("source_profiler_run_status", status, NULL);
	obs_websocket_vendor_emit_event(profiler_vendor, SOURCE_PROFILER_VENDOR_FINISHED, status);
	obs_data_release(status);
}

bool source_profiler_vendor_register(void)
{
	if (profiler_vendor) {
		return true;
	}
	profiler_vendor = obs_websocket_register_vendor(SOURCE_PROFILER_VENDOR_NAME);
	if (!profiler_vendor) {
		return false;
	}
	for (uintptr_t i = 0; i < VENDOR_REQUEST_COUNT; i++) {
		obs_websocket_vendor_register_request(profiler_vendor, vendor_requests[i], on_request, (void *)i);
	}
	signal_handler_connect(obs_get_signal_handler(), "source_profiler_run_finished", on_run_finished, NULL);
	blog(LOG_INFO, "obs-websocket vendor '%s': source profiler runs", SOURCE_PROFILER_VENDOR_NAME);
	return true;
}

void source_profiler_vendor_unregister(void)
{
	if (!profiler_vendor) {
		return;
	}
	signal_handler_disconnect(obs_get_signal_handler(), "source_profiler_run_finished", on_run_finished, NULL);
	profiler_vendor = NULL;
}

#undef VENDOR_REQUEST_COUNT
