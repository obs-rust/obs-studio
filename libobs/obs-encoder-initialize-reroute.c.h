#include "libobs/build/libobs.pch.h"

/* The thread-local reroute admission flag of obs_encoder_initialize()
 * (#6285), for the hybrid only (LIBOBS_RUST_SOURCES): the Rust initializer
 * sets it around the plugin's create through
 * obs_encoder_initialize_entry_set_reroute(), and
 * obs_encoder_create_rerouted() reads it. The C reference keeps the
 * original's flag and reader in obs-encoder-initialize.c.h (group
 * libobs.ported-encoder-initialize). Hidden in libobs: not EXPORT. */
void obs_encoder_initialize_entry_set_reroute(bool allowed);

static THREAD_LOCAL bool can_reroute = false;

void obs_encoder_initialize_entry_set_reroute(bool allowed)
{
	can_reroute = allowed;
}

/* Keep the creation-thread admission state private to the initializer. */
bool obs_encoder_reroute_allowed(void)
{
	return can_reroute;
}
