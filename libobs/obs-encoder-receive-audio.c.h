#include "libobs/build/libobs.pch.h"

/* The raw-audio callback of an audio encoder: the first-packet reset, the
 * pause check, the start alignment buffer that waits for the paired video
 * encoder, and the frame send through do_encode(). add_connection() connects
 * it and remove_connection() disconnects it by address. */

void receive_audio(void *param, size_t mix_idx, struct audio_data *in);

static void clear_audio(struct obs_encoder *encoder)
{
	for (size_t i = 0; i < encoder->planes; i++)
		deque_free(&encoder->audio_input_buffer[i]);
}

static inline void push_back_audio(struct obs_encoder *encoder, struct audio_data *data, size_t size,
				   size_t offset_size)
{
	size = obs_encoder_audio_start_push_size(size, offset_size);
	if (!size)
		return;

	/* push in to the circular buffer */
	for (size_t i = 0; i < encoder->planes; i++)
		deque_push_back(&encoder->audio_input_buffer[i], data->data[i] + offset_size, size);
}

static inline size_t calc_offset_size(struct obs_encoder *encoder, uint64_t v_start_ts, uint64_t a_start_ts)
{
	uint64_t offset = obs_encoder_audio_start_offset_ns(v_start_ts, a_start_ts);
	offset = obs_encoder_audio_start_frames_offset(offset, encoder->samplerate);
	return obs_encoder_audio_start_offset_size(offset, encoder->blocksize);
}

static void start_from_buffer(struct obs_encoder *encoder, uint64_t v_start_ts)
{
	size_t size = encoder->audio_input_buffer[0].size;
	struct audio_data audio = {0};
	size_t offset_size = 0;

	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		audio.data[i] = encoder->audio_input_buffer[i].data;
		memset(&encoder->audio_input_buffer[i], 0, sizeof(struct deque));
	}

	if (obs_encoder_audio_start_buffer_offset(encoder->first_raw_ts, v_start_ts))
		offset_size = calc_offset_size(encoder, v_start_ts, encoder->first_raw_ts);

	push_back_audio(encoder, &audio, size, offset_size);

	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		bfree(audio.data[i]);
}

static const char *buffer_audio_name = "buffer_audio";
static bool buffer_audio(struct obs_encoder *encoder, struct audio_data *data)
{
	profile_start(buffer_audio_name);

	size_t size = obs_encoder_audio_start_size(data->frames, encoder->blocksize);
	size_t offset_size = 0;
	bool success = true;

	struct obs_encoder *paired_encoder = NULL;
	/* Audio encoders can only be paired to one video encoder */
	if (encoder->paired_encoders.num) {
		paired_encoder = obs_weak_encoder_get_encoder(encoder->paired_encoders.array[0]);
	}

	if (obs_encoder_audio_start_paired(encoder->start_ts, paired_encoder != NULL)) {
		uint64_t v_start_ts = os_atomic_load_bool(&paired_encoder->start_ts_set) ? paired_encoder->start_ts : 0;
		struct obs_encoder_audio_start_plan plan;

		if (obs_encoder_audio_start_no_video(v_start_ts)) {
			success = false;
			goto fail;
		}

		plan = obs_encoder_audio_start_packet(
			data->timestamp, obs_encoder_audio_start_frames_duration(data->frames, encoder->samplerate),
			v_start_ts);
		if (plan.wait) {
			success = false;
			goto fail;
		}

		if (plan.truncate)
			offset_size = calc_offset_size(encoder, v_start_ts, data->timestamp);
		if (plan.clear)
			clear_audio(encoder);

		encoder->start_ts = v_start_ts;

		if (plan.from_buffer) {
			start_from_buffer(encoder, v_start_ts);
		}

	} else if (obs_encoder_audio_start_unpaired(encoder->start_ts, paired_encoder != NULL)) {
		encoder->start_ts = data->timestamp;
	}

fail:
	push_back_audio(encoder, data, size, offset_size);
	obs_encoder_release(paired_encoder);

	profile_end(buffer_audio_name);
	return success;
}

static bool send_audio_data(struct obs_encoder *encoder)
{
	struct encoder_frame enc_frame;

	memset(&enc_frame, 0, sizeof(struct encoder_frame));

	for (size_t i = 0; i < encoder->planes; i++) {
		deque_pop_front(&encoder->audio_input_buffer[i], encoder->audio_output_buffer[i],
				encoder->framesize_bytes);

		enc_frame.data[i] = encoder->audio_output_buffer[i];
		enc_frame.linesize[i] = (uint32_t)encoder->framesize_bytes;
	}

	enc_frame.frames = (uint32_t)encoder->framesize;
	enc_frame.pts = encoder->cur_pts;

	if (!do_encode(encoder, &enc_frame, NULL))
		return false;

	encoder->cur_pts = obs_encoder_audio_start_audio_pts(encoder->cur_pts, encoder->framesize);
	return true;
}

static const char *receive_audio_name = "receive_audio";
void receive_audio(void *param, size_t mix_idx, struct audio_data *in)
{
	profile_start(receive_audio_name);

	struct obs_encoder *encoder = param;
	struct audio_data audio = *in;

	if (!os_atomic_load_bool(&encoder->first_received)) {
		encoder->first_raw_ts = audio.timestamp;
		os_atomic_set_bool(&encoder->first_received, true);
		clear_audio(encoder);
	}

	/* audio-io hands encoders planar float */
	if (audio_pause_check(&encoder->pause, &audio, encoder->samplerate, sizeof(float)))
		goto end;

	if (!buffer_audio(encoder, &audio))
		goto end;

	while (obs_encoder_audio_start_can_send(encoder->audio_input_buffer[0].size, encoder->framesize_bytes)) {
		if (!send_audio_data(encoder)) {
			break;
		}
	}

	UNUSED_PARAMETER(mix_idx);

end:
	profile_end(receive_audio_name);
}
