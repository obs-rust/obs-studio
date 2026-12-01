/* Test-only stand-ins for the libobs core calls the Rust source-profiler
 * shim (rust/obs-core/src/ffi/source_profiler.rs) makes. libobs supplies the
 * real ones; cargo test links no libobs core, so these let the obs-core shim
 * link and run with no graphics: NULL timers and ranges, no async flag.
 * obs_enter_graphics and obs_leave_graphics are Rust in obs-core (#5464):
 * over oracle/enter_leave_graphics.c's fixture core, whose graphics is NULL,
 * they do nothing, as these stand-ins did. obs_queue_task is Rust in obs-core
 * (#5562): over oracle/task_queue.c's host core it runs a graphics task at
 * once and hands a UI task to oracle_ui_task_handler_queue, as the stand-in
 * here did. The timer and timer-range entry points the shim also calls (gs_timer_destroy, _begin,
 * _end, _get_data and their gs_timer_range_* twins) are Rust in
 * obs-graphics, which every binary that links this shim links too; with no
 * graphics context they do nothing and return false, so they are not
 * defined here (a second definition breaks the port_comparison link), nor is
 * obs_source_get_output_flags, which is Rust in obs-source (#5340) and
 * reads a real zeroed source of oracle/source_profiler.c, nor
 * obs_source_get_last_async_ts, which is Rust in obs-source (#5766) and
 * reads the same source's async_last_rendered_ts, nor
 * obs_source_get_owner_mod_name, which is Rust in obs-source (#6018) and
 * reads the zeroed source's NULL type ID and owner module through the
 * production adapter that oracle/source_owners.c builds. The C
 * oracle of source-profiler.c (oracle/source_profiler.c) uses its own
 * renamed stand-ins, not these. */

#include "obs-internal.h"

gs_timer_t *gs_timer_create(void)
{
	return NULL;
}

gs_timer_range_t *gs_timer_range_create(void)
{
	return NULL;
}

/* No outputs (#6057): cargo test has no output list. */
void obs_output_profiler_enum(void (*cb)(void *param, const struct obs_output_profiler_info *info), void *param)
{
	UNUSED_PARAMETER(cb);
	UNUSED_PARAMETER(param);
}

/* No encoders (#6046): cargo test has no encoder list. */
void obs_encoder_profiler_enum(void (*cb)(void *param, const struct obs_encoder_profiler_info *info), void *param)
{
	UNUSED_PARAMETER(cb);
	UNUSED_PARAMETER(param);
}
