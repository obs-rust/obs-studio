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

static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool reconnecting(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->reconnecting);
}

static inline bool stopping(const struct obs_output *output)
{
	return os_event_try(output->stopping_event) == EAGAIN;
}

static inline bool delay_active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_active);
}

static inline bool delay_capturing(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_capturing);
}

static inline bool data_capture_ending(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->end_data_capture_thread_active);
}

/* Joins the last end-capture thread, running or finished: it clears
 * end_data_capture_thread_active itself when it returns (#2063). */
static inline void join_end_data_capture_thread(struct obs_output *output)
{
	if (os_atomic_exchange_bool(&output->end_data_capture_thread_joinable, false))
		pthread_join(output->end_data_capture_thread, NULL);
}

static inline bool flag_encoded(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_ENCODED) != 0;
}

static inline bool log_flag_encoded(const struct obs_output *output, const char *func_name, bool inverse_log)
{
	const char *prefix = inverse_log ? "n encoded" : " raw";
	bool ret = flag_encoded(output);
	if ((!inverse_log && !ret) || (inverse_log && ret))
		blog(LOG_WARNING, "Output '%s': Tried to use %s on a%s output", output->context.name, func_name,
		     prefix);
	return ret;
}

static inline bool flag_video(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_VIDEO) != 0;
}

static inline bool log_flag_video(const struct obs_output *output, const char *func_name)
{
	bool ret = flag_video(output);
	if (!ret)
		blog(LOG_WARNING, "Output '%s': Tried to use %s on a non-video output", output->context.name,
		     func_name);
	return ret;
}

static inline bool flag_audio(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_AUDIO) != 0;
}

static inline bool log_flag_audio(const struct obs_output *output, const char *func_name)
{
	bool ret = flag_audio(output);
	if (!ret)
		blog(LOG_WARNING, "Output '%s': Tried to use %s on a non-audio output", output->context.name,
		     func_name);
	return ret;
}

static inline bool flag_service(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_SERVICE) != 0;
}

static inline bool log_flag_service(const struct obs_output *output, const char *func_name)
{
	bool ret = flag_service(output);
	if (!ret)
		blog(LOG_WARNING, "Output '%s': Tried to use %s on a non-service output", output->context.name,
		     func_name);
	return ret;
}

static inline void clear_raw_audio_buffers(obs_output_t *output)
{
	for (size_t i = 0; i < MAX_AUDIO_MIXES; i++) {
		for (size_t j = 0; j < MAX_AV_PLANES; j++) {
			deque_free(&output->audio_buffer[i][j]);
		}
	}
}

static void destroy_caption_track(struct caption_track_data **ctrack_ptr)
{
	if (!ctrack_ptr || !*ctrack_ptr) {
		return;
	}
	struct caption_track_data *ctrack = *ctrack_ptr;

	/* drain queued text nodes so a track destroyed with pending
	 * captions does not leak them */
	struct caption_text *node = ctrack->caption_head;
	while (node) {
		struct caption_text *next = node->next;
		bfree(node);
		node = next;
	}
	ctrack->caption_head = NULL;
	ctrack->caption_tail = NULL;

	pthread_mutex_destroy(&ctrack->caption_mutex);
	deque_free(&ctrack->caption_data);
	bfree(ctrack);
	*ctrack_ptr = NULL;
}

struct obs_output_delay_fields obs_output_delay_fields(const obs_output_t *output)
{
	struct obs_output *o = (struct obs_output *)(uintptr_t)output;
	struct obs_output_delay_fields f = {
		.delay_mutex = &o->delay_mutex,
		.delay_data = &o->delay_data,
		.active_delay_ns = &o->active_delay_ns,
		.delay_sec = &o->delay_sec,
		.delay_flags = &o->delay_flags,
		.delay_cur_flags = &o->delay_cur_flags,
		.delay_restart_refs = &o->delay_restart_refs,
		.delay_active = &o->delay_active,
		.delay_capturing = &o->delay_capturing,
		.delay_callback = &o->delay_callback,
		.starting = &o->starting,
		.reconnecting = &o->reconnecting,
		.flags = &o->info.flags,
		.name = &o->context.name,
	};

	return f;
}

void obs_output_delay_signal(obs_output_t *output, const char *signal)
{
	do_output_signal(output, signal);
}

bool obs_output_delay_initialize_encoders(obs_output_t *output)
{
	return obs_output_initialize_encoders(output, 0);
}

