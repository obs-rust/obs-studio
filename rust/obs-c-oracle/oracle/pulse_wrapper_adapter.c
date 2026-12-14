/* Test-only oracle: the live adapter of
 * libobs/audio-monitoring/pulse/pulseaudio-wrapper-fields.c.h, which is the
 * C side of the Rust port (the five statics, the two mainloop thunks and
 * every pa_* call), compiled against the same fake libpulse as the original
 * C in oracle/pulse_wrapper.c. Both sides therefore drive one server and
 * Tier 3 compares their traces.
 *
 * The adapter's pulseaudio_* entry points are the Rust shim's
 * (obs-audio-monitoring::ffi::pulse_context), which the test binary links:
 * the thunk here signals through the Rust core exactly as it does in libobs. */
#include "pulse_wrapper_atomics.h"
#include "libobs/audio-monitoring/pulse/pulseaudio-wrapper-fields.c.h"
