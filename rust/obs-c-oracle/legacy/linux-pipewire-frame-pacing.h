/* frame-pacing.c
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 2 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 */

/* The original plugins/linux-pipewire/frame-pacing.c.h before its port (#7694), without the
 * plugin PCH. The wrapper renames its functions. */

/* Frames wait in arrival order and each video tick moves on by at most one,
 * so two frames landing in one tick interval are drawn on consecutive ticks
 * instead of the first being dropped and the next tick repeating the second
 * (obsproject/obs-studio#13292). The backlog is bounded: a source faster
 * than the output loses its oldest waiting frame, keeping the drawn frame at
 * most OBS_PW_FRAME_PACER_MAX_FRAMES - 1 frames behind the newest.
 *
 * A source sustained faster than the output (a 120-240 Hz display into a
 * 60 fps canvas) would keep that backlog full forever, drawing a frame one
 * or two compositor frames old on every tick (obs-rust/obs-studio#6567).
 * Once the current tick interval (counting the new frame) and the two before
 * it brought FASTER_FRAMES or more frames between them, a new frame replaces
 * the waiting one, so each tick draws the newest. A jittery source at the output rate brings at most four frames in
 * three intervals, so it keeps the drop-free behaviour above. */

#define FASTER_FRAMES 5

#define MAX_QUEUED (OBS_PW_FRAME_PACER_MAX_FRAMES - 1)

void obs_pw_frame_pacer_init(struct obs_pw_frame_pacer *pacer)
{
	pacer->queued = 0;
	pacer->shown = OBS_PW_FRAME_NONE;
	pacer->pushes = 0;
	pacer->recent_pushes[0] = 0;
	pacer->recent_pushes[1] = 0;
}

static uint64_t pop_oldest(struct obs_pw_frame_pacer *pacer)
{
	uint64_t frame = pacer->queue[0];

	pacer->queued--;
	memmove(pacer->queue, pacer->queue + 1, pacer->queued * sizeof(pacer->queue[0]));
	return frame;
}

uint64_t obs_pw_frame_pacer_push(struct obs_pw_frame_pacer *pacer, uint64_t frame)
{
	uint64_t released = OBS_PW_FRAME_NONE;

	bool faster = pacer->pushes + 1 + pacer->recent_pushes[0] + pacer->recent_pushes[1] >= FASTER_FRAMES;

	if (pacer->queued == MAX_QUEUED || (faster && pacer->queued > 0)) {
		released = pop_oldest(pacer);
	}

	pacer->pushes++;

	pacer->queue[pacer->queued++] = frame;
	return released;
}

uint64_t obs_pw_frame_pacer_tick(struct obs_pw_frame_pacer *pacer, uint64_t *released)
{
	*released = OBS_PW_FRAME_NONE;
	pacer->recent_pushes[1] = pacer->recent_pushes[0];
	pacer->recent_pushes[0] = pacer->pushes;
	pacer->pushes = 0;

	if (pacer->queued > 0) {
		*released = pacer->shown;
		pacer->shown = pop_oldest(pacer);
	}

	return pacer->shown;
}

size_t obs_pw_frame_pacer_flush(struct obs_pw_frame_pacer *pacer, uint64_t *released)
{
	size_t count = 0;

	for (size_t i = 0; i < pacer->queued; i++) {
		released[count++] = pacer->queue[i];
	}
	if (pacer->shown != OBS_PW_FRAME_NONE) {
		released[count++] = pacer->shown;
	}

	obs_pw_frame_pacer_init(pacer);
	return count;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef MAX_QUEUED
#undef FASTER_FRAMES
