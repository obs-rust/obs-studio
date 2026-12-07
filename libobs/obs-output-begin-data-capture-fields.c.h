#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_begin_data_capture() (#6261). The Rust core
 * runs them in the original's order and decides the route; C keeps the NULL
 * check and its diagnostic, every atomic, the flags, the delayed capture, the
 * raw reset, the capture check, the pairing, the hook, the batch size, the
 * service activation and the signals, so no layout is mirrored. The C
 * reference's original (libobs.ported-output-begin-data-capture) reaches the
 * unity-local helpers of obs-output.c.h through these entries. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool reconnecting(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static bool begin_delayed_capture(obs_output_t *output);
static void reset_raw_output(obs_output_t *output);
static bool can_begin_data_capture(const struct obs_output *output);
static inline void pair_encoders(obs_output_t *output);
static void hook_data_capture(struct obs_output *output);
static void calculate_batch_size(struct obs_output *output);
static inline void signal_start(struct obs_output *output);
static inline void signal_reconnect_success(struct obs_output *output);

bool obs_output_begin_data_capture_entry_valid(const obs_output_t *output, const char *func);
bool obs_output_begin_data_capture_entry_delay_active(const obs_output_t *output);
bool obs_output_begin_data_capture_entry_begin_delayed(obs_output_t *output);
bool obs_output_begin_data_capture_entry_active(const obs_output_t *output);
void obs_output_begin_data_capture_entry_clear_total_frames(obs_output_t *output);
void obs_output_begin_data_capture_entry_clear_delivered_packet(obs_output_t *output);
uint32_t obs_output_begin_data_capture_entry_flags(const obs_output_t *output);
void obs_output_begin_data_capture_entry_reset_raw(obs_output_t *output);
bool obs_output_begin_data_capture_entry_can_begin(const obs_output_t *output);
void obs_output_begin_data_capture_entry_pair(obs_output_t *output);
void obs_output_begin_data_capture_entry_set_data_active(obs_output_t *output);
void obs_output_begin_data_capture_entry_hook(obs_output_t *output);
void obs_output_begin_data_capture_entry_batch_size(obs_output_t *output);
void obs_output_begin_data_capture_entry_activate_service(obs_output_t *output);
void obs_output_begin_data_capture_entry_signal_activate(obs_output_t *output);
void obs_output_begin_data_capture_entry_set_active(obs_output_t *output);
bool obs_output_begin_data_capture_entry_reconnecting(const obs_output_t *output);
void obs_output_begin_data_capture_entry_signal_reconnect_success(obs_output_t *output);
void obs_output_begin_data_capture_entry_clear_reconnecting(obs_output_t *output);
void obs_output_begin_data_capture_entry_signal_starting(obs_output_t *output);
void obs_output_begin_data_capture_entry_signal_start(obs_output_t *output);
void obs_output_begin_data_capture_entry_clear_starting(obs_output_t *output);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_begin_data_capture_entry_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

bool obs_output_begin_data_capture_entry_delay_active(const obs_output_t *output)
{
	return delay_active(output);
}

bool obs_output_begin_data_capture_entry_begin_delayed(obs_output_t *output)
{
	return begin_delayed_capture(output);
}

bool obs_output_begin_data_capture_entry_active(const obs_output_t *output)
{
	return active(output);
}

void obs_output_begin_data_capture_entry_clear_total_frames(obs_output_t *output)
{
	os_atomic_set_long(&output->total_frames, 0);
}

void obs_output_begin_data_capture_entry_clear_delivered_packet(obs_output_t *output)
{
	os_atomic_set_bool(&output->delivered_packet, false);
}

uint32_t obs_output_begin_data_capture_entry_flags(const obs_output_t *output)
{
	return output->info.flags;
}

void obs_output_begin_data_capture_entry_reset_raw(obs_output_t *output)
{
	reset_raw_output(output);
}

bool obs_output_begin_data_capture_entry_can_begin(const obs_output_t *output)
{
	return can_begin_data_capture(output);
}

void obs_output_begin_data_capture_entry_pair(obs_output_t *output)
{
	pair_encoders(output);
}

void obs_output_begin_data_capture_entry_set_data_active(obs_output_t *output)
{
	os_atomic_set_bool(&output->data_active, true);
}

void obs_output_begin_data_capture_entry_hook(obs_output_t *output)
{
	hook_data_capture(output);
}

void obs_output_begin_data_capture_entry_batch_size(obs_output_t *output)
{
	calculate_batch_size(output);
}

void obs_output_begin_data_capture_entry_activate_service(obs_output_t *output)
{
	obs_service_activate(output->service);
}

void obs_output_begin_data_capture_entry_signal_activate(obs_output_t *output)
{
	do_output_signal(output, "activate");
}

void obs_output_begin_data_capture_entry_set_active(obs_output_t *output)
{
	os_atomic_set_bool(&output->active, true);
}

bool obs_output_begin_data_capture_entry_reconnecting(const obs_output_t *output)
{
	return reconnecting(output);
}

void obs_output_begin_data_capture_entry_signal_reconnect_success(obs_output_t *output)
{
	signal_reconnect_success(output);
}

void obs_output_begin_data_capture_entry_clear_reconnecting(obs_output_t *output)
{
	os_atomic_set_bool(&output->reconnecting, false);
}

void obs_output_begin_data_capture_entry_signal_starting(obs_output_t *output)
{
	do_output_signal(output, "starting");
}

void obs_output_begin_data_capture_entry_signal_start(obs_output_t *output)
{
	signal_start(output);
}

void obs_output_begin_data_capture_entry_clear_starting(obs_output_t *output)
{
	os_atomic_set_bool(&output->starting, false);
}
