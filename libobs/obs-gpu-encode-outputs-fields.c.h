#include "libobs/build/libobs.pch.h"

/* Private adapter for the Rust obs_gpu_encode_add_outputs() (#7706): whether an output
 * takes its packets without interleaving. The encoder's output list and its mutex have
 * their own owner (obs-encoder-outputs-fields.c.h). Hidden in libobs: not EXPORT. */
bool obs_gpu_encode_outputs_non_interleaved(const struct obs_output *output);
bool obs_gpu_encode_outputs_non_interleaved(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_AUDIO) == 0;
}
