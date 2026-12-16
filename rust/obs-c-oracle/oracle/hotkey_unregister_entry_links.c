/* Cargo-only link support: compile the real single-call adapter. The pair
 * call it names is the Rust port (obs-hotkey::ffi::context_release), whose
 * storage adapter oracle/hotkey_context_release.c defines. Native Tier 2
 * fixtures link the same port against their fixture-owned core. */
#include "obs-internal.h"

#include "hotkey-unregister-entry-fields.inc"
