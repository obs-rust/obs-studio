#include "libobs/build/libobs.pch.h"

/* Live adapter for obs_source_reset_settings() in rust/obs-source. Called
 * only after Rust checks the source; the update that follows is the Rust
 * obs_source_update(). */
void obs_source_reset_settings_clear(obs_source_t *source);
void obs_source_reset_settings_clear(obs_source_t *source)
{
	obs_data_clear(source->context.settings);
}
