#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <setjmp.h>
#include <string.h>
#include <pthread.h>
#include <unistd.h>
#include <cmocka.h>

#include <pulse/pulseaudio.h>
#include <obs.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/threading.h>

/* obs-rust/obs-studio#7711: what audio monitoring does with its PulseAudio
 * streams when a monitor stops, or its device goes away, while other threads
 * are inside it. test_pulse_monitor_reset.c covers the same backend on one
 * thread.
 *
 * Only external libpulse calls are interposed; the monitor, its sink-event
 * queue and the capture callbacks are the real ones of libobs, in OFF and ON
 * modes. The mainloop lock below is a real recursive lock, as libpulse's is.
 * Every use of a stream after its last unref ends the test at once, because
 * libpulse would be using freed memory there. */

#define SOURCE_ID "pulse_teardown_source"
#define SINK_A "sink_a"
#define SINK_B "sink_b"
#define MAX_STREAMS 256
#define WAIT_NS 10000000000ULL

struct test_stream {
	char device[32];
	pa_stream_state_t state;
	pa_stream_notify_cb_t state_cb;
	void *state_userdata;
	unsigned disconnects;
	unsigned refused_disconnects;
	unsigned unrefs;
	unsigned writes;
};

struct test_sink {
	const char *name;
	uint32_t index;
	bool present;
};

static pthread_mutex_t mainloop_mutex;
static int fake_mainloop;
static int fake_context;
static int fake_operation;

static struct test_stream streams[MAX_STREAMS];
static volatile long streams_created;
static struct test_sink sinks[] = {{SINK_A, 1, true}, {SINK_B, 2, true}};
static uint32_t next_sink_index = 3;
static const char *default_sink = SINK_B;
static pa_stream_state_t new_stream_state = PA_STREAM_READY;
static pa_context_subscribe_cb_t subscribe_cb;
static void *subscribe_userdata;

/* A capture callback stops here, inside its write, until it is released. */
static volatile bool hold_write;
static os_event_t *write_held;
static os_event_t *write_release;

/* The next stream to end loses its sink right then: see
 * a_device_removed_while_stopping_opens_nothing(). */
static volatile bool unplug_on_stop;
static volatile bool nothing_may_open;
static _Thread_local bool stream_ended;
static void unplug_while_stopping(void);

/* Runs once at the same point, for the cases that turn monitoring on again. */
static void (*change_while_stopping)(void);

/* What happens to the first sink while the next stream is opened, after its
 * lookup and before the monitor is listed. No queue takes the event then. */
static void (*change_while_opening)(struct test_sink *sink);
static bool lookups_time_out;

/* The next lookup gets its answer from answer_hung_lookup(). */
static int hung_operation;
static bool hang_next_lookup;
static volatile bool lookup_hangs;
static pthread_cond_t lookup_answered = PTHREAD_COND_INITIALIZER;
static pa_sink_info_cb_t hung_cb;
static void *hung_userdata;

/* A second lookup that waits, answered by answer_held_lookup(): the next one
 * after hold_next_lookup is set, whatever hangs too. */
static int held_operation;
static bool hold_next_lookup;
static volatile bool lookup_held;
static pa_sink_info_cb_t held_cb;
static void *held_userdata;

static struct test_stream *use(const pa_stream *s, const char *call)
{
	struct test_stream *stream = (struct test_stream *)s;
	if (stream->unrefs) {
		fprintf(stderr, "%s on stream %zu after its last unref\n", call, (size_t)(stream - streams));
		_exit(1);
	}
	return stream;
}

/* ---- libpulse ---- */

pa_threaded_mainloop *pa_threaded_mainloop_new(void)
{
	return (pa_threaded_mainloop *)&fake_mainloop;
}
int pa_threaded_mainloop_start(pa_threaded_mainloop *m)
{
	UNUSED_PARAMETER(m);
	return 0;
}
void pa_threaded_mainloop_stop(pa_threaded_mainloop *m)
{
	UNUSED_PARAMETER(m);
}
void pa_threaded_mainloop_free(pa_threaded_mainloop *m)
{
	UNUSED_PARAMETER(m);
}
void pa_threaded_mainloop_lock(pa_threaded_mainloop *m)
{
	UNUSED_PARAMETER(m);
	pthread_mutex_lock(&mainloop_mutex);
}
void pa_threaded_mainloop_unlock(pa_threaded_mainloop *m)
{
	UNUSED_PARAMETER(m);
	pthread_mutex_unlock(&mainloop_mutex);
	if (stream_ended && change_while_stopping) {
		void (*change)(void) = change_while_stopping;
		stream_ended = false;
		change_while_stopping = NULL;
		change();
	}
	if (stream_ended && os_atomic_load_bool(&unplug_on_stop)) {
		stream_ended = false;
		os_atomic_set_bool(&unplug_on_stop, false);
		unplug_while_stopping();
	}
}
/* Every reply below but a hung lookup's is synchronous: nothing else waits. */
void pa_threaded_mainloop_wait(pa_threaded_mainloop *m)
{
	UNUSED_PARAMETER(m);
	if (os_atomic_load_bool(&lookup_hangs) || os_atomic_load_bool(&lookup_held)) {
		pthread_cond_wait(&lookup_answered, &mainloop_mutex);
		return;
	}
	fprintf(stderr, "waited for a reply that had already arrived\n");
	_exit(1);
}
/* Wakes a waiting lookup, which looks again whether it is answered. */
void pa_threaded_mainloop_signal(pa_threaded_mainloop *m, int wait_for_accept)
{
	UNUSED_PARAMETER(m);
	UNUSED_PARAMETER(wait_for_accept);
	pthread_cond_broadcast(&lookup_answered);
}
pa_mainloop_api *pa_threaded_mainloop_get_api(pa_threaded_mainloop *m)
{
	UNUSED_PARAMETER(m);
	return NULL;
}

