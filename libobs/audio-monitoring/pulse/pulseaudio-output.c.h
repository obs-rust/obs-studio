#include "build/libobs-ported-pulse-output.pch.h"

#define PULSE_DATA(voidptr) struct audio_monitor *data = voidptr;

_Static_assert(PULSEAUDIO_MONITOR_DO_NOT_SELF_MONITOR == OBS_SOURCE_DO_NOT_SELF_MONITOR,
	       "pulseaudio-monitor-steps.h copies OBS_SOURCE_DO_NOT_SELF_MONITOR");
#define blog(level, msg, ...) blog(level, "pulse-am: " msg, ##__VA_ARGS__)

/* The server went away (obs-rust/obs-studio#6146): its context failed, and
 * every monitoring stream and the sink subscription went with it. A failure
 * queues one reconnect pass, which resets every monitor; resetting rebuilds
 * the context. While the server is still down the new context fails too and
 * queues the next pass, each one waiting longer. */
#define SERVER_LOST_FIRST_DELAY_MS 250
#define SERVER_LOST_MAX_DELAY_MS 8000
#define SERVER_LOST_SLEEP_MS 50

/* The server ended one monitoring stream, or never let it start, while the
 * connection stayed up (obs-rust/obs-studio#4753). Connecting a stream only
 * sends the request, so this shows up later, when audio is written. The
 * failure queues one pass, which opens the failed streams again; a server that
 * refuses them is asked at most once per interval. */
#define STREAM_LOST_RETRY_NS 1000000000ULL
/* Attempts allowed when the monitoring device changes while a monitor is
 * being created (obs-rust/obs-studio#8045). */
#define PULSEAUDIO_MONITOR_CREATE_ATTEMPTS 8


static void sink_events_start(void);
static void on_stream_lost(void);
static void reopen_note(struct pulse_out_reopen **list, size_t *count, struct audio_monitor *monitor);
static void reopen_noted(struct pulse_out_reopen *list, size_t count, bool reset);

static uint64_t bytes_per_sec(const struct audio_monitor *data)
{
	return (uint64_t)pulse_out_bytes_per_frame(data) * pulse_out_samples_per_sec(data);
}

/* Drops what a stall left queued (see pulseaudio_monitor_backlog_excess()),
 * so monitoring catches up instead of staying behind for good. */
static void drop_backlog(struct audio_monitor *data)
{
	struct pulse_out_timing timing;
	if (!pulse_out_get_timing(data, &timing) || timing.write_index_corrupt || timing.read_index_corrupt)
		return;

	/* What the server holds: its read index is from the last timing
	 * update, so take off what it has played since. (The interpolated
	 * pa_stream_get_latency() runs ahead between updates with
	 * pipewire-pulse at large quanta.) */
	uint64_t queued = pulse_out_queued_bytes(timing.write_index, timing.read_index,
						 timing.playing ? timing.age_usec : 0, bytes_per_sec(data),
						 pulse_out_queued_size(data));

	/* The server may have raised the buffer we asked for (a large
	 * quantum). */
	uint32_t tlength = timing.has_attr && timing.attr_tlength > pulse_out_attr_tlength(data)
				   ? timing.attr_tlength
				   : pulse_out_attr_tlength(data);

	uint64_t excess = pulse_out_backlog_excess(data, pulse_out_now_ns(),
						   pulse_out_mul_div(queued, 1000000ULL, bytes_per_sec(data)),
						   pulse_out_mul_div(tlength, 1000000ULL, bytes_per_sec(data)));
	if (!excess)
		return;

	struct pulseaudio_monitor_drop drop = pulse_out_drop_split(
		excess, bytes_per_sec(data), pulse_out_bytes_per_frame(data), pulse_out_queued_size(data));
	pulse_out_deque_pop(data, NULL, drop.unwritten);
	pulse_out_add_rewind(data, drop.rewind);

	pulse_out_log_dropped(pulse_out_device(data), pulse_out_mul_div(queued, 1000ULL, bytes_per_sec(data)),
			      excess / 1000);
}

