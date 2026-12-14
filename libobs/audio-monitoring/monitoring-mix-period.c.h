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

#include "libobs/build/libobs-monitoring-mix-period.pch.h"

#include "libobs/audio-monitoring/monitoring-mix-period.h"

/* Period and hardware-clock refcount of the monitoring mix, extracted
 * verbatim from monitoring-mix.c.h (#6803). The mixing engine and the
 * source/output registries stay in the container. */
struct obs_monitoring_mix_period {
	volatile long block_size;
	volatile long hw_clock_refs;
};

struct obs_monitoring_mix_period *obs_monitoring_mix_period_create(void)
{
	struct obs_monitoring_mix_period *period = bzalloc(sizeof(*period));

	if (!period) {
		return NULL;
	}
	os_atomic_set_long(&period->block_size, obs_monitoring_mix_period_default_frames);
	os_atomic_set_long(&period->hw_clock_refs, 0);
	return period;
}

void obs_monitoring_mix_period_destroy(struct obs_monitoring_mix_period *period)
{
	if (!period) {
		return;
	}
	bfree(period);
}

bool obs_monitoring_mix_period_set(struct obs_monitoring_mix_period *period, uint32_t period_frames)
{
	if (!period || !obs_monitoring_mix_is_valid_period(period_frames)) {
		return false;
	}
	os_atomic_set_long(&period->block_size, (long)period_frames);
	return true;
}

uint32_t obs_monitoring_mix_period_get(const struct obs_monitoring_mix_period *period)
{
	if (!period) {
		return 0;
	}
	return (uint32_t)os_atomic_load_long(&period->block_size);
}

bool obs_monitoring_mix_period_acquire(struct obs_monitoring_mix_period *period, uint32_t period_frames)
{
	if (!period || !obs_monitoring_mix_is_valid_period(period_frames)) {
		return false;
	}
	const long prev = os_atomic_inc_long(&period->hw_clock_refs) - 1;
	if (prev == 0 || period_frames < (uint32_t)os_atomic_load_long(&period->block_size)) {
		os_atomic_set_long(&period->block_size, (long)period_frames);
	}
	return true;
}

void obs_monitoring_mix_period_release(struct obs_monitoring_mix_period *period)
{
	if (!period) {
		return;
	}
	if (os_atomic_load_long(&period->hw_clock_refs) <= 0) {
		return;
	}
	const long now = os_atomic_dec_long(&period->hw_clock_refs);
	if (now <= 0) {
		os_atomic_set_long(&period->hw_clock_refs, 0);
		os_atomic_set_long(&period->block_size, obs_monitoring_mix_period_default_frames);
	}
}

long obs_monitoring_mix_period_hw_clocks(const struct obs_monitoring_mix_period *period)
{
	if (!period) {
		return 0;
	}
	return os_atomic_load_long(&period->hw_clock_refs);
}
