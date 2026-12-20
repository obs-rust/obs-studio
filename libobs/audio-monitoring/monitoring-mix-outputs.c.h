/******************************************************************************
    Copyright (C) 2026 pkv <pkv@obsproject.com>
    Copyright (C) 2026 by the obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 3 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs-ported-monitoring-mix-outputs.pch.h"

/* Output registry of the monitoring mix, extracted from monitoring-mix.c.h
 * (#7364). The bodies are the container's, moved with their fields; the
 * registry counts its own snapshot readers, so a publish waits only for
 * dispatches that may still read the previous outputs snapshot. */
enum {
	mmix_outputs_max_snapshot_entries = 256,
};

struct mmix_output {
	obs_monitoring_mix_output_fn callback;
	void *param;
};

struct mmix_outputs_snapshot {
	struct mmix_output entries[mmix_outputs_max_snapshot_entries];
	size_t count;
};

struct obs_monitoring_mix_outputs {
	DARRAY(struct mmix_output) outputs;
	struct mmix_outputs_snapshot outputs_snap[2];
	volatile long active_outputs_snap;
	volatile long dispatch_in_flight;
	pthread_mutex_t outputs_mutex;
};

static void mmix_outputs_wait_readers_quiescent(struct obs_monitoring_mix_outputs *outputs)
{
	while (os_atomic_load_long(&outputs->dispatch_in_flight) > 0) {
		os_sleep_ms(0);
	}
}

/* Must be called with outputs_mutex held. */
static void mmix_publish_outputs_snapshot(struct obs_monitoring_mix_outputs *outputs)
{
	const long cur = os_atomic_load_long(&outputs->active_outputs_snap);
	const long next = cur ^ 1;
	struct mmix_outputs_snapshot *snap = &outputs->outputs_snap[next];
	const size_t n = outputs->outputs.num > mmix_outputs_max_snapshot_entries ? mmix_outputs_max_snapshot_entries
										  : outputs->outputs.num;
	for (size_t i = 0; i < n; i++) {
		snap->entries[i] = outputs->outputs.array[i];
	}
	snap->count = n;
	os_atomic_set_long(&outputs->active_outputs_snap, next);
	mmix_outputs_wait_readers_quiescent(outputs);
}

struct obs_monitoring_mix_outputs *obs_monitoring_mix_outputs_create(void)
{
	struct obs_monitoring_mix_outputs *outputs = bzalloc(sizeof(*outputs));
	if (!outputs) {
		return NULL;
	}

	os_atomic_set_long(&outputs->active_outputs_snap, 0);
	os_atomic_set_long(&outputs->dispatch_in_flight, 0);
	da_init(outputs->outputs);
	pthread_mutex_init_value(&outputs->outputs_mutex);
	if (pthread_mutex_init(&outputs->outputs_mutex, NULL) != 0) {
		bfree(outputs);
		return NULL;
	}
	return outputs;
}

void obs_monitoring_mix_outputs_destroy(struct obs_monitoring_mix_outputs *outputs)
{
	if (!outputs) {
		return;
	}

	mmix_outputs_wait_readers_quiescent(outputs);
	pthread_mutex_destroy(&outputs->outputs_mutex);
	da_free(outputs->outputs);
	bfree(outputs);
}

bool obs_monitoring_mix_outputs_connect(struct obs_monitoring_mix_outputs *outputs,
					obs_monitoring_mix_output_fn callback, void *param)
{
	if (!outputs || !callback) {
		return false;
	}

	pthread_mutex_lock(&outputs->outputs_mutex);
	for (size_t i = 0; i < outputs->outputs.num; i++) {
		if (outputs->outputs.array[i].callback == callback && outputs->outputs.array[i].param == param) {
			pthread_mutex_unlock(&outputs->outputs_mutex);
			return true;
		}
	}

	struct mmix_output out = {
		.callback = callback,
		.param = param,
	};
	da_push_back(outputs->outputs, &out);
	mmix_publish_outputs_snapshot(outputs);
	pthread_mutex_unlock(&outputs->outputs_mutex);
	return true;
}

void obs_monitoring_mix_outputs_disconnect(struct obs_monitoring_mix_outputs *outputs,
					   obs_monitoring_mix_output_fn callback, void *param)
{
	if (!outputs || !callback) {
		return;
	}

	pthread_mutex_lock(&outputs->outputs_mutex);
	for (size_t i = 0; i < outputs->outputs.num; i++) {
		if (outputs->outputs.array[i].callback == callback && outputs->outputs.array[i].param == param) {
			da_erase(outputs->outputs, i);
			mmix_publish_outputs_snapshot(outputs);
			break;
		}
	}
	pthread_mutex_unlock(&outputs->outputs_mutex);
}

void obs_monitoring_mix_outputs_dispatch(struct obs_monitoring_mix_outputs *outputs, struct audio_data *audio)
{
	if (!outputs || !audio) {
		return;
	}

	os_atomic_inc_long(&outputs->dispatch_in_flight);
	const long idx = os_atomic_load_long(&outputs->active_outputs_snap);
	const struct mmix_outputs_snapshot *snap = &outputs->outputs_snap[idx];
	for (size_t i = 0; i < snap->count; i++) {
		const struct mmix_output *output = &snap->entries[i];
		output->callback(output->param, audio);
	}
	os_atomic_dec_long(&outputs->dispatch_in_flight);
}
