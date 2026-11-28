/* Tier 3: the unchanged extracted source_signal_audio_data()
 * (libobs/obs-source-signal-audio-data.c.h) over the real source capture
 * fixtures of source_audio_capture_callbacks.c, against the Rust shim. The
 * callbacks and their recording live in the parity test. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include "libobs/build/libobs.pch.h"

void oracle_source_signal_audio_data(obs_source_t *source, const struct audio_data *in, bool muted);
#define source_signal_audio_data oracle_source_signal_audio_data
#include "source-signal-audio-data.inc"
#undef source_signal_audio_data

/* Appends without the mutex, as a callback that grows the list it is
 * called from does (the mutex is already held by the walk). */
void oracle_signal_audio_push(obs_source_t *source, obs_source_audio_capture_t callback, void *param);
void oracle_signal_audio_push(obs_source_t *source, obs_source_audio_capture_t callback, void *param)
{
	struct audio_cb_info info = {callback, param};
	da_push_back(source->audio_cb_list, &info);
}
