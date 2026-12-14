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

/* Default monitoring-mix period in frames (`mmix_default_period_frames`). */
enum { obs_monitoring_mix_period_default_frames = 256 };

struct obs_monitoring_mix_period;

/* Hidden monitoring-mix period and hardware-clock state (#6803). The handle
 * is owned by `struct monitoring_mix_data`; only the four public
 * monitoring_mix_* wrappers and the mix thread read it. */
struct obs_monitoring_mix_period *obs_monitoring_mix_period_create(void);
void obs_monitoring_mix_period_destroy(struct obs_monitoring_mix_period *period);
bool obs_monitoring_mix_period_set(struct obs_monitoring_mix_period *period, uint32_t period_frames);
uint32_t obs_monitoring_mix_period_get(const struct obs_monitoring_mix_period *period);
bool obs_monitoring_mix_period_acquire(struct obs_monitoring_mix_period *period, uint32_t period_frames);
void obs_monitoring_mix_period_release(struct obs_monitoring_mix_period *period);
long obs_monitoring_mix_period_hw_clocks(const struct obs_monitoring_mix_period *period);

#ifdef __cplusplus
}
#endif
