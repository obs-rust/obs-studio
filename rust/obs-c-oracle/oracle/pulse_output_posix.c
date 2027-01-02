/* Test-only oracle: the original
 * libobs/audio-monitoring/pulse/pulseaudio-output.c.h, unmodified, with its
 * four exports renamed so it links next to the Rust port. Every libpulse,
 * libobs and monitor-state access goes through the shared adapter
 * (oracle/pulse_output_adapter_posix.c), so the two sides make the same
 * calls over the same fake server. POSIX-only. */

#define audio_monitor_create oracle_audio_monitor_create
#define audio_monitor_reset oracle_audio_monitor_reset
#define audio_monitor_reset_finish oracle_audio_monitor_reset_finish
#define audio_monitor_destroy oracle_audio_monitor_destroy

#include "pulse_output_host.h"

#include <stdarg.h>

/* pulseaudio-output.c.h defines a function-like `blog` macro that expands to
 * a call of the plain `blog()` function. The adapter's copy is renamed by
 * the host header; this translation unit's copy has no other definition, so
 * provide the no-op the reference's log lines reach. */
#if defined(__GNUC__)
__attribute__((weak))
#endif
void blog(int level, const char *format, ...)
{
	(void)level;
	(void)format;
}

#include "audio-monitoring/pulse/pulseaudio-output.c.h"
