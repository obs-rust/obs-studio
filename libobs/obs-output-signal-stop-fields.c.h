#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_signal_stop() (#6244). The Rust core runs
 * them in the original's order and decides the route; C keeps the NULL check
 * and its diagnostic, the stop code store, the retry setting and reconnect
 * callback, every atomic on reconnecting and the delay, the capture ends and
 * the reconnect, so no layout is mirrored. The C reference's original
 * (libobs.ported-output-signal-stop) reaches the unity-local helpers of
 * obs-output.c.h through these entries. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool reconnecting(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static void obs_output_end_data_capture_internal(obs_output_t *output, bool signal);
static void output_reconnect(struct obs_output *output, bool was_reconnecting);

bool obs_output_signal_stop_entry_valid(const obs_output_t *output, const char *func);
void obs_output_signal_stop_entry_set_stop_code(obs_output_t *output, int code);
int obs_output_signal_stop_entry_retry_max(const obs_output_t *output);
bool obs_output_signal_stop_entry_check_reconnect_cb(obs_output_t *output, int code);
bool obs_output_signal_stop_entry_reconnecting(const obs_output_t *output);
bool obs_output_signal_stop_entry_delay_active(const obs_output_t *output);
void obs_output_signal_stop_entry_add_delay_restart_ref(obs_output_t *output);
void obs_output_signal_stop_entry_set_reconnecting(obs_output_t *output, bool value);
void obs_output_signal_stop_entry_end_for_reconnect(obs_output_t *output);
void obs_output_signal_stop_entry_reconnect(obs_output_t *output, bool was_reconnecting);
void obs_output_signal_stop_entry_clear_delay(obs_output_t *output);
void obs_output_signal_stop_entry_end_data_capture(obs_output_t *output);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_signal_stop_entry_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

void obs_output_signal_stop_entry_set_stop_code(obs_output_t *output, int code)
{
	output->stop_code = code;
}

int obs_output_signal_stop_entry_retry_max(const obs_output_t *output)
{
	return output->reconnect_retry_max;
}

bool obs_output_signal_stop_entry_check_reconnect_cb(obs_output_t *output, int code)
{
	if (!output->reconnect_callback.reconnect_cb)
		return true;

	return output->reconnect_callback.reconnect_cb(output->reconnect_callback.param, output, code);
}

bool obs_output_signal_stop_entry_reconnecting(const obs_output_t *output)
{
	return reconnecting(output);
}

bool obs_output_signal_stop_entry_delay_active(const obs_output_t *output)
{
	return delay_active(output);
}

void obs_output_signal_stop_entry_add_delay_restart_ref(obs_output_t *output)
{
	os_atomic_inc_long(&output->delay_restart_refs);
}

void obs_output_signal_stop_entry_set_reconnecting(obs_output_t *output, bool value)
{
	os_atomic_set_bool(&output->reconnecting, value);
}

void obs_output_signal_stop_entry_end_for_reconnect(obs_output_t *output)
{
	obs_output_end_data_capture_internal(output, false);
}

void obs_output_signal_stop_entry_reconnect(obs_output_t *output, bool was_reconnecting)
{
	output_reconnect(output, was_reconnecting);
}

void obs_output_signal_stop_entry_clear_delay(obs_output_t *output)
{
	os_atomic_set_bool(&output->delay_capturing, false);
	os_atomic_set_bool(&output->delay_active, false);
}

void obs_output_signal_stop_entry_end_data_capture(obs_output_t *output)
{
	obs_output_end_data_capture(output);
}
