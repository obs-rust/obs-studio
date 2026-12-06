#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_can_begin_data_capture() (#6231). The Rust
 * core runs them in the original's order and decides the gate; C keeps the
 * NULL check and its diagnostic, the delay_active and active loads, the
 * end-capture join and can_begin_data_capture(), so no layout is mirrored.
 * The C reference's original (libobs.ported-output-can-begin-data-capture)
 * reaches the unity-local helpers of obs-output.c.h through these entries. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static inline void join_end_data_capture_thread(struct obs_output *output);
static bool can_begin_data_capture(const struct obs_output *output);

bool obs_output_can_begin_data_capture_valid(const obs_output_t *output, const char *func);
bool obs_output_can_begin_data_capture_delay_active(const obs_output_t *output);
bool obs_output_can_begin_data_capture_active(const obs_output_t *output);
void obs_output_can_begin_data_capture_join(const obs_output_t *output);
bool obs_output_can_begin_data_capture_ready(const obs_output_t *output);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_can_begin_data_capture_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

bool obs_output_can_begin_data_capture_delay_active(const obs_output_t *output)
{
	return delay_active(output);
}

bool obs_output_can_begin_data_capture_active(const obs_output_t *output)
{
	return active(output);
}

void obs_output_can_begin_data_capture_join(const obs_output_t *output)
{
	/* The public signature is const; joining was always a write
	 * (through uintptr_t: -Wcast-qual). */
	join_end_data_capture_thread((struct obs_output *)(uintptr_t)output);
}

bool obs_output_can_begin_data_capture_ready(const obs_output_t *output)
{
	return can_begin_data_capture(output);
}