pa_context *pa_context_new_with_proplist(pa_mainloop_api *api, const char *name, const pa_proplist *p)
{
	UNUSED_PARAMETER(api);
	UNUSED_PARAMETER(name);
	UNUSED_PARAMETER(p);
	return (pa_context *)&fake_context;
}
void pa_context_set_state_callback(pa_context *c, pa_context_notify_cb_t cb, void *userdata)
{
	UNUSED_PARAMETER(c);
	UNUSED_PARAMETER(cb);
	UNUSED_PARAMETER(userdata);
}
int pa_context_connect(pa_context *c, const char *server, pa_context_flags_t flags, const pa_spawn_api *api)
{
	UNUSED_PARAMETER(c);
	UNUSED_PARAMETER(server);
	UNUSED_PARAMETER(flags);
	UNUSED_PARAMETER(api);
	return 0;
}
void pa_context_disconnect(pa_context *c)
{
	UNUSED_PARAMETER(c);
}
void pa_context_unref(pa_context *c)
{
	UNUSED_PARAMETER(c);
}
pa_context_state_t pa_context_get_state(const pa_context *c)
{
	UNUSED_PARAMETER(c);
	return PA_CONTEXT_READY;
}

pa_operation_state_t pa_operation_get_state(const pa_operation *o)
{
	if (o == (const pa_operation *)&hung_operation && os_atomic_load_bool(&lookup_hangs))
		return PA_OPERATION_RUNNING;
	if (o == (const pa_operation *)&held_operation && os_atomic_load_bool(&lookup_held))
		return PA_OPERATION_RUNNING;
	return PA_OPERATION_DONE;
}
void pa_operation_unref(pa_operation *o)
{
	UNUSED_PARAMETER(o);
}

/* A cancelled lookup gets no answer: its callback would write to a caller
 * that has returned. */
static volatile bool lookup_cancelled;
void pa_operation_cancel(pa_operation *o)
{
	if (o == (pa_operation *)&hung_operation) {
		os_atomic_set_bool(&lookup_hangs, false);
		os_atomic_set_bool(&lookup_cancelled, true);
	}
	if (o == (pa_operation *)&held_operation)
		os_atomic_set_bool(&lookup_held, false);
}

pa_operation *pa_context_get_server_info(pa_context *c, pa_server_info_cb_t cb, void *userdata)
{
	pa_server_info info = {.default_sink_name = default_sink, .server_name = "test", .server_version = "1"};
	cb(c, &info, userdata);
	return (pa_operation *)&fake_operation;
}

int pa_context_errno(const pa_context *c)
{
	UNUSED_PARAMETER(c);
	return lookups_time_out ? PA_ERR_TIMEOUT : PA_ERR_NOENTITY;
}

pa_operation *pa_context_get_sink_info_by_name(pa_context *c, const char *name, pa_sink_info_cb_t cb, void *userdata)
{
	if (hold_next_lookup) {
		hold_next_lookup = false;
		held_cb = cb;
		held_userdata = userdata;
		os_atomic_set_bool(&lookup_held, true);
		return (pa_operation *)&held_operation;
	}
	if (hang_next_lookup) {
		hang_next_lookup = false;
		hung_cb = cb;
		hung_userdata = userdata;
		os_atomic_set_bool(&lookup_hangs, true);
		return (pa_operation *)&hung_operation;
	}
	for (size_t i = 0; !lookups_time_out && i < OBS_COUNTOF(sinks); i++) {
		if (sinks[i].present && strcmp(sinks[i].name, name) == 0) {
			pa_sink_info info = {.name = name,
					     .index = sinks[i].index,
					     .sample_spec = {PA_SAMPLE_FLOAT32LE, 48000, 2}};
			cb(c, &info, 0, userdata);
			cb(c, NULL, 1, userdata);
			return (pa_operation *)&fake_operation;
		}
	}
	cb(c, NULL, -1, userdata);
	return (pa_operation *)&fake_operation;
}

void pa_context_set_subscribe_callback(pa_context *c, pa_context_subscribe_cb_t cb, void *userdata)
{
	UNUSED_PARAMETER(c);
	subscribe_cb = cb;
	subscribe_userdata = userdata;
}
pa_operation *pa_context_subscribe(pa_context *c, pa_subscription_mask_t m, pa_context_success_cb_t cb, void *userdata)
{
	UNUSED_PARAMETER(c);
	UNUSED_PARAMETER(m);
	UNUSED_PARAMETER(cb);
	UNUSED_PARAMETER(userdata);
	return (pa_operation *)&fake_operation;
}

pa_stream *pa_stream_new_with_proplist(pa_context *c, const char *name, const pa_sample_spec *ss,
				       const pa_channel_map *map, pa_proplist *p)
{
	UNUSED_PARAMETER(c);
	UNUSED_PARAMETER(name);
	UNUSED_PARAMETER(ss);
	UNUSED_PARAMETER(map);
	UNUSED_PARAMETER(p);
	if (os_atomic_load_bool(&nothing_may_open)) {
		fprintf(stderr, "a stream was opened for a monitor that is being freed\n");
		_exit(1);
	}
	long index = os_atomic_inc_long(&streams_created) - 1;
	if (index >= MAX_STREAMS) {
		fprintf(stderr, "more than %d streams\n", MAX_STREAMS);
		_exit(1);
	}
	return (pa_stream *)&streams[index];
}
int pa_stream_connect_playback(pa_stream *s, const char *dev, const pa_buffer_attr *attr, pa_stream_flags_t flags,
			       const pa_cvolume *volume, pa_stream *sync_stream)
{
	UNUSED_PARAMETER(attr);
	UNUSED_PARAMETER(flags);
	UNUSED_PARAMETER(volume);
	UNUSED_PARAMETER(sync_stream);
	struct test_stream *stream = use(s, __func__);
	if (change_while_opening) {
		void (*change)(struct test_sink *) = change_while_opening;
		change_while_opening = NULL;
		change(&sinks[0]);
	}
	/* The server opens a stream for a sink it does not have on the default
	 * one, and says nothing (obs-rust/obs-studio#7931). */
	if (dev && strcmp(dev, sinks[0].name) == 0 && !sinks[0].present)
		dev = default_sink;
	snprintf(stream->device, sizeof(stream->device), "%s", dev ? dev : "");
	stream->state = new_stream_state;
	return 0;
}
void pa_stream_set_write_callback(pa_stream *s, pa_stream_request_cb_t cb, void *userdata)
{
	UNUSED_PARAMETER(cb);
	UNUSED_PARAMETER(userdata);
	use(s, __func__);
}
void pa_stream_set_state_callback(pa_stream *s, pa_stream_notify_cb_t cb, void *userdata)
{
	struct test_stream *stream = use(s, __func__);
	stream->state_cb = cb;
	stream->state_userdata = userdata;
}
/* The server's side of a stream: libpulse keeps its own reference to one that
 * is still being created, so this is no use after the last unref. */
