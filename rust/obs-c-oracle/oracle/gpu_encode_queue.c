/* Original texture frame queues of a mix's GPU encode (#7707), renamed
 * oracle_obs_gpu_encode_queue_*, over the oracle's own bmem and the header
 * deque. The Tier 3 probe runs the same steps through it and through the
 * Rust entries and compares every frame that comes out. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"

struct gpu_encode_queue *oracle_obs_gpu_encode_queue_create(void);
void oracle_obs_gpu_encode_queue_destroy(struct gpu_encode_queue *queue);
bool oracle_obs_gpu_encode_queue_drain(struct gpu_encode_queue *queue, struct obs_tex_frame *frame);
void oracle_obs_gpu_encode_queue_add(struct gpu_encode_queue *queue, const struct obs_tex_frame *frame);
size_t oracle_obs_gpu_encode_queue_available(const struct gpu_encode_queue *queue);
size_t oracle_obs_gpu_encode_queue_queued(const struct gpu_encode_queue *queue);
bool oracle_obs_gpu_encode_queue_repeat_last(struct gpu_encode_queue *queue);
void oracle_obs_gpu_encode_queue_take(struct gpu_encode_queue *queue, struct obs_tex_frame *frame);
void oracle_obs_gpu_encode_queue_push(struct gpu_encode_queue *queue, const struct obs_tex_frame *frame);
void oracle_obs_gpu_encode_queue_pop(struct gpu_encode_queue *queue, struct obs_tex_frame *frame);
void oracle_obs_gpu_encode_queue_requeue(struct gpu_encode_queue *queue, const struct obs_tex_frame *frame);
size_t oracle_obs_gpu_encode_queue_frame_size(void);
size_t oracle_obs_gpu_encode_queue_frame_count_offset(void);

#define obs_gpu_encode_queue_create oracle_obs_gpu_encode_queue_create
#define obs_gpu_encode_queue_destroy oracle_obs_gpu_encode_queue_destroy
#define obs_gpu_encode_queue_drain oracle_obs_gpu_encode_queue_drain
#define obs_gpu_encode_queue_add oracle_obs_gpu_encode_queue_add
#define obs_gpu_encode_queue_available oracle_obs_gpu_encode_queue_available
#define obs_gpu_encode_queue_queued oracle_obs_gpu_encode_queue_queued
#define obs_gpu_encode_queue_repeat_last oracle_obs_gpu_encode_queue_repeat_last
#define obs_gpu_encode_queue_take oracle_obs_gpu_encode_queue_take
#define obs_gpu_encode_queue_push oracle_obs_gpu_encode_queue_push
#define obs_gpu_encode_queue_pop oracle_obs_gpu_encode_queue_pop
#define obs_gpu_encode_queue_requeue oracle_obs_gpu_encode_queue_requeue
#include "gpu-encode-queue.inc"
#undef obs_gpu_encode_queue_create
#undef obs_gpu_encode_queue_destroy
#undef obs_gpu_encode_queue_drain
#undef obs_gpu_encode_queue_add
#undef obs_gpu_encode_queue_available
#undef obs_gpu_encode_queue_queued
#undef obs_gpu_encode_queue_repeat_last
#undef obs_gpu_encode_queue_take
#undef obs_gpu_encode_queue_push
#undef obs_gpu_encode_queue_pop
#undef obs_gpu_encode_queue_requeue

/* The layout the Rust TexFrame mirrors. */
size_t oracle_obs_gpu_encode_queue_frame_size(void)
{
	return sizeof(struct obs_tex_frame);
}

size_t oracle_obs_gpu_encode_queue_frame_count_offset(void)
{
	return offsetof(struct obs_tex_frame, count);
}