static void do_stream_write(void *param)
{
	PULSE_DATA(param);

	pulse_out_context_lock();
	pulse_out_playback_lock(data);

	if (pulse_out_grow(pulse_out_queued_size(data), pulse_out_attr_tlength(data))) {
		pulse_out_grow_buffer_attr(data);
		pulse_out_set_buffer_attr(data);
	}

	int32_t corked = pulse_out_stream_is_corked(data);
	if (corked < 0 && pulse_out_stream_failed(data)) {
		/* Nothing plays this audio any more. */
		pulse_out_deque_pop(data, NULL, pulse_out_queued_size(data));
		on_stream_lost();
		goto finish;
	}

	if (corked) {
		if (pulse_out_uncork(pulse_out_queued_size(data), pulse_out_attr_tlength(data))) {
			pulse_out_stream_cork(data, 0);
		} else {
			goto finish;
		}
	}

	drop_backlog(data);

	while (pulse_out_write_more(pulse_out_queued_size(data))) {
		struct pulse_out_write *write = pulse_out_begin_write(data, pulse_out_queued_size(data));
		if (!write)
			goto finish;

		size_t bytesToFill = pulse_out_write_bytes(write);
		if (pulse_out_write_short(bytesToFill, pulse_out_queued_size(data))) {
			pulse_out_cancel_write(write);
			pulse_out_free_write(write);
			goto finish;
		}

		pulse_out_write_data(write, bytesToFill);
		pulse_out_free_write(write);
	}

finish:
	pulse_out_playback_unlock(data);
	pulse_out_context_unlock();
}

static void on_audio_playback(void *param, obs_source_t *source, const struct audio_data *audio_data, bool muted)
{
	UNUSED_PARAMETER(muted);

	struct audio_monitor *monitor = param;
	struct pulse_out_playback *playback = pulse_out_playback_create(monitor);
	float vol = pulse_out_user_volume(source);
	size_t bytes;

	if (!pulse_out_playback_try_lock(monitor)) {
		pulse_out_playback_destroy(playback);
		return;
	}

	if (pulse_out_playback_idle(pulse_out_activate_refs(source)))
		goto unlock;

	if (!pulse_out_resample(playback, audio_data))
		goto unlock;

	uint32_t resample_frames = pulse_out_playback_frames(playback);

	bytes = pulse_out_playback_bytes(pulse_out_bytes_per_frame(monitor), resample_frames);

	if (pulse_out_needs_volume(vol)) {
		pulse_out_playback_volume(playback, vol);
	}

	pulse_out_playback_push(playback, bytes);
	pulse_out_count_packet(monitor, resample_frames);

unlock:
	pulse_out_playback_unlock(monitor);
	pulse_out_playback_destroy(playback);
	do_stream_write(param);
}

static void pulseaudio_server_info(pa_context *c, const pa_server_info *i, void *userdata)
{
	UNUSED_PARAMETER(c);
	UNUSED_PARAMETER(userdata);

	pulse_out_log_server(pulse_out_server_name(i), pulse_out_server_version(i));

	pulse_out_context_signal();
}

static void pulseaudio_sink_info(pa_context *c, const pa_sink_info *i, int eol, void *userdata)
{
	UNUSED_PARAMETER(c);
	PULSE_DATA(userdata);
	switch (pulse_out_sink_result(eol)) {
	case PULSEAUDIO_MONITOR_SINK_ERROR:
		pulse_out_set_format(data, PA_SAMPLE_INVALID);
		goto skip;
	case PULSEAUDIO_MONITOR_SINK_END:
		goto skip;
	case PULSEAUDIO_MONITOR_SINK_INFO:
		break;
	}

	pulse_out_log_sink_format(pulse_out_sample_format_name(pulse_out_sink_info_format(i)),
				  pulse_out_sink_info_rate(i), pulse_out_sink_info_channels(i));

	int32_t format = pulse_out_sink_format(pulse_out_sink_info_format(i));
	if (format != pulse_out_sink_info_format(i)) {
		pulse_out_log_format_unsupported(pulse_out_sample_format_name(pulse_out_sink_info_format(i)),
						 pulse_out_sample_format_name(format));
	}

	uint8_t channels = pulse_out_sink_channels(pulse_out_sink_info_channels(i));
	if (channels != pulse_out_sink_info_channels(i)) {
		pulse_out_log_channels_unsupported(pulse_out_sink_info_channels(i), channels);
	}

	pulse_out_set_format(data, format);
	pulse_out_set_sink_fields(data, pulse_out_sink_info_index(i), pulse_out_sink_info_rate(i), channels);
skip:
	pulse_out_context_signal();
}