pa_stream_state_t pa_stream_get_state(const pa_stream *s)
{
	return ((const struct test_stream *)s)->state;
}
pa_context *pa_stream_get_context(const pa_stream *s)
{
	use(s, __func__);
	return (pa_context *)&fake_context;
}
int pa_stream_disconnect(pa_stream *s)
{
	struct test_stream *stream = (struct test_stream *)s;
	if (stream->state != PA_STREAM_READY) {
		stream->refused_disconnects++;
		return -1;
	}
	stream->disconnects++;
	stream->state = PA_STREAM_TERMINATED;
	stream_ended = true;
	return 0;
}
void pa_stream_unref(pa_stream *s)
{
	use(s, __func__)->unrefs++;
}
int pa_stream_is_corked(const pa_stream *s)
{
	return use(s, __func__)->state == PA_STREAM_READY ? 0 : -1;
}
pa_operation *pa_stream_cork(pa_stream *s, int b, pa_stream_success_cb_t cb, void *userdata)
{
	UNUSED_PARAMETER(b);
	UNUSED_PARAMETER(cb);
	UNUSED_PARAMETER(userdata);
	use(s, __func__);
	return NULL;
}
pa_operation *pa_stream_set_buffer_attr(pa_stream *s, const pa_buffer_attr *attr, pa_stream_success_cb_t cb,
					void *userdata)
{
	UNUSED_PARAMETER(attr);
	UNUSED_PARAMETER(cb);
	UNUSED_PARAMETER(userdata);
	use(s, __func__);
	return NULL;
}
const pa_timing_info *pa_stream_get_timing_info(pa_stream *s)
{
	use(s, __func__);
	return NULL;
}
int pa_stream_begin_write(pa_stream *s, void **data, size_t *nbytes)
{
	static _Thread_local uint8_t buffer[1 << 16];
	use(s, __func__);
	if (os_atomic_load_bool(&hold_write)) {
		os_event_signal(write_held);
		os_event_wait(write_release);
	}
	use(s, __func__);
	*data = buffer;
	if (*nbytes > sizeof(buffer))
		*nbytes = sizeof(buffer);
	return 0;
}
int pa_stream_cancel_write(pa_stream *s)
{
	use(s, __func__);
	return 0;
}
int pa_stream_write(pa_stream *s, const void *data, size_t nbytes, pa_free_cb_t free_cb, int64_t offset,
		    pa_seek_mode_t seek)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(nbytes);
	UNUSED_PARAMETER(free_cb);
	UNUSED_PARAMETER(offset);
	UNUSED_PARAMETER(seek);
	use(s, __func__)->writes++;
	return 0;
}

/* ---- The server's own changes ---- */

static void sink_event(pa_subscription_event_type_t type, uint32_t index)
{
	pthread_mutex_lock(&mainloop_mutex);
	if (subscribe_cb)
		subscribe_cb((pa_context *)&fake_context, PA_SUBSCRIPTION_EVENT_SINK | type, index, subscribe_userdata);
	pthread_mutex_unlock(&mainloop_mutex);
}

static void unplug(struct test_sink *sink)
{
	pthread_mutex_lock(&mainloop_mutex);
	sink->present = false;
	pthread_mutex_unlock(&mainloop_mutex);
	sink_event(PA_SUBSCRIPTION_EVENT_REMOVE, sink->index);
}

static void plug(struct test_sink *sink)
{
	pthread_mutex_lock(&mainloop_mutex);
	sink->present = true;
	sink->index = next_sink_index++;
	pthread_mutex_unlock(&mainloop_mutex);
	sink_event(PA_SUBSCRIPTION_EVENT_NEW, sink->index);
}

/* Runs on the thread that stops the monitor, between the end of its stream and
 * the rest of the teardown, with the mainloop unlocked. The event queue gets
 * the time to act on the removal. */
static void unplug_while_stopping(void)
{
	os_atomic_set_bool(&nothing_may_open, true);
	unplug(&sinks[0]);
	usleep(500000);
}

/* The server has created the stream. */
static void stream_ready(struct test_stream *stream)
{
	pthread_mutex_lock(&mainloop_mutex);
	stream->state = PA_STREAM_READY;
	if (stream->state_cb)
		stream->state_cb((pa_stream *)stream, stream->state_userdata);
	pthread_mutex_unlock(&mainloop_mutex);
}

/* The one stream that is neither ended nor released; NULL if there is not
 * exactly one. */
static struct test_stream *live_stream(void)
{
	struct test_stream *live = NULL;
	unsigned count = 0;
	pthread_mutex_lock(&mainloop_mutex);
	long created = os_atomic_load_long(&streams_created);
	for (long i = 0; i < created; i++) {
		if (!streams[i].unrefs) {
			live = &streams[i];
			count++;
		}
	}
	pthread_mutex_unlock(&mainloop_mutex);
	return count == 1 ? live : NULL;
}

static struct test_stream *wait_for_stream_on(const char *device)
{
	uint64_t start = os_gettime_ns();
	do {
		struct test_stream *stream = live_stream();
		if (stream && strcmp(stream->device, device) == 0)
			return stream;
		usleep(1000);
	} while (os_gettime_ns() - start < WAIT_NS);
	struct test_stream *stream = live_stream();
	fprintf(stderr, "monitoring plays on '%s', expected '%s'\n", stream ? stream->device : "(not one stream)",
		device);
	fail();
	return NULL;
}

/* ---- The monitored source ---- */

static const char *source_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "monitor teardown source";
}

