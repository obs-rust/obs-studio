/******************************************************************************
    Copyright (C) 2026 by the obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

/* No-op version: low-latency audio monitoring mix enablement (Windows only). */

#include "../monitoring-mix.h"

bool obs_host_monitoring_mix_enabled(void)
{
	return false;
}

void *obs_host_monitoring_mix_timer_create(void)
{
	return NULL;
}

void obs_host_monitoring_mix_timer_destroy(void *timer)
{
	UNUSED_PARAMETER(timer);
}

void obs_host_monitoring_mix_sleep_to_ns(void *timer, uint64_t deadline_ns)
{
	UNUSED_PARAMETER(timer);
	os_sleepto_ns_fast(deadline_ns);
}
