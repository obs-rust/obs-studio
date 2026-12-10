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
}
