/* Test-only oracle: the packet queues of the original
 * plugins/obs-outputs/mp4-mux.c.h (legacy/obs-outputs-mp4-queues.inc, #7692) as
 * the C backend runs them, behind the C ABI of plugins/obs-outputs/outputs-mux.h,
 * so Tier 3 gives both sides the same calls. */

#define obs_outputs_mp4_queues_create oracle_outputs_mp4_queues_create
#define obs_outputs_mp4_queues_destroy oracle_outputs_mp4_queues_destroy
#define obs_outputs_mp4_queues_add_track oracle_outputs_mp4_queues_add_track
#define obs_outputs_mp4_queues_push oracle_outputs_mp4_queues_push
#define obs_outputs_mp4_queues_queued oracle_outputs_mp4_queues_queued
#define obs_outputs_mp4_queues_ready oracle_outputs_mp4_queues_ready
#define obs_outputs_mp4_queues_duration oracle_outputs_mp4_queues_duration
#define obs_outputs_mp4_queues_collect oracle_outputs_mp4_queues_collect
#define obs_outputs_mp4_queues_describe oracle_outputs_mp4_queues_describe
#define obs_outputs_mp4_queues_begin_chunk oracle_outputs_mp4_queues_begin_chunk
#define obs_outputs_mp4_queues_take oracle_outputs_mp4_queues_take
#define obs_outputs_mp4_queues_end_chunk oracle_outputs_mp4_queues_end_chunk
#define obs_outputs_mp4_placeholder oracle_outputs_mp4_placeholder
#define obs_outputs_mp4_mdat_header oracle_outputs_mp4_mdat_header

#include "plugins/obs-outputs/build/obs-outputs-mp4-c-reference.pch.h"

#include "obs-outputs-mp4-queues-c-reference.inc"