static void pulseaudio_stop_playback(struct audio_monitor *monitor)
{
	if (pulse_out_stream(monitor)) {
		/* Stop the stream. One the server is still creating cannot be
		 * stopped yet: it would stay on the server with no owner. */
		pulse_out_context_lock();
		if (!pulse_out_stream_disconnect(monitor))
			pulse_out_stream_disconnect_when_ready(monitor);
		pulse_out_context_unlock();

		/* Remove the callbacks, to ensure we no longer try to do anything
		 * with this stream object */
		pulse_out_stream_clear_write_callback(monitor);

		/* Unreference the stream and drop it. PA will free it when it can. */
		pulse_out_context_lock();
		pulse_out_stream_unref(monitor);
		pulse_out_context_unlock();
		pulse_out_set_stream(monitor, NULL);
	}

	pulse_out_log_stopped(pulse_out_device(monitor));
	pulse_out_log_counts(pulse_out_packets(monitor), pulse_out_frames(monitor));

	pulse_out_clear_counts(monitor);
}

static bool audio_monitor_init_with_id(struct audio_monitor *monitor, obs_source_t *source,
				       const char *id)
{
	pulse_out_init_mutex(monitor);

	pulse_out_set_source(monitor, source);

	if (!pulse_out_has_device(id))
		return false;

	if (pulse_out_self_monitor_check(pulse_out_source_output_flags(source))) {
		obs_data_t *s = pulse_out_source_settings(source);
		const char *s_dev_id = pulse_out_settings_device_id(s);
		bool match = pulse_out_devices_match(s_dev_id, id);
		pulse_out_release_settings(s);

		if (match) {
			pulse_out_set_ignore(monitor, true);
			pulse_out_log_feedback(s_dev_id);
			return true;
		}
	}

	pulse_out_init_context();

	if (pulse_out_is_default(id))
		pulse_out_set_default_device(monitor);
	else
		pulse_out_set_device(monitor, pulse_out_strdup(id));

	if (!pulse_out_device(monitor))
		return false;

	if (pulse_out_get_server_info(monitor, pulseaudio_server_info) < 0) {
		pulse_out_log_no_server_info();
		return false;
	}

	if (pulse_out_get_sink_info(monitor, pulse_out_device(monitor), pulseaudio_sink_info) < 0) {
		pulse_out_log_no_sink_info();
		return false;
	}
	if (pulse_out_fallback_sink(pulse_out_format(monitor), id)) {
		pulse_out_log_fallback(pulse_out_device(monitor));
		pulse_out_free_device(monitor);
		pulse_out_set_default_device(monitor);
		pulse_out_set_fallback(monitor, true);
		if (!pulse_out_sink_named(pulse_out_device(monitor)) ||
		    pulse_out_get_sink_info(monitor, pulse_out_device(monitor), pulseaudio_sink_info) < 0) {
			pulse_out_log_no_sink_info();
			return false;
		}
	}
	if (pulse_out_format_invalid(pulse_out_format(monitor))) {
		pulse_out_log_invalid_source_info();
		return false;
	}

	if (!pulse_out_sample_spec_valid(monitor)) {
		pulse_out_log_invalid_spec();
		return false;
	}

	if (!pulse_out_create_resampler(monitor)) {
		pulse_out_log_resampler_failed(__func__);
		return false;
	}

	pulse_out_set_speakers(monitor);
	pulse_out_set_frame_size(monitor);

	if (!pulse_out_create_stream(monitor)) {
		pulse_out_log_no_stream();
		return false;
	}

	pulse_out_prepare_attr(monitor);

	if (pulse_out_connect_playback(monitor, pulse_out_device(monitor), pulse_out_fallback(monitor), id) < 0) {
		pulseaudio_stop_playback(monitor);
		pulse_out_log_no_connect();
		return false;
	}

	sink_events_start();
	pulse_out_log_started(pulse_out_device(monitor), pulse_out_fallback(monitor));
	return true;
}