static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	return source;
}

static void source_destroy(void *unused)
{
	UNUSED_PARAMETER(unused);
}

static void send_audio(obs_source_t *source)
{
	static const float samples[480];
	struct obs_source_audio audio = {
		.data = {(const uint8_t *)samples, (const uint8_t *)samples},
		.frames = 480,
		.speakers = SPEAKERS_STEREO,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.samples_per_sec = 48000,
		.timestamp = os_gettime_ns(),
	};
	obs_source_output_audio(source, &audio);
}

static volatile bool stop_feeding;

static void *feed(void *source)
{
	while (!os_atomic_load_bool(&stop_feeding)) {
		send_audio(source);
		usleep(500);
	}
	return NULL;
}

static void *send_once(void *source)
{
	send_audio(source);
	return NULL;
}

static volatile bool monitoring_stopped;

static void *stop_monitoring(void *source)
{
	obs_source_set_monitoring_enabled(source, false);
	os_atomic_set_bool(&monitoring_stopped, true);
	return NULL;
}

static obs_source_t *source;

static int open_source(void **state)
{
	UNUSED_PARAMETER(state);
	memset(streams, 0, sizeof(streams));
	os_atomic_set_long(&streams_created, 0);
	new_stream_state = PA_STREAM_READY;
	change_while_opening = NULL;
	change_while_stopping = NULL;
	lookups_time_out = false;
	hang_next_lookup = false;
	hold_next_lookup = false;
	os_atomic_set_bool(&lookup_cancelled, false);
	sinks[0].present = sinks[1].present = true;
	default_sink = SINK_B;
	assert_true(obs_set_audio_monitoring_device("Sink A", SINK_A));
	source = obs_source_create_private(SOURCE_ID, "monitored", NULL);
	assert_non_null(source);
	obs_source_inc_active(source);
	return 0;
}

/* Every stream a case opened has ended, once, and was released, once. */
static int close_source(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_set_monitoring_enabled(source, false);
	obs_source_dec_active(source);
	obs_source_release(source);
	source = NULL;
	long created = os_atomic_load_long(&streams_created);
	for (long i = 0; i < created; i++) {
		if (streams[i].disconnects != 1 || streams[i].unrefs != 1) {
			fprintf(stderr, "stream %ld of %ld: %u disconnects, %u unrefs\n", i, created,
				streams[i].disconnects, streams[i].unrefs);
			return -1;
		}
	}
	return 0;
}

/* ---- Cases ---- */

static void stopping_waits_for_a_running_capture_callback(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_set_monitoring_enabled(source, true);
	struct test_stream *stream = wait_for_stream_on(SINK_A);

	os_event_reset(write_held);
	os_event_reset(write_release);
	os_atomic_set_bool(&hold_write, true);
	os_atomic_set_bool(&monitoring_stopped, false);
	pthread_t audio, stopper;
	assert_int_equal(pthread_create(&audio, NULL, send_once, source), 0);
	os_event_wait(write_held);

	assert_int_equal(pthread_create(&stopper, NULL, stop_monitoring, source), 0);
	/* Long enough for a stop that does not wait to be over. */
	usleep(200000);
	assert_false(os_atomic_load_bool(&monitoring_stopped));
	assert_int_equal(stream->disconnects, 0);
	assert_int_equal(stream->unrefs, 0);

	os_atomic_set_bool(&hold_write, false);
	os_event_signal(write_release);
	pthread_join(audio, NULL);
	pthread_join(stopper, NULL);
	/* The callback finished its write before the stream ended. */
	assert_int_equal(stream->writes, 1);
	assert_int_equal(stream->disconnects, 1);
	assert_int_equal(stream->unrefs, 1);

	/* And no later audio reaches it: use() would end the test. */
	send_audio(source);
	assert_int_equal(os_atomic_load_long(&streams_created), 1);
}

static void a_device_removed_while_connecting_falls_back(void **state)
{
	UNUSED_PARAMETER(state);
	new_stream_state = PA_STREAM_CREATING;
	obs_source_set_monitoring_enabled(source, true);
	struct test_stream *connecting = wait_for_stream_on(SINK_A);

	new_stream_state = PA_STREAM_READY;
	unplug(&sinks[0]);
	struct test_stream *fallback = wait_for_stream_on(SINK_B);
	assert_ptr_not_equal(fallback, connecting);

	/* It could not be ended yet, so it ends as soon as the server made it. */
	assert_int_equal(connecting->refused_disconnects, 1);
	assert_int_equal(connecting->disconnects, 0);
	stream_ready(connecting);
	assert_int_equal(connecting->disconnects, 1);

	plug(&sinks[0]);
	wait_for_stream_on(SINK_A);
}

/* The sink events run on a thread of their own. One for the sink of a monitor
 * that is being freed must not open that monitor again: its new stream and
 * capture callback would outlive it. */
static void a_device_removed_while_stopping_opens_nothing(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_set_monitoring_enabled(source, true);
	wait_for_stream_on(SINK_A);

	stream_ended = false;
	os_atomic_set_bool(&unplug_on_stop, true);
	obs_source_set_monitoring_enabled(source, false);
	assert_false(os_atomic_load_bool(&unplug_on_stop));
	assert_true(os_atomic_load_bool(&nothing_may_open));
	os_atomic_set_bool(&nothing_may_open, false);
	assert_int_equal(os_atomic_load_long(&streams_created), 1);
}

/* The stream plays on the default device, and nothing told the monitor so. It
 * has to notice, and return when its own device is back. */
static void a_device_removed_before_the_monitor_is_listed_returns(void **state)
{
	UNUSED_PARAMETER(state);
	change_while_opening = unplug;
	obs_source_set_monitoring_enabled(source, true);
	assert_null(change_while_opening);
	wait_for_stream_on(SINK_B);

	plug(&sinks[0]);
	wait_for_stream_on(SINK_A);
}

static void a_device_plugged_before_the_monitor_is_listed_is_used(void **state)
{
	UNUSED_PARAMETER(state);
	sinks[0].present = false;
	change_while_opening = plug;
	obs_source_set_monitoring_enabled(source, true);
	assert_null(change_while_opening);
	wait_for_stream_on(SINK_A);
}

