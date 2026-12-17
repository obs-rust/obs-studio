/* Test-only oracle: the unmodified
 * libobs/audio-monitoring/pulse/pulseaudio-enum-devices.c.h and
 * pulseaudio-monitoring-available.c.h (#7058), the PulseAudio monitor's
 * device enumeration and constant availability answer, over the original
 * wrapper of oracle/pulse_wrapper.c and the fake libpulse of
 * oracle/pulse_wrapper_shim.c.
 *
 * The reference file's calls to its extracted steps are renamed to the
 * oracle_enum_* functions below, which note each step in a trace with the
 * names the Rust host records (tests/audio_monitoring/pulse_enum_fake.rs)
 * and forward to the wrapper the reference used (oracle_pulseaudio_*) or to
 * the caller's callback. The adapter the reference asks for
 * (pulseaudio-enum-devices-adapter.c.h) is compiled in this translation unit
 * under oracle_* names, so its pa_sink_info_cb_t reads the real libpulse sink
 * info and its list request lands in that trace as well.
 *
 * oracle/pulse_enum_devices_adapter.c compiles the same adapter under its
 * live names for the Rust shims (obs-audio-monitoring::ffi::pulse_enum_devices),
 * whose pulseaudio_* calls resolve to the Rust port of oracle/pulse_wrapper.c. */
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

/* The files' includes, in their own order (the adapter includes this pch
 * first). The libobs exports are renamed only after it, so the oracle does
 * not inherit their EXPORT. */
#include "build/libobs-ported-pulse-enum-devices.pch.h"

#define obs_enum_audio_monitoring_devices oracle_obs_enum_audio_monitoring_devices
#define obs_audio_monitoring_available oracle_obs_audio_monitoring_available

void oracle_obs_enum_audio_monitoring_devices(obs_enum_audio_device_cb cb, void *data);
bool oracle_obs_audio_monitoring_available(void);

/* The wrapper's entry points oracle/pulse_wrapper.c defines (it owns the
 * wrapper's statics); the template file it includes declares them under their
 * oracle_* names. */
int_fast32_t oracle_pulseaudio_init(void);
void oracle_pulseaudio_unref(void);
void oracle_pulseaudio_signal(int wait_for_accept);
int_fast32_t oracle_pulseaudio_get_sink_info_list(pa_sink_info_cb_t cb, void *userdata);

enum { ORACLE_ENUM_TRACE_MAX = 256, ORACLE_ENUM_EVENT_MAX = 128 };

static char oracle_enum_trace_entries[ORACLE_ENUM_TRACE_MAX][ORACLE_ENUM_EVENT_MAX];
static size_t oracle_enum_trace_count;

static void oracle_enum_trace(const char *format, ...)
#if defined(__GNUC__)
	__attribute__((format(printf, 1, 2)))
#endif
	;
static void oracle_enum_trace(const char *format, ...)
{
	if (oracle_enum_trace_count >= ORACLE_ENUM_TRACE_MAX)
		return;
	va_list args;
	va_start(args, format);
	vsnprintf(oracle_enum_trace_entries[oracle_enum_trace_count], ORACLE_ENUM_EVENT_MAX, format, args);
	va_end(args);
	oracle_enum_trace_count += 1;
}

/* Prototypes for the trace and step entry points, so clang's
 * -Wmissing-prototypes (the macOS lanes) stays quiet. */
void oracle_pulse_enum_trace_reset(void);
size_t oracle_pulse_enum_trace_len(void);
const char *oracle_pulse_enum_trace_at(size_t index);
int_fast32_t oracle_enum_init(void);
int_fast32_t oracle_enum_get_sink_info_list(pa_sink_info_cb_t cb, void *userdata);
void oracle_enum_unref(void);
void oracle_enum_signal(int wait_for_accept);
bool oracle_enum_call_callback(obs_enum_audio_device_cb cb, void *data, const char *description, const char *name);

/* Cleared before each scenario of the parity test. */
void oracle_pulse_enum_trace_reset(void)
{
	oracle_enum_trace_count = 0;
}

size_t oracle_pulse_enum_trace_len(void)
{
	return oracle_enum_trace_count;
}

const char *oracle_pulse_enum_trace_at(size_t index)
{
	return index < oracle_enum_trace_count ? oracle_enum_trace_entries[index] : "";
}

/* The enumeration's steps as the reference file asks for them: each is
 * noted in the trace (the Rust host's names) and then done by the wrapper
 * the reference used or by the caller's callback. */
int_fast32_t oracle_enum_init(void)
{
	oracle_enum_trace("init");
	return oracle_pulseaudio_init();
}

int_fast32_t oracle_enum_get_sink_info_list(pa_sink_info_cb_t cb, void *userdata)
{
	oracle_enum_trace("get_sink_info_list");
	return oracle_pulseaudio_get_sink_info_list(cb, userdata);
}

void oracle_enum_unref(void)
{
	oracle_enum_trace("unref");
	oracle_pulseaudio_unref();
}

void oracle_enum_signal(int wait_for_accept)
{
	oracle_enum_trace("signal");
	oracle_pulseaudio_signal(wait_for_accept);
}

bool oracle_enum_call_callback(obs_enum_audio_device_cb cb, void *data, const char *description, const char *name)
{
	oracle_enum_trace("callback:%s:%s", description ? description : "(null)", name ? name : "(null)");
	return cb(data, description, name);
}

/* The steps, renamed before the adapter (which asks for the sink list) and
 * the two reference files are compiled. */
#define pulseaudio_init oracle_enum_init
#define pulseaudio_get_sink_info_list oracle_enum_get_sink_info_list
#define pulseaudio_unref oracle_enum_unref
#define pulseaudio_signal oracle_enum_signal

#define pulse_enum_get_sink_info_list oracle_pulse_enum_get_sink_info_list
#define pulse_enum_call_callback oracle_pulse_enum_call_callback

void oracle_pulse_enum_get_sink_info_list(pulse_enum_event_fn on_event, void *on_state);
bool oracle_pulse_enum_call_callback(obs_enum_audio_device_cb cb, void *data, const char *description,
				     const char *name);

#include "libobs/audio-monitoring/pulse/pulseaudio-enum-devices-adapter.c.h"

/* The reference file calls the caller's callback through the traced
 * oracle_enum_call_callback above, not through the adapter copy this
 * translation unit just compiled for the Rust side. */
#undef pulse_enum_call_callback
#define pulse_enum_call_callback oracle_enum_call_callback

#include "libobs/audio-monitoring/pulse/pulseaudio-enum-devices.c.h"
#include "libobs/audio-monitoring/pulse/pulseaudio-monitoring-available.c.h"
