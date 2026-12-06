#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_pause() (#6236). The Rust core runs them in
 * the original's order and decides the gates; C keeps the NULL check and its
 * diagnostic, the flags read, the active and paused loads, the route to the
 * encoders or the raw pause record, the paused store, the signal and the log
 * line, so no layout is mirrored. The C reference's original
 * (libobs.ported-output-pause-entry) reaches the unity-local helpers of
 * obs-output.c.h through these entries. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool flag_encoded(const struct obs_output *output);
static bool obs_encoded_output_pause(obs_output_t *output, bool pause);
static bool obs_raw_output_pause(obs_output_t *output, bool pause);

bool obs_output_pause_entry_valid(const obs_output_t *output, const char *func);
uint32_t obs_output_pause_entry_flags(const obs_output_t *output);
bool obs_output_pause_entry_active(const obs_output_t *output);
bool obs_output_pause_entry_paused(const obs_output_t *output);
bool obs_output_pause_entry_encoded(const obs_output_t *output);
bool obs_output_pause_entry_encoded_pause(obs_output_t *output, bool pause);
bool obs_output_pause_entry_raw_pause(obs_output_t *output, bool pause);
void obs_output_pause_entry_set_paused(obs_output_t *output, bool pause);
void obs_output_pause_entry_signal(obs_output_t *output, const char *signal);
void obs_output_pause_entry_log(const obs_output_t *output, const char *prefix);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_pause_entry_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

uint32_t obs_output_pause_entry_flags(const obs_output_t *output)
{
	return output->info.flags;
}

bool obs_output_pause_entry_active(const obs_output_t *output)
{
	return os_atomic_load_bool(&output->active);
}

bool obs_output_pause_entry_paused(const obs_output_t *output)
{
	return os_atomic_load_bool(&output->paused);
}

bool obs_output_pause_entry_encoded(const obs_output_t *output)
{
	return flag_encoded(output);
}

bool obs_output_pause_entry_encoded_pause(obs_output_t *output, bool pause)
{
	return obs_encoded_output_pause(output, pause);
}

bool obs_output_pause_entry_raw_pause(obs_output_t *output, bool pause)
{
	return obs_raw_output_pause(output, pause);
}

void obs_output_pause_entry_set_paused(obs_output_t *output, bool pause)
{
	os_atomic_set_bool(&output->paused, pause);
}

void obs_output_pause_entry_signal(obs_output_t *output, const char *signal)
{
	do_output_signal(output, signal);
}

void obs_output_pause_entry_log(const obs_output_t *output, const char *prefix)
{
	blog(LOG_INFO, "output %s %spaused", output->context.name, prefix);
}
