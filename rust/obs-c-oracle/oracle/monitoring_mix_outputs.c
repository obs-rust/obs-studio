/* Test-only oracle: the original
 * libobs/audio-monitoring/monitoring-mix-outputs.c.h, unmodified, with its
 * functions renamed to oracle_* so it can link next to the Rust shims. It
 * allocates with libc and its reader wait spins without sleeping, so the
 * oracle needs no libobs. */
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>

#define bmalloc oracle_mmixo_bmalloc
#define bfree oracle_mmixo_bfree
#define os_sleep_ms oracle_mmixo_sleep_ms

#define obs_monitoring_mix_outputs_create oracle_monitoring_mix_outputs_create
#define obs_monitoring_mix_outputs_destroy oracle_monitoring_mix_outputs_destroy
#define obs_monitoring_mix_outputs_connect oracle_monitoring_mix_outputs_connect
#define obs_monitoring_mix_outputs_disconnect oracle_monitoring_mix_outputs_disconnect
#define obs_monitoring_mix_outputs_dispatch oracle_monitoring_mix_outputs_dispatch

#include "audio-monitoring/monitoring-mix-outputs.c.h"

void *oracle_mmixo_bmalloc(size_t size)
{
	return malloc(size);
}

void oracle_mmixo_bfree(void *ptr)
{
	free(ptr);
}

void oracle_mmixo_sleep_ms(uint32_t duration)
{
	(void)duration;
}
