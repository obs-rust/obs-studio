#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool reconnecting(const struct obs_output *output);
static inline bool stopping(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static inline bool delay_capturing(const struct obs_output *output);
static inline bool data_active(struct obs_output *output);
static inline void signal_stop(struct obs_output *output);
static inline void join_end_data_capture_thread(struct obs_output *output);

/* Defined by obs-output-actual-stop-fields.c.h in core-output. */
bool obs_output_actual_stop_entry_waits_for_video(obs_output_t *output);

/* Defined by obs-output-reconnect-thread-fields.c.h in core-output. */
void obs_output_reconnect_thread_wait_current(obs_output_t *output);

/* One stop, on the stopping event as the caller read it (was_stopping). The
 * event is reset only when that read found it signalled: a stop still in
 * progress leaves it reset until its end signals it, so resetting it again
 * does nothing, except when that end lands between the read and the reset
 * (the end-capture thread does not take stop_state): the reset then undoes
 * the end's signal, and nothing signals it again, so a wait on it blocks
 * forever (#7577). */
static void actual_stop_seen(obs_output_t *output, bool force, uint64_t ts, bool was_stopping)
{
	bool was_reconnecting = false;
	struct obs_output_stop_plan plan;

	if (was_stopping && !force)
		return;

	obs_output_pause(output, false);

	/* The reconnect wait is stopped and its thread waited for before the
	 * reset: a retry that already left its capture wait starts the output
	 * next, and that start first waits on the stopping event. Reset before
	 * the wait, nothing would signal it, and the wait would never return
	 * (#7577). A wait, not a join: the thread releases itself (#7653). */
	was_reconnecting = reconnecting(output) && !delay_active(output);
	if (reconnecting(output)) {
		os_event_signal(output->reconnect_stop_event);
		obs_output_reconnect_thread_wait_current(output);
	}

	if (!was_stopping)
		os_event_reset(output->stopping_event);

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
		 * data (#3799). Not if only the video is missing: its encoder
		 * still fills its lookahead, and the recording would be lost
		 * (#8296). A forced stop does not wait for that. */
		if (plan.end_capture && (force || !obs_output_actual_stop_entry_waits_for_video(output)))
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

static void actual_stop_once(obs_output_t *output, bool force, uint64_t ts)
{
	actual_stop_seen(output, force, ts, stopping(output));
}

/* Ends a stop that holds the output's stop_state: true when a forced stop
 * came in while it ran, which the caller then runs, still holding it. One
 * exchange decides, so a forced stop that comes in later finds the state
 * clear and takes it itself (obs_output_actual_stop()). When this returns
 * false, the exchange that cleared the state was the stop's last access to
 * the output: obs_output_destroy() may free it from then on (#7032). */
static bool stop_end(obs_output_t *output)
{
	long state = os_atomic_load_long(&output->stop_state);
	for (;;) {
		long next = (state & OBS_OUTPUT_STOP_FORCED_PENDING) ? OBS_OUTPUT_STOP_RUNNING : 0;
		if (os_atomic_compare_exchange_long(&output->stop_state, &state, next))
			return next != 0;
	}
}

/* Ends the stop this thread holds, running each forced stop that came in
 * meanwhile while the output still has something to end. The stop runs on
 * the stopping event this look read, so an end that lands after the look is
 * not undone (#7577). */
static void run_pending_stops(obs_output_t *output)
{
	while (stop_end(output)) {
		const bool was_stopping = stopping(output);
		if (was_stopping || active(output))
			actual_stop_seen(output, true, 0, was_stopping);
	}
}

/* One stop of an output at a time (#6491). An encoder error force-stops its
 * outputs from the encode thread (full_stop()) while a stop from the UI, a
 * script or obs-websocket may be running here, and two stops at once ran
 * the plugin's stop twice and freed the keyframe tracking twice. A second
 * unforced stop returns: one is running. A forced one marks itself pending
 * and returns, and the running stop runs it next, as if it had come a moment
 * later. Nothing waits, so no lock order with the encoder's outputs_mutex,
 * which full_stop() holds. A pending forced stop runs only while the output
 * still has something to end: it is still stopping, or still active. Once the
 * stop before it finished (the stopping event is signalled and the end-capture
 * thread cleared active before it signalled), running it would reset the
 * stopping event with nothing to signal it again, so obs_output_destroy()
 * would wait forever (#6678). A delayed output's end of capture that keeps
 * the delay for a restart signals the stopping event while the output is
 * still active: the pending forced stop ends the delay there (#6682). */
void obs_output_actual_stop(obs_output_t *output, bool force, uint64_t ts)
{
	if (os_atomic_compare_swap_long(&output->stop_state, 0, OBS_OUTPUT_STOP_RUNNING)) {
		actual_stop_once(output, force, ts);
	} else {
		if (!force)
			return;
		/* Marked for the running stop; when that stop ended before the
		 * mark, the mark takes the state, and the pending stop runs
		 * here. */
		if (os_atomic_exchange_long(&output->stop_state,
					    OBS_OUTPUT_STOP_RUNNING | OBS_OUTPUT_STOP_FORCED_PENDING) != 0)
			return;
	}

	run_pending_stops(output);
}

/* The forced stop obs_shutdown() gives an output still alive before it stops
 * video and audio (#7577). As obs_output_actual_stop(output, true, 0), except
 * that it waits for a stop already running to end instead of leaving itself
 * to that stop, and that before each look (its own stop's, then each forced
 * stop that came in while it ran) it joins the end-capture thread of the stop
 * before it. A delayed output's end signals the stopping event before its
 * thread clears active and signals it again: after the join the look reads
 * where that end left the output, so a stop never resets the event after its
 * last signal. Joining is safe here: obs_shutdown() holds no lock. A stop runs
 * only while the output still has something to end (stopping, active, or
 * waiting to reconnect), asked once the stop is taken (#6678), and runs on the
 * stopping event the look read, so an end that lands after the look is not
 * undone. */
void obs_output_shutdown_stop(obs_output_t *output)
{
	while (!os_atomic_compare_swap_long(&output->stop_state, 0, OBS_OUTPUT_STOP_RUNNING))
		os_sleep_ms(1);

	do {
		join_end_data_capture_thread(output);
		const bool was_stopping = stopping(output);
		if (was_stopping || active(output) || reconnecting(output))
			actual_stop_seen(output, true, 0, was_stopping);
	} while (stop_end(output));
}