static bool audio_monitor_init(struct audio_monitor *monitor, obs_source_t *source)
{
	char *id = pulse_out_copy_monitoring_device_id();
	bool ok = audio_monitor_init_with_id(monitor, source, id);
	pulse_out_free_string(id);
	return ok;
}

static void handle_sink_event(void *param)
{
	struct sink_event *ev = param;
	struct pulse_out_reopen *reopens = NULL;
	size_t count = 0;

	pulse_out_monitors_lock();
	for (size_t i = 0; i < pulse_out_monitor_count(); i++) {
		struct audio_monitor *monitor = pulse_out_monitor_at(i);
		if (pulse_out_ignore(monitor))
			continue;

		/* The chosen sink went away: the stream cannot move, so reopen
		 * it on the default sink. A sink appeared while on the fallback:
		 * it may be the chosen one, so try it again. */
		uint32_t sink_idx = pulse_out_stream(monitor) ? pulse_out_sink_idx(monitor) : PA_INVALID_INDEX;
		if (pulse_out_reset_on_sink_event(pulse_out_event_type(ev), pulse_out_event_index(ev), sink_idx,
						  pulse_out_fallback(monitor)))
			reopen_note(&reopens, &count, monitor);
	}
	pulse_out_monitors_unlock();

	reopen_noted(reopens, count, true);
	pulse_out_free_event(ev);
}

static void on_sink_event(pa_context *c, pa_subscription_event_type_t t, uint32_t idx, void *userdata)
{
	UNUSED_PARAMETER(c);
	UNUSED_PARAMETER(userdata);

	if (!pulse_out_event_queued(t))
		return;

	pulse_out_sink_lock();
	if (pulse_out_has_queue()) {
		struct sink_event *ev = pulse_out_event_new(t, idx);
		pulse_out_queue_task(PULSE_OUT_TASK_SINK_EVENT, ev, handle_sink_event);
	}
	pulse_out_sink_unlock();
}

static bool sink_events_stopped(void)
{
	pulse_out_sink_lock();
	bool stopped = !pulse_out_has_queue();
	pulse_out_sink_unlock();
	return stopped;
}

/* Runs on the sink event queue. */
static void handle_server_lost(void *param)
{
	UNUSED_PARAMETER(param);

	/* Short sleeps, so that stopping the queue does not wait for the delay. */
	for (uint32_t waited = 0; waited < pulse_out_server_lost_delay(); waited += SERVER_LOST_SLEEP_MS) {
		if (sink_events_stopped())
			return;
		pulse_out_sleep_ms(SERVER_LOST_SLEEP_MS);
	}
	if (sink_events_stopped())
		return;

	pulse_out_sink_lock();
	pulse_out_set_server_lost_queued(false);
	pulse_out_sink_unlock();

	pulse_out_log_server_lost();
	pulse_out_reset_audio_monitoring();

	if (pulse_out_context_good()) {
		pulse_out_set_server_lost_delay(SERVER_LOST_FIRST_DELAY_MS);
	} else {
		uint32_t delay = pulse_out_server_lost_delay() * 2;
		if (delay > SERVER_LOST_MAX_DELAY_MS)
			delay = SERVER_LOST_MAX_DELAY_MS;
		pulse_out_set_server_lost_delay(delay);
	}
}

