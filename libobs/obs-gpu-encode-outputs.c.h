/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

/* The outputs one of the GPU encode thread's parallel jobs delivers to, moved out of
 * gpu_encode_mark_shared_outputs() in obs-video-gpu-encode.c.h (#7706): adds one
 * struct gpu_encode_output_ref to refs for each output of the job's encoder. */
void obs_gpu_encode_add_outputs(obs_encoder_t *encoder, size_t job_index, struct darray *output_refs)
{
	DARRAY(struct gpu_encode_output_ref) refs;
	refs.da = *output_refs;

	pthread_mutex_lock(&encoder->outputs_mutex);
	for (size_t o = 0; o < encoder->outputs.num; o++) {
		struct obs_output *out = encoder->outputs.array[o];
		struct gpu_encode_output_ref ref = {
			.output = out,
			.job_index = job_index,
			.non_interleaved = (out->info.flags & OBS_OUTPUT_AUDIO) == 0,
		};
		da_push_back(refs, &ref);
	}
	pthread_mutex_unlock(&encoder->outputs_mutex);

	*output_refs = refs.da;
}
