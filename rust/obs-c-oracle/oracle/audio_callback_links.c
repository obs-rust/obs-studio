/* Test-only link notes for the test binaries that link the obs-core shims
 * without libobs.
 *
 * The audio tick's shim (rust/obs-core/src/ffi/audio_callback.rs) exports
 * audio_callback(), whose libobs calls name it. The MSVC, MinGW and macOS
 * linkers want every symbol an object names resolved, used or not, so
 * obs-tests-core needs a definition of each; libobs has the real ones.
 * obs_source_audio_render() is the real Rust export of obs-source (#5923),
 * whose adapters oracle/source_audio_render_steps.c compiles.
 * obs_source_active() is the real Rust export of obs-source (#5401), whose
 * counter adapters oracle/source_showing_active.c compiles, and
 * obs_source_removed() is its export too (#5587), whose flag adapter
 * oracle/source_removed.c compiles.
 * obs_source_enum_active_tree() is its export too (#5729), whose field
 * adapters oracle/source_enum_active.c compiles.
 * obs_source_get_ref() and obs_source_release() are its exports too
 * (#5818), whose adapters oracle/source_refs.c compiles.
 * obs_source_get_name() (the obs-missing-files tests),
 * audio_output_get_sample_rate() and audio_output_get_channels()
 * (obs-media-io) and the core-audio seam's accessors
 * (oracle/audio_callback.c) already have theirs.
 *
 * The tests never reach these: they run the shim with Calls of their own. */

#include "obs.h"
#include "obs-internal.h"