static void on_context_failed(void)
{
	pulse_out_sink_lock();
	if (pulse_out_has_queue() && !pulse_out_server_lost_queued()) {
		pulse_out_set_server_lost_queued(true);
		pulse_out_queue_task(PULSE_OUT_TASK_SERVER_LOST, NULL, handle_server_lost);
	}
	pulse_out_sink_unlock();
}

/* Runs on the sink event queue. */
static void handle_stream_lost(void *param)
{
	UNUSED_PARAMETER(param);

	/* A lost server takes every stream with it: handle_server_lost()'s. */
	if (!pulse_out_context_good())
		return;

	struct pulse_out_reopen *reopens = NULL;
	size_t count = 0;
	pulse_out_monitors_lock();
	for (size_t i = 0; i < pulse_out_monitor_count(); i++) {
		struct audio_monitor *monitor = pulse_out_monitor_at(i);
		if (pulse_out_ignore(monitor) || !pulse_out_stream(monitor))
			continue;

		pulse_out_context_lock();
		bool failed = pulse_out_stream_failed(monitor);
		pulse_out_context_unlock();
		if (!failed)
			continue;

		/* Without a replacement the monitor stays as it is, and its
		 * next audio asks for another pass. */
		pulse_out_log_stream_lost(pulse_out_device(monitor));
		reopen_note(&reopens, &count, monitor);
	}
	pulse_out_monitors_unlock();

	reopen_noted(reopens, count, false);
}

/* Called with the context locked. */
static void on_stream_lost(void)
{
	pulse_out_sink_lock();
	uint64_t now = pulse_out_now_ns();
	if (pulse_out_has_queue() && now >= pulse_out_stream_lost_retry()) {
		pulse_out_set_stream_lost_retry(now + STREAM_LOST_RETRY_NS);
		pulse_out_queue_task(PULSE_OUT_TASK_STREAM_LOST, NULL, handle_stream_lost);
	}
	pulse_out_sink_unlock();
}

static void sink_events_create_queue(void)
{
	pulse_out_sink_lock();
	if (!pulse_out_has_queue())
		pulse_out_create_queue();
	pulse_out_sink_unlock();
}

static void sink_events_start(void)
{
	sink_events_create_queue();

	pulse_out_set_failed_callback(on_context_failed);
	pulse_out_subscribe_sinks(on_sink_event);
}

/* The caller destroys the queue, without the monitors lock: its tasks take it. */
static os_task_queue_t *sink_events_take_queue(void)
{
	pulse_out_sink_lock();
	os_task_queue_t *queue = pulse_out_take_queue();
	/* A pass that never ran must not keep the next queue from getting one. */
	pulse_out_set_server_lost_queued(false);
	pulse_out_set_server_lost_delay(SERVER_LOST_FIRST_DELAY_MS);
	pulse_out_set_stream_lost_retry(0);
	pulse_out_sink_unlock();
	return queue;
}

static void audio_monitor_init_final(struct audio_monitor *monitor)
{
	if (pulse_out_ignore(monitor))
		return;

	pulse_out_add_capture_callback(monitor, on_audio_playback);
}

static inline void audio_monitor_free(struct audio_monitor *monitor)
{
	if (pulse_out_ignore(monitor))
		return;

	if (pulse_out_source(monitor))
		pulse_out_remove_capture_callback(monitor, on_audio_playback);

	pulse_out_resampler_destroy(pulse_out_resampler(monitor));
	pulse_out_deque_free(monitor);

	if (pulse_out_stream(monitor))
		pulseaudio_stop_playback(monitor);
	pulse_out_unref_context();

	pulse_out_free_device(monitor);
}

/* Whether this opening of the monitor is still on the list. With the
 * monitors' lock held. */
static bool monitor_listed(const struct audio_monitor *monitor, long opening)
{
	for (size_t i = 0; i < pulse_out_monitor_count(); i++) {
		if (pulse_out_monitor_at(i) == monitor)
			return pulse_out_opening(monitor) == opening;
	}
	return false;
}