static void stop_answering(struct test_sink *sink)
{
	UNUSED_PARAMETER(sink);
	lookups_time_out = true;
}

/* No answer does not mean that the device is gone. */
static void a_server_that_does_not_answer_changes_nothing(void **state)
{
	UNUSED_PARAMETER(state);
	change_while_opening = stop_answering;
	obs_source_set_monitoring_enabled(source, true);
	assert_null(change_while_opening);
	wait_for_stream_on(SINK_A);
	assert_int_equal(os_atomic_load_long(&streams_created), 1);
}

static void hang_the_next_lookup(struct test_sink *sink)
{
	UNUSED_PARAMETER(sink);
	hang_next_lookup = true;
}

/* The server says now that it has no such sink. */
static void answer_hung_lookup(void)
{
	pthread_mutex_lock(&mainloop_mutex);
	hung_cb((pa_context *)&fake_context, NULL, -1, hung_userdata);
	os_atomic_set_bool(&lookup_hangs, false);
	pthread_cond_broadcast(&lookup_answered);
	pthread_mutex_unlock(&mainloop_mutex);
}

static bool wait_until(const volatile bool *flag)
{
	uint64_t start = os_gettime_ns();
	while (!os_atomic_load_bool(flag) && os_gettime_ns() - start < WAIT_NS)
		usleep(1000);
	return os_atomic_load_bool(flag);
}

static void *start_monitoring(void *param)
{
	obs_source_set_monitoring_enabled(param, true);
	return NULL;
}

/* Starts the source on a thread, up to the lookup that hangs. */
static pthread_t start_with_a_hung_lookup(void)
{
	pthread_t starter;
	change_while_opening = hang_the_next_lookup;
	assert_int_equal(pthread_create(&starter, NULL, start_monitoring, source), 0);
	if (!wait_until(&lookup_hangs)) {
		pthread_join(starter, NULL);
		fail_msg("the new monitor did not look for its sink");
	}
	return starter;
}

static volatile bool other_done;
static void *start_and_stop_monitoring(void *param)
{
	obs_source_set_monitoring_enabled(param, true);
	obs_source_set_monitoring_enabled(param, false);
	os_atomic_set_bool(&other_done, true);
	return NULL;
}

static void a_hung_lookup_blocks_no_other_monitor(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_t *other = obs_source_create_private(SOURCE_ID, "other", NULL);
	assert_non_null(other);
	pthread_t starter = start_with_a_hung_lookup();

	pthread_t toggler;
	os_atomic_set_bool(&other_done, false);
	assert_int_equal(pthread_create(&toggler, NULL, start_and_stop_monitoring, other), 0);
	bool done = wait_until(&other_done);
	bool still_hung = os_atomic_load_bool(&lookup_hangs);
	answer_hung_lookup();
	pthread_join(toggler, NULL);
	pthread_join(starter, NULL);
	obs_source_release(other);
	assert_true(done);
	assert_true(still_hung);
	/* The first, the other one's, and the one the answer asked for. */
	assert_int_equal(os_atomic_load_long(&streams_created), 3);
	wait_for_stream_on(SINK_A);
}

/* A late answer is about a stream that is gone: it opens no third one. */
static void a_monitor_reset_during_its_lookup_stays(void **state)
{
	UNUSED_PARAMETER(state);
	pthread_t starter = start_with_a_hung_lookup();
	unplug(&sinks[0]);
	wait_for_stream_on(SINK_B);
	answer_hung_lookup();
	pthread_join(starter, NULL);
	assert_int_equal(os_atomic_load_long(&streams_created), 2);
	wait_for_stream_on(SINK_B);

	plug(&sinks[0]);
	wait_for_stream_on(SINK_A);
}

/* The number of streams that are neither ended nor released. */
static size_t live_streams(void)
{
	size_t count = 0;
	pthread_mutex_lock(&mainloop_mutex);
	long created = os_atomic_load_long(&streams_created);
	for (long i = 0; i < created; i++)
		count += !streams[i].unrefs;
	pthread_mutex_unlock(&mainloop_mutex);
	return count;
}

/* The server says now that it has the sink, so the reopen opens a stream. */
static void answer_hung_lookup_found(void)
{
	pthread_mutex_lock(&mainloop_mutex);
	pa_sink_info info = {.name = SINK_A,
			     .index = next_sink_index++,
			     .sample_spec = {PA_SAMPLE_FLOAT32LE, 48000, 2}};
	hung_cb((pa_context *)&fake_context, &info, 0, hung_userdata);
	hung_cb((pa_context *)&fake_context, NULL, 1, hung_userdata);
	os_atomic_set_bool(&lookup_hangs, false);
	pthread_cond_broadcast(&lookup_answered);
	pthread_mutex_unlock(&mainloop_mutex);
}

/* #8045: the start hangs in the server's sink lookup while the monitoring
 * device changes. The answer is for the old sink, so that attempt is stale
 * and must be discarded: the source plays on the new device, without using
 * the replaced device id and without a stray stream left behind. */
static void a_start_hung_in_the_server_plays_on_the_new_device(void **state)
{
	UNUSED_PARAMETER(state);
	hang_next_lookup = true;
	pthread_t starter;
	assert_int_equal(pthread_create(&starter, NULL, start_monitoring, source), 0);
	if (!wait_until(&lookup_hangs)) {
		pthread_join(starter, NULL);
		fail_msg("the new monitor did not look for its sink");
	}

	assert_true(obs_set_audio_monitoring_device("Sink B", SINK_B));
	answer_hung_lookup_found();
	pthread_join(starter, NULL);

	wait_for_stream_on(SINK_B);
	assert_int_equal(os_atomic_load_long(&streams_created), 2);
	assert_int_equal(live_streams(), 1);
}

/* A listed monitor loses its sink, and the event queue opens it again. The
 * server does not answer that reopen's lookup. `other`, if any, monitors too,
 * listed after it. */
