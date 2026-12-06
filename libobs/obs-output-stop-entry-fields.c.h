#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_stop() (#6239). The Rust core runs them in
 * the original's order and decides the gates; C keeps the NULL check and its
 * diagnostic, the plugin data, flags and delay reads, the active and
 * reconnecting loads, the stopping event, the forced and delayed stops, the
 * "stopping" signal, the clock and the stop itself, so no layout is
 * mirrored. The C reference's original (libobs.ported-output-stop-entry)
 * reaches the unity-local helpers of obs-output.c.h through these entries. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool reconnecting(const struct obs_output *output);
static inline bool stopping(const struct obs_output *output);

bool obs_output_stop_entry_valid(const obs_output_t *output, const char *func);
bool obs_output_stop_entry_has_data(const obs_output_t *output);
bool obs_output_stop_entry_active(const obs_output_t *output);
bool obs_output_stop_entry_reconnecting(const obs_output_t *output);
void obs_output_stop_entry_force_stop(obs_output_t *output);
uint32_t obs_output_stop_entry_flags(const obs_output_t *output);
uint64_t obs_output_stop_entry_active_delay_ns(const obs_output_t *output);
void obs_output_stop_entry_delay_stop(obs_output_t *output);
bool obs_output_stop_entry_stopping(const obs_output_t *output);
void obs_output_stop_entry_signal(obs_output_t *output);
uint64_t obs_output_stop_entry_now(void);
void obs_output_stop_entry_actual(obs_output_t *output, bool force, uint64_t ts);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_stop_entry_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

bool obs_output_stop_entry_has_data(const obs_output_t *output)
{
	return output->context.data != NULL;
}

bool obs_output_stop_entry_active(const obs_output_t *output)
{
	return active(output);
}

bool obs_output_stop_entry_reconnecting(const obs_output_t *output)
{
	return reconnecting(output);
}

void obs_output_stop_entry_force_stop(obs_output_t *output)
{
	obs_output_force_stop(output);
}

uint32_t obs_output_stop_entry_flags(const obs_output_t *output)
{
	return output->info.flags;
}

uint64_t obs_output_stop_entry_active_delay_ns(const obs_output_t *output)
{
	return output->active_delay_ns;
}

void obs_output_stop_entry_delay_stop(obs_output_t *output)
{
	obs_output_delay_stop(output);
}

bool obs_output_stop_entry_stopping(const obs_output_t *output)
{
	return stopping(output);
}

void obs_output_stop_entry_signal(obs_output_t *output)
{
	do_output_signal(output, "stopping");
}

uint64_t obs_output_stop_entry_now(void)
{
	return os_gettime_ns();
}

void obs_output_stop_entry_actual(obs_output_t *output, bool force, uint64_t ts)
{
	obs_output_actual_stop(output, force, ts);
}
