#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_start() (#6242). The Rust core runs them in
 * the original's order and decides the gates; C keeps the NULL check and its
 * diagnostic, the plugin data, flags and delay reads, the starting and
 * delay_active loads, the "already starting" warning, the service checks,
 * the delayed and actual starts and the "starting" signal, so no layout is
 * mirrored. The reset lock entries hold off a video reset while the start
 * runs. The C reference's original (libobs.ported-output-start-entry)
 * reaches the unity-local helper of obs-output.c.h through these entries. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool delay_active(const struct obs_output *output);

void obs_video_reset_lock(void);
void obs_video_reset_unlock(void);
bool obs_output_start_entry_valid(const obs_output_t *output, const char *func);
bool obs_output_start_entry_has_data(const obs_output_t *output);
void obs_output_start_entry_reset_lock(void);
void obs_output_start_entry_reset_unlock(void);
bool obs_output_start_entry_starting(const obs_output_t *output);
bool obs_output_start_entry_delay_active(const obs_output_t *output);
void obs_output_start_entry_warn_already_starting(const obs_output_t *output);
uint32_t obs_output_start_entry_flags(const obs_output_t *output);
bool obs_output_start_entry_service_can_try_to_connect(const obs_output_t *output);
bool obs_output_start_entry_service_initialize(obs_output_t *output);
uint32_t obs_output_start_entry_delay_sec(const obs_output_t *output);
bool obs_output_start_entry_delay_start(obs_output_t *output);
bool obs_output_start_entry_actual(obs_output_t *output);
void obs_output_start_entry_signal(obs_output_t *output);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_start_entry_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

bool obs_output_start_entry_has_data(const obs_output_t *output)
{
	return output->context.data != NULL;
}

void obs_output_start_entry_reset_lock(void)
{
	obs_video_reset_lock();
}

void obs_output_start_entry_reset_unlock(void)
{
	obs_video_reset_unlock();
}

bool obs_output_start_entry_starting(const obs_output_t *output)
{
	return os_atomic_load_bool(&output->starting);
}

bool obs_output_start_entry_delay_active(const obs_output_t *output)
{
	return delay_active(output);
}

void obs_output_start_entry_warn_already_starting(const obs_output_t *output)
{
	blog(LOG_WARNING, "Output '%s' is already starting", output->context.name);
}

uint32_t obs_output_start_entry_flags(const obs_output_t *output)
{
	return output->info.flags;
}

bool obs_output_start_entry_service_can_try_to_connect(const obs_output_t *output)
{
	return obs_service_can_try_to_connect(output->service);
}

bool obs_output_start_entry_service_initialize(obs_output_t *output)
{
	return obs_service_initialize(output->service, output);
}

uint32_t obs_output_start_entry_delay_sec(const obs_output_t *output)
{
	return output->delay_sec;
}

bool obs_output_start_entry_delay_start(obs_output_t *output)
{
	return obs_output_delay_start_checked(output);
}

bool obs_output_start_entry_actual(obs_output_t *output)
{
	return obs_output_actual_start_checked(output);
}

void obs_output_start_entry_signal(obs_output_t *output)
{
	do_output_signal(output, "starting");
}