bool obs_output_delay_can_begin_data_capture(const obs_output_t *output)
{
	return obs_output_can_begin_data_capture(output, 0);
}

struct obs_output_interleave_fields obs_output_interleave_fields(const obs_output_t *output)
{
	struct obs_output *o = (struct obs_output *)(uintptr_t)output;
	struct obs_output_interleave_fields f = {
		.interleaved_mutex = &o->interleaved_mutex,
		.interleaved_packets = &o->interleaved_packets,
		.received_video = o->received_video,
		.received_audio = &o->received_audio,
		.video_offsets = o->video_offsets,
		.audio_offsets = o->audio_offsets,
		.highest_audio_ts = &o->highest_audio_ts,
		.highest_video_ts = o->highest_video_ts,
		.video_encoders = o->video_encoders,
		.audio_encoders = o->audio_encoders,
		.encoder_packet_times = o->encoder_packet_times,
		.keyframe_group_tracking = &o->keyframe_group_tracking,
		.pkt_callbacks_mutex = &o->pkt_callbacks_mutex,
		.pkt_callbacks = &o->pkt_callbacks,
		.total_frames = &o->total_frames,
		.interleaver_max_batch_size = &o->interleaver_max_batch_size,
		.active_delay_ns = &o->active_delay_ns,
		.encoded_packet = &o->info.encoded_packet,
		.data = &o->context.data,
		.name = &o->context.name,
		.delivered_packet = &o->delivered_packet,
		/* Only while the source profiler times the data calls (#6057): the
		 * interleaver then needs only the clock */
		.profiler = source_profiler_measures_filters() ? &o->profiler : NULL,
	};

	return f;
}

struct obs_output_caption_track_fields obs_output_caption_track_fields(obs_output_t *output, size_t track_idx)
{
	struct caption_track_data *ctrack = output->caption_tracks[track_idx];
	struct obs_output_caption_track_fields f = {
		.caption_mutex = &ctrack->caption_mutex,
		.caption_head = &ctrack->caption_head,
		.caption_timestamp = &ctrack->caption_timestamp,
		.last_caption_timestamp = &ctrack->last_caption_timestamp,
		.caption_data_size = &ctrack->caption_data.size,
	};

	return f;
}

void obs_output_interleave_encoded_packet(obs_output_t *output, struct encoder_packet *packet)
{
	const uint64_t profiler_start = obs_output_profiler_begin();
	output->info.encoded_packet(output->context.data, packet);
	obs_output_profiler_end(&output->profiler, profiler_start);
}

bool obs_output_interleave_active(const obs_output_t *output)
{
	return active(output);
}

/* The flags obs-output-start.h copies. */
_Static_assert(OBS_OUTPUT_START_VIDEO == OBS_OUTPUT_VIDEO, "OBS_OUTPUT_VIDEO");
_Static_assert(OBS_OUTPUT_START_AUDIO == OBS_OUTPUT_AUDIO, "OBS_OUTPUT_AUDIO");
_Static_assert(OBS_OUTPUT_START_ENCODED == OBS_OUTPUT_ENCODED, "OBS_OUTPUT_ENCODED");
_Static_assert(OBS_OUTPUT_START_SERVICE == OBS_OUTPUT_SERVICE, "OBS_OUTPUT_SERVICE");

static inline bool data_active(struct obs_output *output)
{
	return os_atomic_load_bool(&output->data_active);
}

/* The flags obs-output-stop.h copies. */
_Static_assert(OBS_OUTPUT_STOP_VIDEO == OBS_OUTPUT_VIDEO, "OBS_OUTPUT_VIDEO");
_Static_assert(OBS_OUTPUT_STOP_AUDIO == OBS_OUTPUT_AUDIO, "OBS_OUTPUT_AUDIO");
_Static_assert(OBS_OUTPUT_STOP_ENCODED == OBS_OUTPUT_ENCODED, "OBS_OUTPUT_ENCODED");
_Static_assert(OBS_OUTPUT_STOP_SERVICE == OBS_OUTPUT_SERVICE, "OBS_OUTPUT_SERVICE");

