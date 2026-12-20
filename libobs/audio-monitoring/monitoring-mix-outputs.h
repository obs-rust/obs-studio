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

#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

struct audio_data;
struct obs_monitoring_mix_outputs;

typedef void (*obs_monitoring_mix_output_fn)(void *param, struct audio_data *frames);

/* Hidden output registry of the monitoring mix (#7364): the callbacks the
 * mix hands every mixed block to. The handle is owned by
 * `struct monitoring_mix_data`; connect and disconnect take a mutex and
 * publish a lock-free snapshot that dispatch reads without one. */
struct obs_monitoring_mix_outputs *obs_monitoring_mix_outputs_create(void);
void obs_monitoring_mix_outputs_destroy(struct obs_monitoring_mix_outputs *outputs);
bool obs_monitoring_mix_outputs_connect(struct obs_monitoring_mix_outputs *outputs,
					obs_monitoring_mix_output_fn callback, void *param);
void obs_monitoring_mix_outputs_disconnect(struct obs_monitoring_mix_outputs *outputs,
					   obs_monitoring_mix_output_fn callback, void *param);
void obs_monitoring_mix_outputs_dispatch(struct obs_monitoring_mix_outputs *outputs, struct audio_data *audio);

#ifdef __cplusplus
}
#endif
