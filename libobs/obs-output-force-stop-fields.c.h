#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_force_stop() (#6221). The Rust core runs
 * them in the original's order; C keeps the NULL check and its diagnostic,
 * the stopping event, the stop code, the "stopping" signal and the stop
 * itself, so no layout is mirrored. The C reference's original
 * (libobs.ported-output-force-stop) reaches the unity-local stopping() of
 * obs-output.c.h through the stopping entry. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool stopping(const struct obs_output *output);

bool obs_output_force_stop_valid(const obs_output_t *output, const char *func);
bool obs_output_force_stop_stopping(const obs_output_t *output);
void obs_output_force_stop_clear_code(obs_output_t *output);
void obs_output_force_stop_signal(obs_output_t *output);
void obs_output_force_stop_actual(obs_output_t *output, bool force, uint64_t ts);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_force_stop_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

bool obs_output_force_stop_stopping(const obs_output_t *output)
{
	return stopping(output);
}

void obs_output_force_stop_clear_code(obs_output_t *output)
{
	output->stop_code = 0;
}

void obs_output_force_stop_signal(obs_output_t *output)
{
	do_output_signal(output, "stopping");
}

void obs_output_force_stop_actual(obs_output_t *output, bool force, uint64_t ts)
{
	obs_output_actual_stop(output, force, ts);
}