/* The flag and limits obs-output-pause.h copies. */
_Static_assert(OBS_OUTPUT_PAUSE_CAN_PAUSE == OBS_OUTPUT_CAN_PAUSE, "OBS_OUTPUT_CAN_PAUSE");
_Static_assert(OBS_OUTPUT_PAUSE_MAX_VIDEO_ENCODERS == MAX_OUTPUT_VIDEO_ENCODERS, "MAX_OUTPUT_VIDEO_ENCODERS");
_Static_assert(OBS_OUTPUT_PAUSE_MAX_AUDIO_ENCODERS == MAX_OUTPUT_AUDIO_ENCODERS, "MAX_OUTPUT_AUDIO_ENCODERS");

/* The flags, limits and encoder types obs-output-slots.h copies. */
_Static_assert(OBS_OUTPUT_SLOTS_MULTI_TRACK_AUDIO == OBS_OUTPUT_MULTI_TRACK_AUDIO, "OBS_OUTPUT_MULTI_TRACK_AUDIO");
_Static_assert(OBS_OUTPUT_SLOTS_MULTI_TRACK_VIDEO == OBS_OUTPUT_MULTI_TRACK_VIDEO, "OBS_OUTPUT_MULTI_TRACK_VIDEO");
_Static_assert(OBS_OUTPUT_SLOTS_MAX_VIDEO_ENCODERS == MAX_OUTPUT_VIDEO_ENCODERS, "MAX_OUTPUT_VIDEO_ENCODERS");
_Static_assert(OBS_OUTPUT_SLOTS_MAX_AUDIO_ENCODERS == MAX_OUTPUT_AUDIO_ENCODERS, "MAX_OUTPUT_AUDIO_ENCODERS");
_Static_assert(OBS_OUTPUT_SLOTS_MAX_AUDIO_MIXES == MAX_AUDIO_MIXES, "MAX_AUDIO_MIXES");
_Static_assert(OBS_OUTPUT_SLOTS_ENCODER_AUDIO == (int)OBS_ENCODER_AUDIO, "OBS_ENCODER_AUDIO");
_Static_assert(OBS_OUTPUT_SLOTS_ENCODER_VIDEO == (int)OBS_ENCODER_VIDEO, "OBS_ENCODER_VIDEO");

static bool get_first_audio_encoder_index(const struct obs_output *output, size_t *index)
{
	if (!index)
		return false;

	uint32_t occupied = 0;
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (output->audio_encoders[i])
			occupied |= (uint32_t)1 << i;
	}

	return obs_output_slots_first_audio(occupied, index);
}

static bool get_first_video_encoder_index(const struct obs_output *output, size_t *index)
{
	if (!index)
		return false;

	uint32_t occupied = 0;
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (output->video_encoders[i])
			occupied |= (uint32_t)1 << i;
	}

	return obs_output_slots_first_video(occupied, index);
}

static inline size_t get_first_mixer(const obs_output_t *output)
{
	return obs_output_first_mixer(output->mixer_mask);
}

static struct caption_track_data *create_caption_track(void)
{
	struct caption_track_data *rval = bzalloc(sizeof(struct caption_track_data));
	pthread_mutex_init_value(&rval->caption_mutex);

	if (pthread_mutex_init(&rval->caption_mutex, NULL) != 0) {
		bfree(rval);
		rval = NULL;
	}
	return rval;
}

/* The flags and limits obs-output-video-checks.h copies. */
_Static_assert(OBS_OUTPUT_VIDEO_CHECKS_VIDEO == OBS_OUTPUT_VIDEO, "OBS_OUTPUT_VIDEO");
_Static_assert(OBS_OUTPUT_VIDEO_CHECKS_AUDIO == OBS_OUTPUT_AUDIO, "OBS_OUTPUT_AUDIO");
_Static_assert(OBS_OUTPUT_VIDEO_CHECKS_ENCODED == OBS_OUTPUT_ENCODED, "OBS_OUTPUT_ENCODED");
_Static_assert(OBS_OUTPUT_VIDEO_CHECKS_SERVICE == OBS_OUTPUT_SERVICE, "OBS_OUTPUT_SERVICE");
_Static_assert(OBS_OUTPUT_VIDEO_CHECKS_MAX_AUDIO_MIXES == MAX_AUDIO_MIXES, "MAX_AUDIO_MIXES");
_Static_assert(OBS_OUTPUT_VIDEO_CHECKS_MAX_VIDEO_ENCODERS == MAX_OUTPUT_VIDEO_ENCODERS, "MAX_OUTPUT_VIDEO_ENCODERS");
_Static_assert(OBS_OUTPUT_VIDEO_CHECKS_MAX_AUDIO_ENCODERS == MAX_OUTPUT_AUDIO_ENCODERS, "MAX_OUTPUT_AUDIO_ENCODERS");

