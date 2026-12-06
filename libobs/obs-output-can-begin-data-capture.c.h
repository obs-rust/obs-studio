#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static inline void join_end_data_capture_thread(struct obs_output *output);
static bool can_begin_data_capture(const struct obs_output *output);

bool obs_output_can_begin_data_capture(const obs_output_t *output, uint32_t flags)
{
	UNUSED_PARAMETER(flags);

	if (!obs_output_valid(output, "obs_output_can_begin_data_capture"))
		return false;

	switch (obs_output_begin_gate(delay_active(output), active(output))) {
	case OBS_OUTPUT_BEGIN_READY:
		return true;
	case OBS_OUTPUT_BEGIN_REFUSE:
		return false;
	case OBS_OUTPUT_BEGIN_CHECK:
	default:
		break;
	}

	/* The public signature is const; joining was always a write
	 * (through uintptr_t: -Wcast-qual). */
	join_end_data_capture_thread((struct obs_output *)(uintptr_t)output);

	return can_begin_data_capture(output);
}
