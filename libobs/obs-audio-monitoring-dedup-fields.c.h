#include "libobs/build/libobs.pch.h"

/* Private field adapter for the Rust set_monitoring_duplication_source()
 * (#6459): the core's monitoring_duplicating_source stays in C while Rust
 * decides what it holds. */

void obs_audio_monitoring_dedup_set_source(obs_source_t *source);
void obs_audio_monitoring_dedup_set_source(obs_source_t *source)
{
	obs->audio.monitoring_duplicating_source = source;
}
