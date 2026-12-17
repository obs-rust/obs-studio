/* Test-only oracle: the live adapter of the PulseAudio monitor's device
 * enumeration (#7058), libobs/audio-monitoring/pulse/
 * pulseaudio-enum-devices-adapter.c.h, in a translation unit of its own so
 * the test build compiles the adapter the hybrid keeps exactly as libobs
 * does. The reference side (oracle/pulse_enum_devices.c) compiles the same
 * file under oracle_* names.
 *
 * The adapter's pulseaudio_get_sink_info_list() call is the Rust shim's
 * (obs-audio-monitoring::ffi::pulse_context), which the test binary links:
 * the sink list request drives the Rust port of the wrapper exactly as it
 * drives the C wrapper in libobs. */
#include "libobs/audio-monitoring/pulse/pulseaudio-enum-devices-adapter.c.h"
