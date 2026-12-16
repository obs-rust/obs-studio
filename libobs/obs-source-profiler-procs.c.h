#include "libobs/build/libobs.pch.h"

/*
 * The source profiler's run procs on the global proc handler (#5939),
 * byte for byte out of obs.c.h (#6460): the calldata seam in front of the
 * routines that are already Rust (source_profiler_run_start / _stop /
 * _status_json / _results_json), and their registration from
 * obs_init_handlers(). The obs-core crate owns the seam; this file is the
 * C reference and the Tier 3 oracle input.
 */

static void proc_source_profiler_run_start(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	const bool gpu = calldata_bool(cd, "gpu");
	const long long seconds = calldata_int(cd, "seconds");
	const uint32_t s = seconds < 0 ? 0 : seconds > UINT32_MAX ? UINT32_MAX : (uint32_t)seconds;
	calldata_set_bool(cd, "started", source_profiler_run_start(gpu, s));
}

static void proc_source_profiler_run_stop(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(cd);
	source_profiler_run_stop();
}

static void proc_source_profiler_run_status(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	char *json = source_profiler_run_status_json();
	calldata_set_string(cd, "json", json);
	bfree(json);
}

static void proc_source_profiler_run_results(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	char *json = source_profiler_run_results_json();
	calldata_set_string(cd, "json", json);
	bfree(json);
}

static void proc_source_profiler_live_gpu_acquire(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	calldata_set_int(cd, "consumers", (long long)source_profiler_live_gpu_acquire());
}

static void proc_source_profiler_live_gpu_release(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	calldata_set_int(cd, "consumers", (long long)source_profiler_live_gpu_release());
}

static void proc_source_profiler_live_gpu_tree(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	char *json = source_profiler_live_gpu_tree_json();
	calldata_set_string(cd, "json", json);
	bfree(json);
}

static void proc_gpu_offload_get_api(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	calldata_set_ptr(cd, "api", NULL);
}

void add_source_profiler_procs(proc_handler_t *procs);
void add_source_profiler_procs(proc_handler_t *procs)
{
	proc_handler_add(procs, "void source_profiler_run_start(in bool gpu, in int seconds, out bool started)",
			 proc_source_profiler_run_start, NULL);
	proc_handler_add(procs, "void source_profiler_run_stop()", proc_source_profiler_run_stop, NULL);
	proc_handler_add(procs, "void source_profiler_run_status(out string json)", proc_source_profiler_run_status,
			 NULL);
	proc_handler_add(procs, "void source_profiler_run_results(out string json)", proc_source_profiler_run_results,
			 NULL);
	proc_handler_add(procs, "void source_profiler_live_gpu_acquire(out int consumers)",
			 proc_source_profiler_live_gpu_acquire, NULL);
	proc_handler_add(procs, "void source_profiler_live_gpu_release(out int consumers)",
			 proc_source_profiler_live_gpu_release, NULL);
	proc_handler_add(procs, "void source_profiler_live_gpu_tree(out string json)",
			 proc_source_profiler_live_gpu_tree, NULL);
	proc_handler_add(procs, "void gpu_offload_get_api(out ptr api)", proc_gpu_offload_get_api, NULL);
}