static void reopen_with_a_hung_lookup(obs_source_t *other)
{
	obs_source_set_monitoring_enabled(source, true);
	wait_for_stream_on(SINK_A);
	if (other)
		obs_source_set_monitoring_enabled(other, true);
	hang_next_lookup = true;
	unplug(&sinks[0]);
	if (!wait_until(&lookup_hangs))
		fail_msg("the reopen did not look for its sink");
}

/* obs-rust/obs-studio#7981: the reopen waits for the server without the
 * monitors' lock, so another source still starts and stops monitoring. */
static void a_hung_reopen_blocks_no_other_monitor(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_t *other = obs_source_create_private(SOURCE_ID, "other", NULL);
	assert_non_null(other);
	reopen_with_a_hung_lookup(NULL);

	pthread_t toggler;
	os_atomic_set_bool(&other_done, false);
	assert_int_equal(pthread_create(&toggler, NULL, start_and_stop_monitoring, other), 0);
	bool done = wait_until(&other_done);
	bool still_hung = os_atomic_load_bool(&lookup_hangs);
	answer_hung_lookup();
	pthread_join(toggler, NULL);
	obs_source_release(other);
	assert_true(done);
	assert_true(still_hung);
	/* The reopen still ends on the default sink. */
	wait_for_stream_on(SINK_B);

	plug(&sinks[0]);
	wait_for_stream_on(SINK_A);
}

/* A monitor stopped while its reopen waits for the server stops at once, and
 * the late answer installs no stream for it. Another monitor keeps the sink
 * event queue: stopping the last one waits for the queue's task. */
static void a_monitor_stopped_during_its_reopen_stays_stopped(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_t *other = obs_source_create_private(SOURCE_ID, "other", NULL);
	assert_non_null(other);
	obs_source_inc_active(other);
	reopen_with_a_hung_lookup(other);

	pthread_t stopper;
	os_atomic_set_bool(&monitoring_stopped, false);
	assert_int_equal(pthread_create(&stopper, NULL, stop_monitoring, source), 0);
	bool stopped = wait_until(&monitoring_stopped);
	bool still_hung = os_atomic_load_bool(&lookup_hangs);
	answer_hung_lookup_found();
	pthread_join(stopper, NULL);

	/* Only the other monitor plays, and it returns to its sink. */
	wait_for_stream_on(SINK_B);
	plug(&sinks[0]);
	wait_for_stream_on(SINK_A);
	/* And no later audio reaches a stopped stream: use() would end the test. */
	send_audio(source);

	obs_source_set_monitoring_enabled(other, false);
	obs_source_dec_active(other);
	obs_source_release(other);
	assert_int_equal(live_streams(), 0);
	assert_true(stopped);
	assert_true(still_hung);
}

/* obs-rust/obs-studio#7981: stopping the last monitor ends the sink event
 * queue. A reopen on that queue that waits for the server gives up its lookup,
 * instead of keeping the stop (and the thread that asked for it) waiting, and
 * opens no stream. */
static void stopping_the_last_monitor_does_not_wait_for_a_hung_reopen(void **state)
{
	UNUSED_PARAMETER(state);
	reopen_with_a_hung_lookup(NULL);

	pthread_t stopper;
	os_atomic_set_bool(&monitoring_stopped, false);
	assert_int_equal(pthread_create(&stopper, NULL, stop_monitoring, source), 0);
	bool stopped = wait_until(&monitoring_stopped);
	bool cancelled = os_atomic_load_bool(&lookup_cancelled);
	if (!stopped)
		answer_hung_lookup_found();
	pthread_join(stopper, NULL);
	assert_true(stopped);
	assert_true(cancelled);
	assert_int_equal(live_streams(), 0);

	/* Monitoring starts again, on a new queue that still sees sink events. */
	obs_source_set_monitoring_enabled(source, true);
	wait_for_stream_on(SINK_B);
	plug(&sinks[0]);
	wait_for_stream_on(SINK_A);
}

static void *change_device_to_b(void *unused)
{
	UNUSED_PARAMETER(unused);
	obs_set_audio_monitoring_device("Sink B", SINK_B);
	return NULL;
}

static void *reset_monitoring(void *unused)
{
	UNUSED_PARAMETER(unused);
	obs_reset_audio_monitoring();
	return NULL;
}

/* Starts `reset` on a thread, up to the lookup of the first monitor's reopen,
 * which the server does not answer. */
static pthread_t reset_with_a_hung_lookup(void *(*reset)(void *))
{
	pthread_t resetter;
	hang_next_lookup = true;
	assert_int_equal(pthread_create(&resetter, NULL, reset, NULL), 0);
	if (!wait_until(&lookup_hangs)) {
		pthread_join(resetter, NULL);
		fail_msg("the reset did not look for its sink");
	}
	return resetter;
}

/* obs-rust/obs-studio#7981: a device change (and a server restart, which
 * resets the same way) opens every monitor again without the monitors' lock,
 * so another source still starts and stops monitoring while the server does
 * not answer. */
static void a_hung_device_change_blocks_no_other_monitor(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_t *other = obs_source_create_private(SOURCE_ID, "other", NULL);
	assert_non_null(other);
	obs_source_set_monitoring_enabled(source, true);
	wait_for_stream_on(SINK_A);
	pthread_t changer_thread = reset_with_a_hung_lookup(change_device_to_b);

	pthread_t toggler;
	os_atomic_set_bool(&other_done, false);
	assert_int_equal(pthread_create(&toggler, NULL, start_and_stop_monitoring, other), 0);
	bool done = wait_until(&other_done);
	bool still_hung = os_atomic_load_bool(&lookup_hangs);
	answer_hung_lookup_found();
	pthread_join(toggler, NULL);
	pthread_join(changer_thread, NULL);
	obs_source_release(other);
	assert_true(done);
	assert_true(still_hung);
	/* The monitor moved to the new device. */
	wait_for_stream_on(SINK_B);
}

/* A monitor stopped while its reset waits for the server stops at once, and
 * the late answer installs no stream for it. The other monitor is reset onto
 * its sink after it. */
