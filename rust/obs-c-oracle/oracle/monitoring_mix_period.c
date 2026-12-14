/* Test-only oracle: the original
 * libobs/audio-monitoring/monitoring-mix-period.c.h, unmodified, with its
 * functions renamed to oracle_* so it can link next to the Rust shims. It
 * allocates with libc so the oracle needs no libobs. */
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>

#define bmalloc oracle_period_bmalloc
#define bfree oracle_period_bfree
#define obs_monitoring_mix_is_valid_period oracle_period_is_valid

#define obs_monitoring_mix_period_create oracle_monitoring_mix_period_create
#define obs_monitoring_mix_period_destroy oracle_monitoring_mix_period_destroy
#define obs_monitoring_mix_period_set oracle_monitoring_mix_period_set
#define obs_monitoring_mix_period_get oracle_monitoring_mix_period_get
#define obs_monitoring_mix_period_acquire oracle_monitoring_mix_period_acquire
#define obs_monitoring_mix_period_release oracle_monitoring_mix_period_release
#define obs_monitoring_mix_period_hw_clocks oracle_monitoring_mix_period_hw_clocks

#include "audio-monitoring/monitoring-mix-period.c.h"

void *oracle_period_bmalloc(size_t size)
{
	return malloc(size);
}

void oracle_period_bfree(void *ptr)
{
	free(ptr);
}

bool oracle_period_is_valid(uint32_t frames)
{
	return frames >= 16 && frames <= 1024 && (frames & (frames - 1)) == 0;
}