/* With the monitors' lock held: notes a listed monitor, to open it again once
 * the lock is released. A source on its way out is not noted: its monitor goes
 * with it. */
static void reopen_note(struct pulse_out_reopen **list, size_t *count, struct audio_monitor *monitor)
{
	obs_source_t *source = pulse_out_source_get_ref(pulse_out_source(monitor));
	if (!source)
		return;
	*list = pulse_out_reopens_resize(*list, *count + 1);
	(*list)[(*count)++] = (struct pulse_out_reopen){monitor, pulse_out_opening(monitor), source};
}

/* A failed replacement must not leave a terminal stream's capture callback
 * active. The empty monitor owns no ref. */
static void stop_if_terminal(struct audio_monitor *monitor)
{
	if (!pulse_out_stream(monitor))
		return;

	uint32_t state = 0;
	pulse_out_context_lock();
	bool context_good = pulse_out_stream_context_state(monitor, &state) && pulse_out_context_state_good(state);
	pulse_out_context_unlock();

	if (!context_good) {
		obs_source_t *source = pulse_out_source(monitor);
		audio_monitor_free(monitor);
		pulse_out_mark_ignored(monitor, source);
	}
}

/* Opens the noted monitors again without the monitors' lock: the server may
 * not answer, and no other source could start or stop monitoring meanwhile
 * (obs-rust/obs-studio#7981). The new stream is installed only if the same
 * opening is still listed; otherwise the monitor was reset, stopped or freed
 * in between, and the new stream is closed. With `reset`, a failure stops a
 * monitor whose stream is terminal (stop_if_terminal()); without, the monitor
 * stays as it was. */
static void reopen_noted(struct pulse_out_reopen *list, size_t count, bool reset)
{
	for (size_t i = 0; i < count; i++) {
		struct audio_monitor *new_monitor = pulse_out_zero_monitor();
		bool opened = audio_monitor_init(new_monitor, list[i].source);

		pulse_out_monitors_lock();
		struct audio_monitor *monitor = list[i].monitor;
		bool listed = monitor_listed(monitor, list[i].opening);
		if (opened && listed) {
			audio_monitor_free(monitor);
			pulse_out_install_monitor(monitor, new_monitor);
			pulse_out_free_monitor(new_monitor);
			audio_monitor_init_final(monitor);
		} else {
			audio_monitor_free(new_monitor);
			pulse_out_free_monitor(new_monitor);
			if (listed && reset)
				stop_if_terminal(monitor);
		}
		pulse_out_monitors_unlock();

		pulse_out_source_release(list[i].source);
	}
	pulse_out_reopens_free(list);
}

/* No sink event reaches a monitor that is not listed yet, and the server opens
 * a stream for a missing sink on the default one without a word. So a monitor
 * that is listed now looks once whether the sink still has the index it was
 * opened for, and a fallback whether the chosen sink is back
 * (obs-rust/obs-studio#7931).
 *
 * Without the monitors' lock, since the server may not answer: until the lock
 * is taken again and the opening is found on the list, the monitor may be
 * reset or gone. */
static void reopen_if_sink_changed(struct audio_monitor *monitor, long opening, char *device, uint32_t opened_for)
{
	uint32_t index;
	bool changed = pulse_out_find_sink(device, &index) && index != opened_for;
	pulse_out_free_string(device);
	if (!changed)
		return;

	struct pulse_out_reopen *reopens = NULL;
	size_t count = 0;
	pulse_out_monitors_lock();
	if (monitor_listed(monitor, opening))
		reopen_note(&reopens, &count, monitor);
	pulse_out_monitors_unlock();

	reopen_noted(reopens, count, true);
}