static void a_monitor_stopped_during_its_reset_stays_stopped(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_t *other = obs_source_create_private(SOURCE_ID, "other", NULL);
	assert_non_null(other);
	obs_source_inc_active(other);
	obs_source_set_monitoring_enabled(source, true);
	wait_for_stream_on(SINK_A);
	obs_source_set_monitoring_enabled(other, true);
	pthread_t resetter = reset_with_a_hung_lookup(reset_monitoring);

	pthread_t stopper;
	os_atomic_set_bool(&monitoring_stopped, false);
	assert_int_equal(pthread_create(&stopper, NULL, stop_monitoring, source), 0);
	bool stopped = wait_until(&monitoring_stopped);
	bool still_hung = os_atomic_load_bool(&lookup_hangs);
	answer_hung_lookup_found();
	pthread_join(stopper, NULL);
	pthread_join(resetter, NULL);

	/* Only the other monitor plays, on a stream of its reset: the two first
	 * ones, the late one that was closed, and the other's new one. */
	wait_for_stream_on(SINK_A);
	assert_int_equal(os_atomic_load_long(&streams_created), 4);
	/* And no later audio reaches a stopped stream: use() would end the test. */
	send_audio(source);

	obs_source_set_monitoring_enabled(other, false);
	obs_source_dec_active(other);
	obs_source_release(other);
	assert_int_equal(live_streams(), 0);
	assert_true(stopped);
	assert_true(still_hung);
}

/* The server says now that it has the sink of the held lookup. */
static void answer_held_lookup(void)
{
	pthread_mutex_lock(&mainloop_mutex);
	pa_sink_info info = {.name = SINK_A, .index = sinks[0].index, .sample_spec = {PA_SAMPLE_FLOAT32LE, 48000, 2}};
	held_cb((pa_context *)&fake_context, &info, 0, held_userdata);
	held_cb((pa_context *)&fake_context, NULL, 1, held_userdata);
	os_atomic_set_bool(&lookup_held, false);
	pthread_cond_broadcast(&lookup_answered);
	pthread_mutex_unlock(&mainloop_mutex);
}

/* Until `created` streams were made and exactly one of them is live. */
static bool wait_for_streams(long created)
{
	uint64_t start = os_gettime_ns();
	while (os_gettime_ns() - start < WAIT_NS) {
		if (os_atomic_load_long(&streams_created) == created && live_streams() == 1)
			return true;
		usleep(1000);
	}
	return false;
}

/* obs-rust/obs-studio#7981: a sink event opens the monitor again for the old
 * device, and that reopen waits for the server. The device changes meanwhile,
 * and the reset's reopen waits too. The older reopen is answered first: its
 * stream must not stay, or the monitor ends on the old device. */
static void a_device_change_wins_over_an_older_reopen(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_set_monitoring_enabled(source, true);
	wait_for_stream_on(SINK_A);

	/* The sink's index changes: the event queue opens the monitor again,
	 * for SINK_A, and the server does not answer yet. */
	hold_next_lookup = true;
	sink_event(PA_SUBSCRIPTION_EVENT_REMOVE, sinks[0].index);
	if (!wait_until(&lookup_held))
		fail_msg("the sink event did not reopen the monitor");

	pthread_t changer_thread = reset_with_a_hung_lookup(change_device_to_b);

	/* The older reopen gets its answer first and opens its stream. */
	answer_held_lookup();
	bool older_done = wait_for_streams(2);
	answer_hung_lookup_found();
	pthread_join(changer_thread, NULL);
	assert_true(older_done);

	/* The first stream, the older reopen's and the reset's: only the last
	 * one plays. */
	wait_for_stream_on(SINK_B);
	assert_int_equal(os_atomic_load_long(&streams_created), 3);
	obs_source_set_monitoring_enabled(source, false);
	assert_int_equal(live_streams(), 0);
}

static void the_device_changes_while_audio_plays(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_set_monitoring_enabled(source, true);
	wait_for_stream_on(SINK_A);

	os_atomic_set_bool(&stop_feeding, false);
	pthread_t feeder;
	assert_int_equal(pthread_create(&feeder, NULL, feed, source), 0);
	for (int i = 0; i < 20; i++) {
		assert_true(obs_set_audio_monitoring_device("Sink B", SINK_B));
		assert_string_equal(wait_for_stream_on(SINK_B)->device, SINK_B);
		assert_true(obs_set_audio_monitoring_device("Sink A", SINK_A));
		wait_for_stream_on(SINK_A);
		unplug(&sinks[0]);
		wait_for_stream_on(SINK_B);
		plug(&sinks[0]);
		struct test_stream *stream = wait_for_stream_on(SINK_A);

		/* The new stream gets the audio. */
		uint64_t since = os_gettime_ns();
		unsigned writes = 0;
		while (writes < 3 && os_gettime_ns() - since < WAIT_NS) {
			usleep(500);
			pthread_mutex_lock(&mainloop_mutex);
			writes = stream->writes;
			pthread_mutex_unlock(&mainloop_mutex);
		}
		assert_true(writes >= 3);
	}
	os_atomic_set_bool(&stop_feeding, true);
	pthread_join(feeder, NULL);
}

/* ---- Two threads set the monitoring of one source (#7982) ---- */

static os_event_t *changed;
static pthread_t changer;

static void *turn_off(void *unused)
{
	UNUSED_PARAMETER(unused);
	obs_source_set_monitoring_enabled(source, false);
	os_event_signal(changed);
	return NULL;
}

static void *turn_off_and_on(void *unused)
{
	UNUSED_PARAMETER(unused);
	obs_source_set_monitoring_enabled(source, false);
	obs_source_set_monitoring_enabled(source, true);
	os_event_signal(changed);
	return NULL;
}

static void *turn_on(void *unused)
{
	UNUSED_PARAMETER(unused);
	obs_source_set_monitoring_enabled(source, true);
	os_event_signal(changed);
	return NULL;
}

/* The other thread gets the time to finish. One that waits for the thread it
 * interrupts goes on when that one does. */
static void change_on_another_thread(void *(*change)(void *))
{
	os_event_reset(changed);
	if (pthread_create(&changer, NULL, change, NULL) != 0)
		_exit(1);
	os_event_timedwait(changed, 1000);
}

