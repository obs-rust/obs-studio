#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool reconnecting(const struct obs_output *output);
static inline bool stopping(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static inline bool delay_capturing(const struct obs_output *output);
static inline bool data_active(struct obs_output *output);
static inline void signal_stop(struct obs_output *output);

void obs_output_actual_stop(obs_output_t *output, bool force, uint64_t ts)
{
	const bool was_stopping = stopping(output);
	bool was_reconnecting = false;
	struct obs_output_stop_plan plan;

	if (was_stopping && !force)
		return;

	obs_output_pause(output, false);

	os_event_reset(output->stopping_event);

	was_reconnecting = reconnecting(output) && !delay_active(output);
	if (reconnecting(output)) {
		os_event_signal(output->reconnect_stop_event);
		if (output->reconnect_thread_active)
			pthread_join(output->reconnect_thread, NULL);
	}

	/* The route and whether the plugin's stop runs. The stopping event is
	 * the one read before its reset, so the refusal keeps its place; the
	 * delay flags are the values the forced stop and info.stop see. */
	plan = obs_output_stop_plan(was_stopping, force, active(output), data_active(output), delay_active(output),
				    delay_capturing(output), os_atomic_load_bool(&output->delivered_packet),
				    was_reconnecting, obs_output_stop_encoded(output->info.flags),
				    output->context.data != NULL);

	if (plan.end_delay) {
		os_atomic_set_bool(&output->delay_active, false);
		os_atomic_set_bool(&output->delay_capturing, false);
		output->stop_code = OBS_OUTPUT_SUCCESS;
		obs_output_end_data_capture(output);
		os_event_signal(output->stopping_event);
	}

	if (output->context.data && plan.call_stop) {
		output->info.stop(output->context.data, ts);

		/* Ask again on the state the plugin's stop left: it may have ended
		 * the capture or signalled the stop itself (#3739, #3799). `force`
		 * and the delay-capturing flag are pinned so the plan reports the
		 * branch where info.stop ran; its route fields are not used. */
		plan = obs_output_stop_plan(stopping(output), true, active(output), data_active(output),
					    delay_active(output), true, os_atomic_load_bool(&output->delivered_packet),
					    was_reconnecting, obs_output_stop_encoded(output->info.flags), true);

		/* An encoded output that never got a packet cannot finish a stop
		 * that waits for its next packet (ffmpeg_muxer): its encoders may
		 * never produce one, and obs_output_destroy() would wait forever
		 * (#3739). End the capture here; a later end from the output is
		 * ignored. Only while the capture still runs: a second stop of
		 * the same output (obs_output_destroy() of an output that still
		 * counts as active while its end thread runs) would otherwise
		 * send the stop signal again, and a handler that frees its data
		 * on the first one (source-record before 0.5.0) runs on freed
		 * data (#3799). */
		if (plan.end_capture)
			obs_output_end_data_capture(output);

		/* Stopped while it waited to reconnect: its data capture ended
		 * with the failure, so a stop that waits for its next packet
		 * (ffmpeg_muxer) gets none and never ends, and
		 * obs_output_destroy() would wait forever (#3739). Finish the
		 * stop as for a delayed output, unless the output's stop did
		 * (rtmp_output signals its own stop when it is not active). */
		if (plan.reconnect_finish) {
			output->stop_code = OBS_OUTPUT_SUCCESS;
			signal_stop(output);
			os_event_signal(output->stopping_event);
		}

	} else if (plan.reconnect_finish) {
		output->stop_code = OBS_OUTPUT_SUCCESS;
		signal_stop(output);
		os_event_signal(output->stopping_event);
	}

	os_atomic_set_bool(&output->starting, false);

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		struct caption_track_data *ctrack = output->caption_tracks[i];
		if (!ctrack) {
			continue;
		}
		pthread_mutex_lock(&ctrack->caption_mutex);
		while (ctrack->caption_head) {
			ctrack->caption_tail = ctrack->caption_head->next;
			bfree(ctrack->caption_head);
			ctrack->caption_head = ctrack->caption_tail;
		}
		pthread_mutex_unlock(&ctrack->caption_mutex);
	}

	da_clear(output->keyframe_group_tracking);
}
