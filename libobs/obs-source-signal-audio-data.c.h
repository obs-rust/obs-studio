#include "libobs/build/libobs.pch.h"

/* source_signal_audio_data() (obs-internal.h, no EXPORT; the last step of
 * source_output_audio_data() and of the audio-output seam), moved verbatim
 * out of obs-source.c.h (#5880). */

void source_signal_audio_data(obs_source_t *source, const struct audio_data *in, bool muted)
{
	pthread_mutex_lock(&source->audio_cb_mutex);

	for (size_t i = source->audio_cb_list.num; i > 0; i--) {
		struct audio_cb_info info = source->audio_cb_list.array[i - 1];
		info.callback(info.param, source, in, muted);
	}

	pthread_mutex_unlock(&source->audio_cb_mutex);
}