struct audio_monitor *audio_monitor_create(obs_source_t *source)
{
	for (int attempt = 0; attempt < PULSEAUDIO_MONITOR_CREATE_ATTEMPTS; attempt++) {
		struct audio_monitor *monitor = pulse_out_zero_monitor();
		struct audio_monitor *out;
		char *id = pulse_out_copy_monitoring_device_id();

		if (!audio_monitor_init_with_id(monitor, source, id)) {
			bool changed = !pulse_out_device_id_is_current(id);
			audio_monitor_free(monitor);
			pulse_out_free_monitor(monitor);
			pulse_out_free_string(id);
			if (changed)
				continue;
			return NULL;
		}

		out = pulse_out_duplicate_monitor(monitor);
		pulse_out_free_monitor(monitor);

		pulse_out_monitors_lock();
		bool registered = pulse_out_register_monitor_if_current(out, id);
		char *device = NULL;
		uint32_t opened_for = PA_INVALID_INDEX;
		long opening = 0;
		if (registered) {
			/* The last monitor may have left with the queue since the stream
			 * was opened (obs-rust/obs-studio#7905). */
			if (!pulse_out_ignore(out)) {
				sink_events_create_queue();
				/* Before the lock is released: a reset adds the callback too. */
				audio_monitor_init_final(out);
				if (pulse_out_fallback(out)) {
					device = pulse_out_strdup(id);
				} else {
					device = pulse_out_strdup(pulse_out_device(out));
					opened_for = pulse_out_sink_idx(out);
				}
			}
			opening = pulse_out_opening(out);
		}
		pulse_out_monitors_unlock();
		pulse_out_free_string(id);

		if (!registered) {
			audio_monitor_free(out);
			pulse_out_free_monitor(out);
			continue;
		}

		if (device)
			reopen_if_sink_changed(out, opening, device, opened_for);
		return out;
	}
	return NULL;
}

/* The monitors obs_reset_audio_monitoring() asked to reset, with the
 * monitors' lock held. */
static struct pulse_out_reopen *reset_reopens;
static size_t reset_reopen_count;

/* With the monitors' lock held, as obs_reset_audio_monitoring() calls it: the
 * monitor is only noted. audio_monitor_reset_finish() opens it again once the
 * lock is released, since the server may not answer (obs-rust/obs-studio#7981).
 * It gets a new opening first, so a reopen still waiting from before (a sink
 * event, a lost stream, possibly for the old device) closes its stream
 * instead of installing it over the reset's. */
void audio_monitor_reset(struct audio_monitor *monitor)
{
	pulse_out_renumber(monitor);
	reopen_note(&reset_reopens, &reset_reopen_count, monitor);
}

/* Without the monitors' lock: opens the noted monitors again. One that was
 * stopped, reset or freed meanwhile gets its new stream closed; a failure is
 * handled as before, by stop_if_terminal(). */
void audio_monitor_reset_finish(void)
{
	pulse_out_monitors_lock();
	struct pulse_out_reopen *list = reset_reopens;
	size_t count = reset_reopen_count;
	reset_reopens = NULL;
	reset_reopen_count = 0;
	pulse_out_monitors_unlock();

	reopen_noted(list, count, true);
}

void audio_monitor_destroy(struct audio_monitor *monitor)
{
	if (monitor) {
		/* Off the list first: the sink event queue and
		 * obs_reset_audio_monitoring() reset every monitor on it, and
		 * would open this one again while it is being freed (#7711). */
		pulse_out_monitors_lock();
		pulse_out_unregister_monitor(monitor);
		bool last = pulse_out_last_monitor(pulse_out_monitor_count());
		/* Under the same lock as the count: a monitor registered after
		 * this must not lose its queue. */
		os_task_queue_t *queue = last ? sink_events_take_queue() : NULL;
		pulse_out_monitors_unlock();

		audio_monitor_free(monitor);

		if (last)
			pulse_out_destroy_queue(queue);

		pulse_out_free_monitor(monitor);
	}
}

/* File-local macros: keep them out of the next source of a unity build. */
#undef blog
#undef SERVER_LOST_FIRST_DELAY_MS
#undef SERVER_LOST_MAX_DELAY_MS
#undef SERVER_LOST_SLEEP_MS
#undef STREAM_LOST_RETRY_NS
#undef PULSEAUDIO_MONITOR_CREATE_ATTEMPTS

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef PULSE_DATA