static bool can_begin_data_capture(const struct obs_output *output)
{
	struct obs_output_capture_presence presence = {
		.flags = output->info.flags,
		.video = output->video != NULL,
		.audio = output->audio != NULL,
		.service = output->service != NULL,
	};

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (output->video_encoders[i])
			presence.video_encoders |= (uint32_t)1 << i;
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (output->audio_encoders[i])
			presence.audio_encoders |= (uint32_t)1 << i;
	}

	return obs_output_capture_ready(&presence);
}

static inline struct audio_convert_info *get_audio_conversion(struct obs_output *output)
{
	return output->audio_conversion_set ? &output->audio_conversion : NULL;
}

bool obs_output_interleave_first_audio_encoder_index(const obs_output_t *output, size_t *index)
{
	return get_first_audio_encoder_index(output, index);
}

bool obs_output_interleave_first_video_encoder_index(const obs_output_t *output, size_t *index)
{
	return get_first_video_encoder_index(output, index);
}

bool obs_output_interleave_add_caption(obs_output_t *output, struct encoder_packet *out)
{
	return add_caption(output, out);
}

/* The constants obs-output-raw-audio.h copies. */
_Static_assert(OBS_OUTPUT_RAW_AUDIO_FLAG_VIDEO == OBS_OUTPUT_VIDEO, "OBS_OUTPUT_VIDEO");
_Static_assert(OBS_OUTPUT_RAW_AUDIO_FRAMES == AUDIO_OUTPUT_FRAMES, "AUDIO_OUTPUT_FRAMES");

static inline void signal_start(struct obs_output *output)
{
	do_output_signal(output, "start");
}

static inline void signal_reconnect_success(struct obs_output *output)
{
	do_output_signal(output, "reconnect_success");
}

/* The codes obs-output-reconnect.h copies. */
_Static_assert(OBS_OUTPUT_RECONNECT_SUCCESS == OBS_OUTPUT_SUCCESS, "OBS_OUTPUT_SUCCESS");
_Static_assert(OBS_OUTPUT_RECONNECT_DISCONNECTED == OBS_OUTPUT_DISCONNECTED, "OBS_OUTPUT_DISCONNECTED");

/* The capture the failure ended still ends on its own thread, which stops
 * the encoders and deactivates the service; the output counts as active
 * until that thread returns, so obs_output_can_begin_data_capture() refuses
 * the output's start before then, and nothing would try again: the output
 * stayed reconnecting for good when its encoders took longer to stop than
 * the retry delay (upstream obs-studio#14326). Wait for it, a step at a time
 * so that a stop (which signals the event, then joins this thread) is not
 * held up. False when the output is stopped meanwhile. */
static bool reconnect_wait_capture_end(struct obs_output *output)
{
	while (data_capture_ending(output)) {
		if (os_event_timedwait(output->reconnect_stop_event, 10) != ETIMEDOUT)
			return false;
	}
	return true;
}

/* reconnect_thread_active is set by output_reconnect() before it creates the
 * thread, not by the thread: a stop that came in between found it clear and
 * skipped the join (#6503). */
static void *reconnect_thread(void *param)
{
	struct obs_output *output = param;
	bool stopped;

	if (os_event_timedwait(output->reconnect_stop_event, output->reconnect_retry_cur_msec) == ETIMEDOUT &&
	    reconnect_wait_capture_end(output))
		obs_output_actual_start(output);

	stopped = os_event_try(output->reconnect_stop_event) != EAGAIN;
	if (stopped)
		os_atomic_set_bool(&output->reconnecting, false);

	/* A failed attempt (an output whose connect thread signals the
	 * disconnect before its start returns) may already have started the
	 * next reconnect thread: output->reconnect_thread names that one now,
	 * and reconnect_thread_active is its flag, which a stop needs to join
	 * it. Clear the flag only while this is still the current thread
	 * (#6503). */
	if (pthread_equal(output->reconnect_thread, pthread_self()))
		output->reconnect_thread_active = false;

	/* Detach this thread itself, never output->reconnect_thread, which may
	 * name the next one (#6503); a stop joins it instead. Last, so a stop
	 * that comes after the flag is cleared finds nothing to join, and
	 * nothing below touches the output. */
	if (!stopped)
		pthread_detach(pthread_self());
	return NULL;
}