static void off_while_opening(struct test_sink *sink)
{
	UNUSED_PARAMETER(sink);
	change_on_another_thread(turn_off);
}

static void off_and_on_while_opening(struct test_sink *sink)
{
	UNUSED_PARAMETER(sink);
	change_on_another_thread(turn_off_and_on);
}

static void on_while_stopping(void)
{
	change_on_another_thread(turn_on);
}

static void monitoring_turned_off_while_it_starts_is_off(void **state)
{
	UNUSED_PARAMETER(state);
	change_while_opening = off_while_opening;
	obs_source_set_monitoring_enabled(source, true);
	pthread_join(changer, NULL);
	assert_false(obs_source_get_monitoring_enabled(source));
	assert_int_equal(live_streams(), 0);
}

static void monitoring_turned_off_while_it_starts_can_start_again(void **state)
{
	UNUSED_PARAMETER(state);
	change_while_opening = off_while_opening;
	obs_source_set_monitoring_enabled(source, true);
	pthread_join(changer, NULL);
	obs_source_set_monitoring_enabled(source, true);
	assert_int_equal(live_streams(), 1);
	obs_source_set_monitoring_enabled(source, false);
	assert_int_equal(live_streams(), 0);
}

static void monitoring_turned_off_and_on_while_it_starts_plays_once(void **state)
{
	UNUSED_PARAMETER(state);
	change_while_opening = off_and_on_while_opening;
	obs_source_set_monitoring_enabled(source, true);
	pthread_join(changer, NULL);
	assert_true(obs_source_get_monitoring_enabled(source));
	assert_int_equal(live_streams(), 1);
	obs_source_set_monitoring_enabled(source, false);
	assert_int_equal(live_streams(), 0);
}

static void monitoring_turned_on_while_it_stops_is_on(void **state)
{
	UNUSED_PARAMETER(state);
	obs_source_set_monitoring_enabled(source, true);
	stream_ended = false;
	change_while_stopping = on_while_stopping;
	obs_source_set_monitoring_enabled(source, false);
	pthread_join(changer, NULL);
	assert_true(obs_source_get_monitoring_enabled(source));
	assert_int_equal(live_streams(), 1);
	obs_source_set_monitoring_enabled(source, false);
	assert_int_equal(live_streams(), 0);
}

static void *switch_monitoring(void *unused)
{
	UNUSED_PARAMETER(unused);
	for (int i = 0; i < 40; i++) {
		obs_source_set_monitoring_enabled(source, true);
		obs_source_set_monitoring_enabled(source, false);
	}
	return NULL;
}

/* Whatever they did, the source has the monitor it says it has. */
static void two_threads_switch_monitoring(void **state)
{
	UNUSED_PARAMETER(state);
	pthread_t threads[2];
	for (size_t i = 0; i < 2; i++)
		assert_int_equal(pthread_create(&threads[i], NULL, switch_monitoring, NULL), 0);
	for (size_t i = 0; i < 2; i++)
		pthread_join(threads[i], NULL);
	assert_int_equal(live_streams(), obs_source_get_monitoring_enabled(source) ? 1 : 0);
	obs_source_set_monitoring_enabled(source, true);
	assert_int_equal(live_streams(), 1);
}

int main(void)
{
	long before = bnum_allocs();
	pthread_mutexattr_t attr;
	pthread_mutexattr_init(&attr);
	pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_RECURSIVE);
	pthread_mutex_init(&mainloop_mutex, &attr);
	pthread_mutexattr_destroy(&attr);

	if (!obs_startup("en-US", NULL, NULL))
		return 77;
	struct obs_audio_info audio = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&audio))
		return 1;
	if (os_event_init(&write_held, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&write_release, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&changed, OS_EVENT_TYPE_MANUAL) != 0)
		return 1;
	struct obs_source_info info = {
		.id = SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy,
	};
	obs_register_source(&info);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(stopping_waits_for_a_running_capture_callback, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(a_device_removed_while_connecting_falls_back, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(a_device_removed_while_stopping_opens_nothing, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(a_device_removed_before_the_monitor_is_listed_returns, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(a_device_plugged_before_the_monitor_is_listed_is_used, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(a_server_that_does_not_answer_changes_nothing, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(a_hung_lookup_blocks_no_other_monitor, open_source, close_source),
		cmocka_unit_test_setup_teardown(a_monitor_reset_during_its_lookup_stays, open_source, close_source),
		cmocka_unit_test_setup_teardown(a_start_hung_in_the_server_plays_on_the_new_device, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(a_hung_reopen_blocks_no_other_monitor, open_source, close_source),
		cmocka_unit_test_setup_teardown(a_monitor_stopped_during_its_reopen_stays_stopped, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(stopping_the_last_monitor_does_not_wait_for_a_hung_reopen, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(a_hung_device_change_blocks_no_other_monitor, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(a_monitor_stopped_during_its_reset_stays_stopped, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(a_device_change_wins_over_an_older_reopen, open_source, close_source),
		cmocka_unit_test_setup_teardown(the_device_changes_while_audio_plays, open_source, close_source),
		cmocka_unit_test_setup_teardown(monitoring_turned_off_while_it_starts_is_off, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(monitoring_turned_off_while_it_starts_can_start_again, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(monitoring_turned_off_and_on_while_it_starts_plays_once, open_source,
						close_source),
		cmocka_unit_test_setup_teardown(monitoring_turned_on_while_it_stops_is_on, open_source, close_source),
		cmocka_unit_test_setup_teardown(two_threads_switch_monitoring, open_source, close_source),
	};
	int result = cmocka_run_group_tests(tests, NULL, NULL);
	if (result)
		return result;
	obs_shutdown();
	os_event_destroy(write_held);
	os_event_destroy(write_release);
	os_event_destroy(changed);
	pthread_mutex_destroy(&mainloop_mutex);
	if (bnum_allocs() != before) {
		fprintf(stderr, "Unbalanced libobs allocations: %ld (expected %ld)\n", bnum_allocs(), before);
		return 1;
	}
	return 0;
}
