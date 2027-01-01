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

/* The texture frames of a mix's GPU encode, moved out of the mix
 * (obs-video.c.h, obs-video-gpu-encode.c.h, #7707): the frames queued for the
 * GPU encode thread and the ones free for the next render. Every call is made
 * under the mix's gpu_encoder_mutex, so the queue takes no lock of its own.
 * A NULL queue (the encode was freed; the render can still queue one frame)
 * has no frame, as the emptied deques of the mix had none. */

#include "libobs/build/libobs.pch.h"

struct gpu_encode_queue {
	struct deque queued;
	struct deque available;
};

struct gpu_encode_queue *obs_gpu_encode_queue_create(void)
{
	return bzalloc(sizeof(struct gpu_encode_queue));
}

void obs_gpu_encode_queue_destroy(struct gpu_encode_queue *queue)
{
	if (!queue)
		return;

	deque_free(&queue->queued);
	deque_free(&queue->available);
	bfree(queue);
}

bool obs_gpu_encode_queue_drain(struct gpu_encode_queue *queue, struct obs_tex_frame *frame)
{
	if (!queue || !frame)
		return false;

	struct deque *from = queue->queued.size ? &queue->queued : &queue->available;
	if (!from->size)
		return false;

	deque_pop_front(from, frame, sizeof(*frame));
	return true;
}

void obs_gpu_encode_queue_add(struct gpu_encode_queue *queue, const struct obs_tex_frame *frame)
{
	if (queue && frame)
		deque_push_back(&queue->available, frame, sizeof(*frame));
}

size_t obs_gpu_encode_queue_available(const struct gpu_encode_queue *queue)
{
	return queue ? queue->available.size / sizeof(struct obs_tex_frame) : 0;
}

size_t obs_gpu_encode_queue_queued(const struct gpu_encode_queue *queue)
{
	return queue ? queue->queued.size / sizeof(struct obs_tex_frame) : 0;
}

bool obs_gpu_encode_queue_repeat_last(struct gpu_encode_queue *queue)
{
	if (!queue)
		return false;

	struct obs_tex_frame *tf = deque_data(&queue->queued, queue->queued.size - sizeof(*tf));

	/* texture-based encoding is stopping */
	if (!tf)
		return false;

	tf->count++;
	return true;
}

void obs_gpu_encode_queue_take(struct gpu_encode_queue *queue, struct obs_tex_frame *frame)
{
	if (queue && frame && queue->available.size)
		deque_pop_front(&queue->available, frame, sizeof(*frame));
}

void obs_gpu_encode_queue_push(struct gpu_encode_queue *queue, const struct obs_tex_frame *frame)
{
	if (queue && frame)
		deque_push_back(&queue->queued, frame, sizeof(*frame));
}

void obs_gpu_encode_queue_pop(struct gpu_encode_queue *queue, struct obs_tex_frame *frame)
{
	if (queue && frame && queue->queued.size)
		deque_pop_front(&queue->queued, frame, sizeof(*frame));
}

void obs_gpu_encode_queue_requeue(struct gpu_encode_queue *queue, const struct obs_tex_frame *frame)
{
	if (queue && frame)
		deque_push_front(&queue->queued, frame, sizeof(*frame));
}
