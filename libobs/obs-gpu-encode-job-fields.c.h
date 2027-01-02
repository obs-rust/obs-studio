#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_gpu_encode_run_job() and obs_gpu_encode_send_off()
 * (#7706), one job of the GPU encode thread: the clock, the plugin's texture encode in
 * its profiler scopes, the keyed-mutex hand-off, the sync between the frame's jobs and
 * send_off_encoder_packet(). Rust decides which are used and in which order. The pts and
 * the packet times, and the timebase and divisor have their own owners
 * (obs-encoder-frames-fields.c.h, obs-encoder-timebase-fields.c.h). Hidden in libobs:
 * not EXPORT. */

static const char *obs_gpu_encode_job_name = "gpu_encode_frame";

uint64_t obs_gpu_encode_job_now(void);
uint64_t obs_gpu_encode_job_now(void)
{
	return os_gettime_ns();
}

uint64_t obs_gpu_encode_job_timestamp(const struct obs_tex_frame *tf);
uint64_t obs_gpu_encode_job_timestamp(const struct obs_tex_frame *tf)
{
	return tf->timestamp;
}

/* next_key holds the expected key. */
bool obs_gpu_encode_job_encode(obs_encoder_t *encoder, const struct obs_tex_frame *tf, int64_t pts, uint64_t lock_key,
			       uint64_t *next_key, struct encoder_packet *pkt, bool *received);
bool obs_gpu_encode_job_encode(obs_encoder_t *encoder, const struct obs_tex_frame *tf, int64_t pts, uint64_t lock_key,
			       uint64_t *next_key, struct encoder_packet *pkt, bool *received)
{
	bool success;

	profile_start(obs_gpu_encode_job_name);
	const uint64_t start = obs_encoder_profiler_begin();
	if (encoder->info.encode_texture2) {
		struct encoder_texture tex = {.handle = tf->handle, .tex = {tf->tex, tf->tex_uv, NULL}};
		success = encoder->info.encode_texture2(encoder->context.data, &tex, pts, lock_key, next_key, pkt,
							received);
	} else {
		success = encoder->info.encode_texture(encoder->context.data, tf->handle, pts, lock_key, next_key, pkt,
						       received);
	}
	obs_encoder_profiler_end(encoder, start);
	profile_end(obs_gpu_encode_job_name);
	return success;
}

/* Advances the keyed mutex in the place of an encoder that did not. */
void obs_gpu_encode_job_advance(const struct obs_tex_frame *tf, uint64_t lock_key);
void obs_gpu_encode_job_advance(const struct obs_tex_frame *tf, uint64_t lock_key)
{
	struct obs_tex_frame advance = *tf;
	advance.lock_key = lock_key;
	obs_enter_graphics();
	obs_host_tex_frame_acquire(&advance);
	obs_host_tex_frame_release(&advance);
	obs_leave_graphics();
}

void obs_gpu_encode_job_wait_predecessor(struct gpu_encode_sync *sync, size_t job_index);
void obs_gpu_encode_job_wait_predecessor(struct gpu_encode_sync *sync, size_t job_index)
{
	obs_gpu_encode_sync_wait_predecessor(sync, job_index);
}

void obs_gpu_encode_job_done(struct gpu_encode_sync *sync, size_t job_index);
void obs_gpu_encode_job_done(struct gpu_encode_sync *sync, size_t job_index)
{
	obs_gpu_encode_sync_done(sync, job_index);
}

void obs_gpu_encode_job_send_packet(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt);
void obs_gpu_encode_job_send_packet(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt)
{
	send_off_encoder_packet(encoder, success, received, pkt);
}
