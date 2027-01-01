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

/* Which outputs of gpu_encode_thread()'s parallel jobs more than one job
 * delivers to, moved out of gpu_encode_mark_shared_outputs() in
 * obs-video-gpu-encode.c.h (#7707). A job on a shared output defers a failed
 * send-off, and one on a shared output without audio defers every send-off,
 * to the thread after the jobs have joined. */

#include "libobs/build/libobs.pch.h"

void obs_gpu_encode_mark_shared(struct gpu_encode_output_ref *refs, size_t num_refs)
{
	for (size_t a = 0; a < num_refs; a++) {
		for (size_t b = a + 1; b < num_refs; b++) {
			if (refs[a].output == refs[b].output && refs[a].job_index != refs[b].job_index) {
				refs[a].shares = true;
				refs[b].shares = true;
				if (refs[a].non_interleaved) {
					refs[a].shares_non_interleaved = true;
					refs[b].shares_non_interleaved = true;
				}
			}
		}
	}
}
