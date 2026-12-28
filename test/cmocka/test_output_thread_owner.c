/* libobs: who ends an output's threads, and when (#7705).
 *
 * #6503, #7015, #7032 and #7653 were each about a reconnect thread or a stop
 * that ended at another time than its output's destroy expected. This test
 * pins what a host sees of every way out of a reconnect, and then releases
 * the output from the places where the old code could not get it right.
 *
 * On both libraries:
 * - the signals of a start, a disconnect, a reconnect that fails, one that
 *   succeeds and a stop, in order, with the thread that sends each one;
 * - a stop from the output's own start, on the reconnect thread;
 * - stops, forced stops and the release of an output from three threads at
 *   once, while it reconnects again and again.
 *
 * On hybrid libobs only (the C reference keeps the original, which fails
 * them):
 * - no reconnect thread detaches itself: each is joined;
 * - the last release in a "reconnect" handler, on the reconnect thread. The
 *   destroy ran right there: it waited for the next attempt, which waited for
 *   the lock of the signal that the handler runs under, or it freed the
 *   output under its own thread;
 * - the last release in a "stop" handler, inside a running stop. The destroy
 *   waited there for that stop to end, which could not end before it;
 * - two threads that end one output's capture at the same moment start one
 *   end thread, and each sends its "stop" (#7903), without a wait for the
 *   other. Both could start one, and the first was never joined;
 * - a "deactivate" handler, on the end thread, that asks whether the output can
 *   begin. That joins the end thread, which cannot join itself, and after the
 *   attempt nobody did;
 * - the last release in a handler of any signal that is followed by a use of
 *   the output (#7919), and a wait for the destroy queue in that handler. The
 *   use came after the free, or the queue and the handler waited for each
 *   other;
 * - the last release on one thread while another is inside such a call, and
 *   an obs_shutdown() at that moment;
 * - a stop, or a release, of an output that waits to reconnect, while the
 *   thread that ends its capture still runs (#7927). A plugin's stop that only
 *   sets a flag got no "stop";
 * - a plugin that answers such a stop after libobs did: "stop" is sent once;
 * - a start on another thread while the plugin is still inside its stop, which
 *   it has answered: the stop sends no second "stop" (#7927);
 * - a stop that comes after the connection dropped and before the output is
 *   marked as reconnecting, or whose plugin answers with a dropped connection
 *   (#7880). The output reconnected and started again after the stop;
 * - an obs_shutdown() from the plugin's stop or from a "stop" handler inside
 *   it (#7878). It waited for the stop it ran in, forever;
 * - a forced stop after the plugin stored its error and before the "stop" is
 *   built, with the plugin's stop silent or answering success (#7884). The
 *   "stop" said success.
 *
 * libobs is a shared library here, so this executable can define
 * pthread_create, pthread_detach and pthread_join itself, which the dynamic
 * linker binds libobs to. obs_startup() needs a display on Linux: without one the cases
 * skip. No video, audio or graphics is used. */

#define _GNU_SOURCE
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include <obs.h>
#include <media-io/video-io.h>
#include <util/platform.h>
#include <util/threading.h>

#define OUTPUT_ID "test_output_thread_owner"
#define SERVICE_ID "test_output_thread_owner_service"
#define ENCODED_ID "test_output_thread_owner_encoded"
#define VIDEO_ID "test_output_thread_owner_video"
#define ENCODER_ID "test_output_thread_owner_encoder"
#define PROTOCOL "test_thread_owner"
#define WAIT_MS 10000
/* A stop that never returns ends the test here, not at the ctest limit. */
#define WATCHDOG_SEC 100
#define STRESS_ROUNDS 150

/* ------------------------------------------------------------------------- */
/* pthread interposition */

static volatile long detached;
static volatile long joined;
static volatile long created;
/* by this thread */
static __thread long created_here;
static __thread pthread_t last_created;

/* two_ends_start_one_thread() holds one thread in here: it joined the last end
 * thread and has not started the next one. */
static __thread bool hold_after_join;
static os_event_t *held;
static os_event_t *other_ended;
static bool other_waited;

/* The next thread that this one creates waits for let_run before it runs. */
static __thread bool hold_next_thread;
static os_event_t *let_run;

/* For start_in_stop. */
static os_event_t *stop_answered;
static os_event_t *started_in_stop;
static os_event_t *stop_over;

struct held_thread {
	void *(*start)(void *);
	void *param;
};

static void *run_held(void *param)
{
	struct held_thread thread = *(struct held_thread *)param;
	free(param);
	os_event_wait(let_run);
	return thread.start(thread.param);
}

__attribute__((visibility("default"))) int pthread_create(pthread_t *thread, const pthread_attr_t *attr,
							  void *(*start)(void *), void *param)
{
	typedef int (*create_t)(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *);
	static create_t resolved;
	create_t real = __atomic_load_n(&resolved, __ATOMIC_ACQUIRE);
	if (!real) {
		real = (create_t)dlsym(RTLD_NEXT, "pthread_create");
		__atomic_store_n(&resolved, real, __ATOMIC_RELEASE);
	}
	if (hold_next_thread) {
		hold_next_thread = false;
		struct held_thread *next = malloc(sizeof(*next));
		if (!next)
			return ENOMEM;
		*next = (struct held_thread){start, param};
		start = run_held;
		param = next;
	}
	int err = real(thread, attr, start, param);
	if (err == 0) {
		os_atomic_inc_long(&created);
		created_here++;
		last_created = *thread;
	}
	return err;
}

__attribute__((visibility("default"))) int pthread_join(pthread_t thread, void **result)
{
	static int (*resolved)(pthread_t, void **);
	/* Several threads may get here first. */
	int (*real)(pthread_t, void **) = __atomic_load_n(&resolved, __ATOMIC_ACQUIRE);
	if (!real) {
		real = (int (*)(pthread_t, void **))dlsym(RTLD_NEXT, "pthread_join");
		__atomic_store_n(&resolved, real, __ATOMIC_RELEASE);
	}
	int err = real(thread, result);
	if (err == 0)
		os_atomic_inc_long(&joined);
	if (hold_after_join) {
		hold_after_join = false;
		os_event_signal(held);
		/* The other end must not wait for this one. */
		other_waited = os_event_timedwait(other_ended, WAIT_MS) != 0;
	}
	return err;
}

__attribute__((visibility("default"))) int pthread_detach(pthread_t thread)
{
	static int (*resolved)(pthread_t);
	/* Several threads may get here first. */
	int (*real)(pthread_t) = __atomic_load_n(&resolved, __ATOMIC_ACQUIRE);
	if (!real) {
		real = (int (*)(pthread_t))dlsym(RTLD_NEXT, "pthread_detach");
		__atomic_store_n(&resolved, real, __ATOMIC_RELEASE);
	}
	os_atomic_inc_long(&detached);
	return real(thread);
}

/* ------------------------------------------------------------------------- */
/* the output */

enum attempt {
	ATTEMPT_CONNECTS,
	/* the start returns false, as when a connect fails at once */
	ATTEMPT_FAILS,
	/* the connection drops before the start returns: libobs starts the next
	 * reconnect thread from this one */
	ATTEMPT_DROPS,
	/* the start stops its own output */
	ATTEMPT_STOPS_ITSELF,
	/* by turns: connects and drops, drops, and now and then fails, which
	 * leaves the output reconnecting with no thread */
	ATTEMPT_MIXED,
};

/* A thread as the event log names it. */
enum { ROLE_OTHER, ROLE_TEST, ROLE_NETWORK, ROLE_RECONNECT };
static __thread int role;

/* For the whole run: a waiter that destroyed one could do it under the thread
 * that still signals it. */
static os_event_t *destroyed;
static os_event_t *attempted;
/* A "reconnect" was sent. libobs creates the thread first, so an attempt with
 * no delay can be faster than that signal. */
static os_event_t *announced;
/* A "stop" was counted. */
static os_event_t *stopped;

static struct {
	enum attempt attempt;
	volatile long starts;
	volatile long starts_running;
	volatile bool stop_returned;
	/* the plugin's stop only sets a flag, as ffmpeg_muxer's does, or
	 * answers later on another thread, as whip_output's does */
	bool silent_stop;
	/* the plugin answers a stop with a dropped connection */
	bool dropping_stop;
	/* the plugin answers a stop with an error (#7884) */
	bool error_stop;
	/* the plugin's stop returns only once the output is started again, and
	 * that start only once the stop is over */
	bool start_in_stop;
	/* the plugin ends its output's capture in its destroy, one that runs or
	 * none, as rtmp_stream's does when it still connects */
	enum end_in_destroy { NO_END, END_OF_NONE, END_OF_A_CAPTURE, END_ON_A_THREAD } end_in_destroy;
	/* the threads which that end created, and whether it left the output
	 * active */
	long created_in_destroy;
	bool active_after_end;
	/* what the handlers of its signals look at */
	obs_weak_output_t *weak;
	obs_encoder_t *encoder;
	bool referenced_in_handler;
	bool unlinked_in_handler;
	/* the output is released from this signal's handler */
	const char *release_in;
	/* which then waits for the destroy queue */
	bool wait_for_queue;
	volatile bool released;
	volatile bool handler_returned;
	/* the plugin's destroy */
	volatile long destroys;
	volatile bool destroyed_inside;
	volatile bool start_after_destroy;
	/* obs_shutdown() is called from inside the stop: the plugin's or a
	 * "stop" handler's (#7878) */
	enum shutdown_in { SHUTDOWN_NOWHERE, SHUTDOWN_IN_STOP, SHUTDOWN_IN_HANDLER } shutdown_in;
	volatile bool shutdown_returned;
} rec;

/* obs_shutdown() came back from inside a stop. */
static os_event_t *shutdown_back;
/* libobs logged that it refused that shutdown. */
static volatile bool shutdown_refusal_logged;

static bool obs_up;
static obs_service_t *service;

/* This thread is inside the output: in its start or in a handler. */
static __thread int inside;

static pthread_mutex_t events_mutex = PTHREAD_MUTEX_INITIALIZER;
static char events[1024];

static void add_event(const char *name)
{
	static const char *const roles[] = {"other", "test", "network", "reconnect"};
	pthread_mutex_lock(&events_mutex);
	size_t used = strlen(events);
	snprintf(events + used, sizeof(events) - used, "%s@%s ", name, roles[role]);
	pthread_mutex_unlock(&events_mutex);
}

static bool c_reference(void)
{
	Dl_info info;
	if (!dladdr((void *)(uintptr_t)obs_startup, &info) || !info.dli_fname)
		return false;
	return strstr(info.dli_fname, "obs-c-reference") != NULL;
}

static const char *owner_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "output thread owner test";
}

static void *owner_create(obs_data_t *settings, obs_output_t *out)
{
	UNUSED_PARAMETER(settings);
	return out;
}

static bool begin(obs_output_t *out);

static void *end_in_destroy(void *data)
{
	obs_output_t *out = data;
	if (rec.end_in_destroy != END_OF_NONE && !(obs_output_initialize_encoders(out, 0) && begin(out)))
		return NULL;
	long before = created_here;
	obs_output_end_data_capture(out);
	rec.created_in_destroy = created_here - before;
	rec.active_after_end = obs_output_active(out);
	/* libobs frees the output next */
	if (rec.created_in_destroy > 0)
		pthread_join(last_created, NULL);
	return NULL;
}

static void owner_destroy(void *data)
{
	pthread_t thread;
	if (rec.end_in_destroy == END_ON_A_THREAD) {
		if (pthread_create(&thread, NULL, end_in_destroy, data) == 0)
			pthread_join(thread, NULL);
	} else if (rec.end_in_destroy != NO_END) {
		end_in_destroy(data);
	}
	if (inside || os_atomic_load_long(&rec.starts_running) > 0)
		os_atomic_set_bool(&rec.destroyed_inside, true);
	os_atomic_inc_long(&rec.destroys);
	os_event_signal(destroyed);
}

static bool begin(obs_output_t *out)
{
	return obs_output_can_begin_data_capture(out, 0) && obs_output_begin_data_capture(out, 0);
}

static bool run_attempt(obs_output_t *out, long start)
{
	enum attempt attempt = rec.attempt;
	if (attempt == ATTEMPT_MIXED)
		attempt = start % 16 == 15 ? ATTEMPT_FAILS : start % 2 ? ATTEMPT_DROPS : ATTEMPT_CONNECTS;

	switch (attempt) {
	case ATTEMPT_CONNECTS:
		if (!begin(out))
			return false;
		if (rec.attempt == ATTEMPT_MIXED)
			obs_output_signal_stop(out, OBS_OUTPUT_DISCONNECTED);
		return true;
	case ATTEMPT_DROPS:
		obs_output_signal_stop(out, OBS_OUTPUT_DISCONNECTED);
		return false;
	case ATTEMPT_STOPS_ITSELF:
		obs_output_stop(out);
		os_atomic_set_bool(&rec.stop_returned, true);
		return false;
	default:
		return false;
	}
}

/* The first start connects; the later ones run on a reconnect thread. */
static bool owner_start(void *data)
{
	if (os_atomic_load_long(&rec.destroys) > 0)
		os_atomic_set_bool(&rec.start_after_destroy, true);
	long start = os_atomic_inc_long(&rec.starts);
	if (start == 1)
		return begin(data);
	if (rec.start_in_stop) {
		os_event_signal(started_in_stop);
		os_event_wait(stop_over);
		return false;
	}

	role = ROLE_RECONNECT;
	inside++;
	os_atomic_inc_long(&rec.starts_running);
	if (rec.attempt == ATTEMPT_CONNECTS || rec.attempt == ATTEMPT_STOPS_ITSELF)
		os_event_timedwait(announced, WAIT_MS);
	bool started = run_attempt(data, start);
	os_atomic_dec_long(&rec.starts_running);
	inside--;
	os_event_signal(attempted);
	return started;
}

static void shutdown_inside(void)
{
	obs_shutdown();
	os_atomic_set_bool(&rec.shutdown_returned, true);
	os_event_signal(shutdown_back);
}

static void owner_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	if (rec.shutdown_in == SHUTDOWN_IN_STOP)
		shutdown_inside();
	if (rec.dropping_stop)
		obs_output_signal_stop(data, OBS_OUTPUT_DISCONNECTED);
	else if (rec.error_stop)
		obs_output_signal_stop(data, OBS_OUTPUT_ERROR);
	else if (!rec.silent_stop)
		obs_output_signal_stop(data, OBS_OUTPUT_SUCCESS);
	if (rec.start_in_stop) {
		os_event_signal(stop_answered);
		os_event_wait(started_in_stop);
	}
}

static void owner_packet(void *data, struct encoder_packet *packet)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(settings);
	return encoder;
}

static void encoder_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool encoder_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(frame);
	UNUSED_PARAMETER(packet);
	*received = false;
	return true;
}

static void on_signal(void *param, const char *signal, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	/* sent by the end-capture thread, at any time */
	if (strcmp(signal, "deactivate") != 0)
		add_event(signal);
	if (strcmp(signal, "reconnect") == 0)
		os_event_signal(announced);
	/* the second "reconnect" is the one a reconnect thread sends */
	if (!rec.release_in || strcmp(signal, rec.release_in) != 0 ||
	    (strcmp(signal, "reconnect") == 0 && role != ROLE_RECONNECT) ||
	    os_atomic_exchange_bool(&rec.released, true))
		return;
	inside++;
	obs_output_release(calldata_ptr(cd, "output"));
	/* Time for a destroy on another thread to come too early. */
	os_sleep_ms(50);
	if (rec.wait_for_queue)
		obs_wait_for_destroy_queue();
	inside--;
	os_atomic_set_bool(&rec.handler_returned, true);
}

static const char *owner_service_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "output thread owner test service";
}

static void *owner_service_create(obs_data_t *settings, obs_service_t *created)
{
	UNUSED_PARAMETER(settings);
	return created;
}

static void owner_service_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static const char *owner_service_protocol(void *data)
{
	UNUSED_PARAMETER(data);
	return PROTOCOL;
}

/* ------------------------------------------------------------------------- */

static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	UNUSED_PARAMETER(p);
	if (lvl > LOG_ERROR)
		return;
	if (strstr(msg, "obs_shutdown"))
		os_atomic_set_bool(&shutdown_refusal_logged, true);
	vfprintf(stderr, msg, args);
	fprintf(stderr, "\n");
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	base_set_log_handler(log_handler, NULL);
	if (os_event_init(&destroyed, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&attempted, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&announced, OS_EVENT_TYPE_MANUAL) != 0 || os_event_init(&held, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&let_run, OS_EVENT_TYPE_MANUAL) != 0 || os_event_init(&stopped, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&other_ended, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&shutdown_back, OS_EVENT_TYPE_MANUAL) != 0)
		return -1;
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): cases skip\n");
		return 0;
	}
	struct obs_output_info info = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_SERVICE,
		.protocols = PROTOCOL,
		.get_name = owner_name,
		.create = owner_create,
		.destroy = owner_destroy,
		.start = owner_start,
		.stop = owner_stop,
	};
	obs_register_output(&info);
	struct obs_output_info encoded_info = info;
	encoded_info.id = ENCODED_ID;
	encoded_info.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED;
	encoded_info.protocols = NULL;
	encoded_info.encoded_packet = owner_packet;
	obs_register_output(&encoded_info);
	struct obs_output_info video_info = encoded_info;
	video_info.id = VIDEO_ID;
	video_info.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED;
	obs_register_output(&video_info);
	struct obs_encoder_info encoder_info = {
		.id = ENCODER_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = owner_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encoder_encode,
	};
	obs_register_encoder(&encoder_info);
	struct obs_service_info service_info = {
		.id = SERVICE_ID,
		.get_name = owner_service_name,
		.create = owner_service_create,
		.destroy = owner_service_destroy,
		.get_protocol = owner_service_protocol,
	};
	obs_register_service(&service_info);
	service = obs_service_create(SERVICE_ID, "thread owner service", NULL, NULL);
	assert_non_null(service);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		return 0;
	obs_service_release(service);
	obs_shutdown();
	os_event_destroy(destroyed);
	os_event_destroy(attempted);
	os_event_destroy(announced);
	os_event_destroy(held);
	os_event_destroy(let_run);
	os_event_destroy(stopped);
	os_event_destroy(other_ended);
	os_event_destroy(shutdown_back);
	return 0;
}

static int setup(void **state)
{
	UNUSED_PARAMETER(state);
	memset(&rec, 0, sizeof(rec));
	events[0] = '\0';
	role = ROLE_TEST;
	os_event_reset(destroyed);
	os_event_reset(attempted);
	os_event_reset(announced);
	os_event_reset(let_run);
	os_event_reset(stopped);
	os_event_reset(shutdown_back);
	os_atomic_set_bool(&shutdown_refusal_logged, false);
	alarm(WATCHDOG_SEC);
	return 0;
}

static int teardown(void **state)
{
	UNUSED_PARAMETER(state);
	alarm(0);
	return 0;
}

static obs_output_t *create(enum attempt attempt, int retry_sec)
{
	rec.attempt = attempt;
	obs_output_t *out = obs_output_create(OUTPUT_ID, "thread owner output", NULL, NULL);
	assert_non_null(out);
	signal_handler_connect_global(obs_output_get_signal_handler(out), on_signal, NULL);
	obs_output_set_service(out, service);
	obs_output_set_reconnect_settings(out, 1000000, retry_sec);
	return out;
}

static void *network_thread(void *param)
{
	role = ROLE_NETWORK;
	obs_output_signal_stop(param, OBS_OUTPUT_DISCONNECTED);
	return NULL;
}

/* The connection drops, as a plugin's network thread says it. */
static void drop_connection(obs_output_t *out)
{
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, network_thread, out), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
}

/* Stopped, and the end-capture thread is done. A destroy before that stops the output once
 * more (#3799), with a second "stop". */
static void wait_inactive(obs_output_t *out)
{
	for (int ms = 0; ms < WAIT_MS && obs_output_active(out); ms++)
		os_sleep_ms(1);
	assert_false(obs_output_active(out));
}

static void wait_reconnected(obs_output_t *out)
{
	assert_int_equal(os_event_timedwait(attempted, WAIT_MS), 0);
	for (int ms = 0; ms < WAIT_MS && obs_output_reconnecting(out); ms++)
		os_sleep_ms(1);
	assert_false(obs_output_reconnecting(out));
}

/* ------------------------------------------------------------------------- */
/* both libraries */

static void a_reconnect_that_succeeds_and_a_stop_signal_in_order(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	obs_output_t *out = create(ATTEMPT_CONNECTS, 0);

	assert_true(obs_output_start(out));
	drop_connection(out);
	wait_reconnected(out);
	obs_output_stop(out);
	wait_inactive(out);
	obs_output_release(out);

	assert_string_equal(events, "activate@test start@test starting@test "
				    "reconnect@network activate@reconnect reconnect_success@reconnect "
				    "stopping@test stop@test ");
	assert_int_equal(rec.destroys, 1);
}

static void a_stop_during_the_wait_signals_on_the_stopping_thread(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	for (int forced = 0; forced < 2; forced++) {
		rec.starts = 0;
		events[0] = '\0';
		obs_output_t *out = create(ATTEMPT_CONNECTS, 60);
		assert_true(obs_output_start(out));
		drop_connection(out);
		assert_true(obs_output_reconnecting(out));

		if (forced)
			obs_output_force_stop(out);
		else
			obs_output_stop(out);
		assert_false(obs_output_reconnecting(out));
		wait_inactive(out);
		assert_int_equal(rec.starts, 1);
		assert_string_equal(
			events, "activate@test start@test starting@test reconnect@network stopping@test stop@test ");
		obs_output_release(out);
	}
}

static void a_release_during_the_wait_stops_without_a_stopping_signal(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	obs_output_t *out = create(ATTEMPT_CONNECTS, 60);
	assert_true(obs_output_start(out));
	drop_connection(out);

	obs_output_release(out);
	assert_int_equal(rec.destroys, 1);
	assert_int_equal(rec.starts, 1);
	assert_string_equal(events, "activate@test start@test starting@test reconnect@network stop@test ");
}

static void a_stop_in_the_start_of_an_attempt_returns(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	obs_output_t *out = create(ATTEMPT_STOPS_ITSELF, 0);
	assert_true(obs_output_start(out));
	drop_connection(out);

	assert_int_equal(os_event_timedwait(attempted, WAIT_MS), 0);
	assert_true(os_atomic_load_bool(&rec.stop_returned));
	assert_false(obs_output_reconnecting(out));
	obs_output_release(out);
	assert_int_equal(rec.destroys, 1);
	assert_false(rec.destroyed_inside);
	assert_string_equal(events, "activate@test start@test starting@test reconnect@network "
				    "stopping@reconnect stop@reconnect ");
}

/* ------------------------------------------------------------------------- */
/* three threads end an output that reconnects without a pause */

struct stress {
	obs_output_t *output;
	os_event_t *go;
	bool force;
};

static void *stress_stop(void *param)
{
	struct stress *stress = param;
	os_event_wait(stress->go);
	if (stress->force)
		obs_output_force_stop(stress->output);
	else
		obs_output_stop(stress->output);
	obs_output_release(stress->output);
	return NULL;
}

static void stops_and_a_release_race_with_the_attempts(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	for (int round = 0; round < STRESS_ROUNDS; round++) {
		rec.starts = 0;
		rec.destroys = 0;
		events[0] = '\0';
		obs_output_t *out = create(ATTEMPT_MIXED, 0);
		struct stress stop = {.output = obs_output_get_ref(out)};
		struct stress force = {.output = obs_output_get_ref(out), .force = true};
		/* One each: os_event_signal() wakes one waiter. */
		assert_int_equal(os_event_init(&stop.go, OS_EVENT_TYPE_MANUAL), 0);
		assert_int_equal(os_event_init(&force.go, OS_EVENT_TYPE_MANUAL), 0);
		pthread_t threads[2];
		assert_int_equal(pthread_create(&threads[0], NULL, stress_stop, &stop), 0);
		assert_int_equal(pthread_create(&threads[1], NULL, stress_stop, &force), 0);

		assert_true(obs_output_start(out));
		drop_connection(out);
		/* from "before the first attempt" to "in one of many" */
		os_sleepto_ns(os_gettime_ns() + (uint64_t)(round % 50) * 20000);
		os_event_signal(stop.go);
		os_event_signal(force.go);
		obs_output_release(out);

		assert_int_equal(pthread_join(threads[0], NULL), 0);
		assert_int_equal(pthread_join(threads[1], NULL), 0);
		assert_int_equal(os_event_timedwait(destroyed, WAIT_MS), 0);
		assert_int_equal(rec.destroys, 1);
		assert_false(rec.destroyed_inside);
		assert_false(rec.start_after_destroy);
		os_event_reset(destroyed);
		os_event_destroy(stop.go);
		os_event_destroy(force.go);
	}
}

/* ------------------------------------------------------------------------- */
/* hybrid libobs only */

static void every_reconnect_thread_is_joined(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	/* The first call that libobs makes for a reconnect: one stop during
	 * the wait, one attempt that succeeded. */
	for (int retry_sec = 0; retry_sec <= 60; retry_sec += 60) {
		rec.starts = 0;
		os_event_reset(attempted);
		os_event_reset(announced);
		obs_output_t *out = create(ATTEMPT_CONNECTS, retry_sec);
		assert_true(obs_output_start(out));
		long detached_before = os_atomic_load_long(&detached);
		long joined_before = os_atomic_load_long(&joined);
		drop_connection(out);
		if (retry_sec == 0)
			wait_reconnected(out);
		obs_output_stop(out);
		wait_inactive(out);
		obs_output_release(out);
		assert_int_equal(os_atomic_load_long(&detached), detached_before);
		/* The network thread, the end-capture thread of the drop, the
		 * reconnect thread, and, after a success, a second
		 * end-capture thread. */
		assert_int_equal(os_atomic_load_long(&joined), joined_before + (retry_sec == 0 ? 4 : 3));
	}
}

static void the_last_release_on_the_reconnect_thread_is_safe(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	obs_output_t *out = create(ATTEMPT_DROPS, 0);
	rec.release_in = "reconnect";
	assert_true(obs_output_start(out));
	drop_connection(out);

	assert_int_equal(os_event_timedwait(destroyed, WAIT_MS), 0);
	assert_true(os_atomic_load_bool(&rec.handler_returned));
	assert_false(os_atomic_load_bool(&rec.destroyed_inside));
	assert_int_equal(rec.destroys, 1);
}

static void the_last_release_inside_a_stop_is_safe(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	obs_output_t *out = create(ATTEMPT_CONNECTS, 60);
	rec.release_in = "stop";
	assert_true(obs_output_start(out));
	drop_connection(out);

	obs_output_stop(out);
	assert_int_equal(os_event_timedwait(destroyed, WAIT_MS), 0);
	assert_true(os_atomic_load_bool(&rec.handler_returned));
	assert_false(os_atomic_load_bool(&rec.destroyed_inside));
	assert_int_equal(rec.destroys, 1);
}

static volatile long stop_signals;

static void count_stop(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(cd);
	os_atomic_inc_long(&stop_signals);
	os_event_signal(stopped);
}

struct ends {
	obs_output_t *output;
	long calls;
};

/* Ends the capture until one end found the last end thread finished and was
 * held after its join. */
static void *end_until_held(void *param)
{
	struct ends *ends = param;
	hold_after_join = true;
	while (hold_after_join) {
		obs_output_end_data_capture(ends->output);
		ends->calls++;
	}
	return NULL;
}

/* Every end of an encoded output that did not start its capture starts a
 * thread, for the encoders that never started, unless one runs. */
static void two_ends_start_one_thread(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	long created_before = os_atomic_load_long(&created);
	long joined_before = os_atomic_load_long(&joined);
	obs_output_t *out = obs_output_create(ENCODED_ID, "encoded thread owner output", NULL, NULL);
	assert_non_null(out);
	assert_true(obs_output_get_flags(out) & OBS_OUTPUT_ENCODED);
	stop_signals = 0;
	signal_handler_connect(obs_output_get_signal_handler(out), "stop", count_stop, NULL);

	struct ends ends = {.output = out};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, end_until_held, &ends), 0);
	assert_int_equal(os_event_timedwait(held, WAIT_MS), 0);
	obs_output_end_data_capture(out);
	os_event_signal(other_ended);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_false(other_waited);
	assert_int_equal(os_atomic_load_long(&stop_signals), ends.calls + 1);

	obs_output_release(out);
	assert_int_equal(rec.destroys, 1);
	/* The destroy joins the last end thread. */
	assert_int_equal(os_atomic_load_long(&created) - created_before, os_atomic_load_long(&joined) - joined_before);
}

static volatile bool asked_to_begin;

static void ask_to_begin(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	/* Time for the creator of this thread to store its handle. */
	os_sleep_ms(50);
	obs_output_can_begin_data_capture(calldata_ptr(cd, "output"), 0);
	os_atomic_set_bool(&asked_to_begin, true);
}

static void an_end_thread_that_asks_to_begin_is_joined(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	long created_before = os_atomic_load_long(&created);
	long joined_before = os_atomic_load_long(&joined);
	obs_output_t *out = create(ATTEMPT_CONNECTS, 60);
	signal_handler_connect(obs_output_get_signal_handler(out), "deactivate", ask_to_begin, NULL);
	os_atomic_set_bool(&asked_to_begin, false);
	assert_true(obs_output_start(out));
	obs_output_stop(out);
	for (int ms = 0; ms < WAIT_MS && !os_atomic_load_bool(&asked_to_begin); ms++)
		os_sleep_ms(1);
	assert_true(os_atomic_load_bool(&asked_to_begin));

	obs_output_release(out);
	assert_int_equal(rec.destroys, 1);
	assert_int_equal(os_atomic_load_long(&created) - created_before, 1);
	assert_int_equal(os_atomic_load_long(&joined) - joined_before, 1);
}

/* ------------------------------------------------------------------------- */
/* an end after the destroy joined the output's threads (#7705) */

/* The strong references are gone, and the output's parts are still there. */
static void look_at_the_output(void *param, calldata_t *cd)
{
	obs_output_t *out = calldata_ptr(cd, "output");
	obs_output_t *refs[] = {obs_output_get_ref(out), obs_weak_output_get_output(rec.weak)};
	if (refs[0] || refs[1])
		rec.referenced_in_handler = true;
	if (obs_output_get_video_encoder(out) != rec.encoder)
		rec.unlinked_in_handler = true;
	os_atomic_inc_long(param);
}

static void end_in_the_plugin_s_destroy(enum end_in_destroy end)
{
	struct video_output_info voi = {
		.name = "thread owner video",
		.format = VIDEO_FORMAT_I420,
		.fps_num = 30,
		.fps_den = 1,
		.width = 64,
		.height = 64,
		.range = VIDEO_RANGE_PARTIAL,
		.colorspace = VIDEO_CS_709,
		.cache_size = 4,
	};
	video_t *video;
	volatile long stops = 0;
	volatile long deactivates = 0;
	assert_int_equal(video_output_open(&video, &voi), VIDEO_OUTPUT_SUCCESS);
	rec.encoder = obs_video_encoder_create(ENCODER_ID, "thread owner encoder", NULL, NULL);
	assert_non_null(rec.encoder);
	obs_encoder_set_video(rec.encoder, video);

	rec.end_in_destroy = end;
	rec.created_in_destroy = -1;
	rec.active_after_end = true;
	obs_output_t *out = obs_output_create(VIDEO_ID, "thread owner output", NULL, NULL);
	assert_non_null(out);
	obs_output_set_video_encoder(out, rec.encoder);
	rec.weak = obs_output_get_weak_output(out);
	signal_handler_t *signals = obs_output_get_signal_handler(out);
	signal_handler_connect(signals, "stop", look_at_the_output, (void *)&stops);
	signal_handler_connect(signals, "deactivate", look_at_the_output, (void *)&deactivates);

	obs_output_release(out);
	assert_int_equal(rec.destroys, 1);
	obs_weak_output_release(rec.weak);
	obs_encoder_release(rec.encoder);
	video_output_close(video);

	assert_int_equal(rec.created_in_destroy, 0);
	assert_int_equal(os_atomic_load_long(&stops), 1);
	assert_int_equal(os_atomic_load_long(&deactivates), end == END_OF_NONE ? 0 : 1);
	assert_false(rec.referenced_in_handler);
	assert_false(rec.unlinked_in_handler);
	assert_false(rec.active_after_end);
}

static void an_end_of_a_capture_in_the_plugin_s_destroy_starts_no_thread(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	end_in_the_plugin_s_destroy(END_OF_A_CAPTURE);
}

/* As the end of a connect or send thread that the plugin's destroy joins. */
static void an_end_on_a_thread_that_the_destroy_joins_starts_no_thread(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	end_in_the_plugin_s_destroy(END_ON_A_THREAD);
}

static void an_end_of_no_capture_in_the_plugin_s_destroy_starts_no_thread(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	end_in_the_plugin_s_destroy(END_OF_NONE);
}

/* ------------------------------------------------------------------------- */
/* a last release while a call is inside the output (#7919) */

static void assert_destroyed_after_the_handler(void)
{
	assert_int_equal(os_event_timedwait(destroyed, WAIT_MS), 0);
	assert_true(os_atomic_load_bool(&rec.handler_returned));
	assert_false(os_atomic_load_bool(&rec.destroyed_inside));
	assert_int_equal(rec.destroys, 1);
}

static void a_release_and_a_queue_wait_inside_a_stop_finish(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	obs_output_t *out = create(ATTEMPT_CONNECTS, 60);
	rec.release_in = "stop";
	rec.wait_for_queue = true;
	assert_true(obs_output_start(out));
	obs_output_stop(out);
	assert_destroyed_after_the_handler();
}

static void a_release_and_a_queue_wait_on_the_reconnect_thread_finish(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	obs_output_t *out = create(ATTEMPT_DROPS, 0);
	rec.release_in = "reconnect";
	rec.wait_for_queue = true;
	assert_true(obs_output_start(out));
	drop_connection(out);
	assert_destroyed_after_the_handler();
}

/* A destroy on the end thread would join its own thread. */
static void a_release_and_a_queue_wait_on_the_end_thread_finish(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	obs_output_t *out = create(ATTEMPT_CONNECTS, 60);
	rec.release_in = "deactivate";
	rec.wait_for_queue = true;
	assert_true(obs_output_start(out));
	obs_output_stop(out);
	assert_destroyed_after_the_handler();
}

/* An end that no obs_output_stop() is around, as a plugin's thread makes it. */
static void release_in_the_stop_of_an_end(const char *id, bool ended_before)
{
	/* before the first end, whose thread still sends when the handler is there */
	rec.release_in = "stop";
	rec.wait_for_queue = true;
	obs_output_t *out = obs_output_create(id, "thread owner output", NULL, NULL);
	assert_non_null(out);
	if (ended_before) {
		obs_output_set_service(out, service);
		assert_true(obs_output_start(out));
		obs_output_end_data_capture(out);
	}
	signal_handler_connect_global(obs_output_get_signal_handler(out), on_signal, NULL);
	obs_output_end_data_capture(out);
	assert_destroyed_after_the_handler();
}

static void a_release_and_a_queue_wait_in_an_inactive_end_finish(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	release_in_the_stop_of_an_end(ENCODED_ID, false);
}

static void a_release_and_a_queue_wait_in_a_second_end_finish(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	release_in_the_stop_of_an_end(OUTPUT_ID, true);
}

/* ------------------------------------------------------------------------- */
/* a stop while the capture of a dropped connection still ends (#7927) */

static void *network_thread_that_holds_the_end(void *param)
{
	/* The end thread is the first one libobs creates for a disconnect. */
	hold_next_thread = true;
	return network_thread(param);
}

/* An output that waits to reconnect. Its end thread exists and does not run. */
static obs_output_t *create_dropped_with_the_end_held(void)
{
	obs_output_t *out = create(ATTEMPT_CONNECTS, 60);
	rec.silent_stop = true;
	stop_signals = 0;
	signal_handler_connect(obs_output_get_signal_handler(out), "stop", count_stop, NULL);
	assert_true(obs_output_start(out));
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, network_thread_that_holds_the_end, out), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_true(obs_output_reconnecting(out));
	return out;
}

static void release_after_one_stop(obs_output_t *out)
{
	wait_inactive(out);
	obs_output_release(out);
	assert_int_equal(os_event_timedwait(destroyed, WAIT_MS), 0);
	assert_int_equal(os_atomic_load_long(&stop_signals), 1);
	assert_int_equal(rec.destroys, 1);
	assert_int_equal(rec.starts, 1);
}

static void the_end_thread_finishes_a_stop_that_waits_for_it(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	obs_output_t *out = create_dropped_with_the_end_held();
	/* It returns although the end thread cannot. */
	obs_output_stop(out);
	assert_int_equal(os_atomic_load_long(&stop_signals), 0);
	os_event_signal(let_run);
	assert_int_equal(os_event_timedwait(stopped, WAIT_MS), 0);
	release_after_one_stop(out);
	assert_string_equal(events,
			    "activate@test start@test starting@test reconnect@network stopping@test stop@other ");
}

static void *let_run_later(void *param)
{
	UNUSED_PARAMETER(param);
	os_sleep_ms(100);
	os_event_signal(let_run);
	return NULL;
}

static void a_release_while_the_capture_ends_sends_stop(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	obs_output_t *out = create_dropped_with_the_end_held();
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, let_run_later, NULL), 0);
	obs_output_release(out);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_int_equal(rec.destroys, 1);
	assert_int_equal(os_atomic_load_long(&stop_signals), 1);
}

/* The plugin answers first: the end thread owes nothing any more. */
static void a_plugin_that_answers_before_the_end_thread_is_the_only_one(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	obs_output_t *out = create_dropped_with_the_end_held();
	obs_output_stop(out);
	obs_output_signal_stop(out, OBS_OUTPUT_SUCCESS);
	assert_int_equal(os_atomic_load_long(&stop_signals), 1);
	os_event_signal(let_run);
	release_after_one_stop(out);
}

static void signal_event(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(cd);
	os_event_signal(param);
}

/* Lets the held end thread run, and returns once the capture has ended. The
 * output still waits to reconnect. */
static void end_the_capture(obs_output_t *out)
{
	os_event_t *deactivated;
	assert_int_equal(os_event_init(&deactivated, OS_EVENT_TYPE_MANUAL), 0);
	signal_handler_t *signals = obs_output_get_signal_handler(out);
	signal_handler_connect(signals, "deactivate", signal_event, deactivated);
	os_event_signal(let_run);
	assert_int_equal(os_event_timedwait(deactivated, WAIT_MS), 0);
	signal_handler_disconnect(signals, "deactivate", signal_event, deactivated);
	os_event_destroy(deactivated);
}

/* libobs answers first, in the end thread or in the stop itself. */
static void a_plugin_that_answers_after_libobs_sends_no_second_stop(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	for (int ended = 0; ended < 2; ended++) {
		rec.starts = 0;
		rec.destroys = 0;
		os_event_reset(let_run);
		os_event_reset(stopped);
		os_event_reset(destroyed);
		obs_output_t *out = create_dropped_with_the_end_held();
		if (ended)
			end_the_capture(out);
		obs_output_stop(out);
		os_event_signal(let_run);
		assert_int_equal(os_event_timedwait(stopped, WAIT_MS), 0);
		wait_inactive(out);
		obs_output_signal_stop(out, OBS_OUTPUT_SUCCESS);
		release_after_one_stop(out);
	}
}

static void *start_after_the_answer(void *param)
{
	os_event_wait(stop_answered);
	/* It fails, after the stop is over. */
	return (void *)(uintptr_t)obs_output_start(param);
}

static void a_start_inside_the_plugin_s_stop_gets_no_stop(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	assert_int_equal(os_event_init(&stop_answered, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&started_in_stop, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&stop_over, OS_EVENT_TYPE_MANUAL), 0);
	obs_output_t *out = create_dropped_with_the_end_held();
	end_the_capture(out);
	rec.silent_stop = false;
	rec.start_in_stop = true;
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, start_after_the_answer, out), 0);

	obs_output_stop(out);
	long sent = os_atomic_load_long(&stop_signals);
	os_event_signal(stop_over);
	void *started;
	assert_int_equal(pthread_join(thread, &started), 0);
	rec.start_in_stop = false;
	obs_output_release(out);
	assert_int_equal(os_event_timedwait(destroyed, WAIT_MS), 0);
	os_event_destroy(stop_answered);
	os_event_destroy(started_in_stop);
	os_event_destroy(stop_over);
	assert_null(started);
	assert_int_equal(rec.starts, 2);
	assert_int_equal(sent, 1);
	assert_int_equal(os_atomic_load_long(&stop_signals), 1);
}

/* ------------------------------------------------------------------------- */
/* a stop while the drop of the connection is on its way (#7880) */

static os_event_t *asked;

/* libobs asks whether to reconnect, and the network thread hears yes once the
 * test says so. It asks for the plugin's own "stop" as well. */
static bool reconnect_after_let_run(void *data, obs_output_t *output, int code)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(output);
	UNUSED_PARAMETER(code);
	if (role == ROLE_NETWORK) {
		os_event_signal(asked);
		os_event_wait(let_run);
	}
	return true;
}

/* The output could be started again, and does not start by itself. */
static void assert_stopped_for_good(obs_output_t *out)
{
	assert_int_equal(os_event_timedwait(stopped, WAIT_MS), 0);
	wait_inactive(out);
	assert_false(obs_output_reconnecting(out));
	os_sleep_ms(200);
	assert_int_equal(rec.starts, 1);
	assert_int_equal(os_atomic_load_long(&stop_signals), 1);

	/* A start waits for the stop to end, which it has. */
	rec.silent_stop = false;
	rec.dropping_stop = false;
	assert_true(obs_output_start(out));
	assert_int_equal(rec.starts, 2);
	obs_output_stop(out);
	wait_inactive(out);
	assert_int_equal(os_atomic_load_long(&stop_signals), 2);
	obs_output_release(out);
	assert_int_equal(os_event_timedwait(destroyed, WAIT_MS), 0);
	assert_int_equal(rec.destroys, 1);
}

static void stop_before_the_reconnect(bool silent)
{
	obs_output_t *out = create(ATTEMPT_CONNECTS, 0);
	rec.silent_stop = silent;
	stop_signals = 0;
	signal_handler_connect(obs_output_get_signal_handler(out), "stop", count_stop, NULL);
	obs_output_set_reconnect_callback(out, reconnect_after_let_run, NULL);
	assert_true(obs_output_start(out));
	assert_int_equal(os_event_init(&asked, OS_EVENT_TYPE_MANUAL), 0);
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, network_thread, out), 0);
	assert_int_equal(os_event_timedwait(asked, WAIT_MS), 0);
	obs_output_stop(out);
	os_event_signal(let_run);
	assert_int_equal(pthread_join(thread, NULL), 0);
	os_event_destroy(asked);
	obs_output_set_reconnect_callback(out, NULL, NULL);
	assert_stopped_for_good(out);
}

/* #3799: the plugin's stop sends "stop" itself. */
static void a_stop_before_the_reconnect_is_not_undone(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	stop_before_the_reconnect(false);
}

/* #3739: the plugin's stop only sets a flag, and no packet comes to see it. */
static void a_silent_stop_before_the_reconnect_is_not_undone(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	stop_before_the_reconnect(true);
}

static void a_stop_answered_with_a_dropped_connection_stops(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	obs_output_t *out = create(ATTEMPT_CONNECTS, 0);
	rec.dropping_stop = true;
	stop_signals = 0;
	signal_handler_connect(obs_output_get_signal_handler(out), "stop", count_stop, NULL);
	assert_true(obs_output_start(out));
	obs_output_stop(out);
	assert_stopped_for_good(out);
}

/* ------------------------------------------------------------------------- */
/* The reason a "stop" carries (#7884) */

static volatile long first_stop_code;

static void record_stop_code(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	if (os_atomic_inc_long(&stop_signals) == 1)
		os_atomic_set_long(&first_stop_code, (long)calldata_int(cd, "code"));
	os_event_signal(stopped);
}

static void *error_thread(void *param)
{
	role = ROLE_NETWORK;
	obs_output_signal_stop(param, OBS_OUTPUT_ERROR);
	return NULL;
}

/* The network thread has stored its error and waits, before its "stop" is
 * built, until the test lets it go. It does not reconnect. */
static bool hold_then_refuse(void *data, obs_output_t *output, int code)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(output);
	UNUSED_PARAMETER(code);
	if (role == ROLE_NETWORK) {
		os_event_signal(asked);
		os_event_wait(let_run);
	}
	return false;
}

static obs_output_t *watch_stop_codes(void)
{
	obs_output_t *out = create(ATTEMPT_CONNECTS, 0);
	stop_signals = 0;
	first_stop_code = 1;
	signal_handler_connect(obs_output_get_signal_handler(out), "stop", record_stop_code, NULL);
	return out;
}

/* The first "stop" carries `code`, and the output is over. `stops` "stop"s
 * came in all. */
static void assert_stops_with(obs_output_t *out, long stops, long code)
{
	assert_int_equal(os_event_timedwait(stopped, WAIT_MS), 0);
	wait_inactive(out);
	os_sleep_ms(200);
	assert_int_equal(os_atomic_load_long(&stop_signals), stops);
	assert_int_equal(os_atomic_load_long(&first_stop_code), code);
	obs_output_release(out);
	assert_int_equal(os_event_timedwait(destroyed, WAIT_MS), 0);
	assert_int_equal(rec.destroys, 1);
}

/* The control: nothing else stops the output, and its "stop" carries the
 * plugin's error. */
static void a_plugin_error_is_the_reason_of_its_stop(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	obs_output_t *out = watch_stop_codes();
	assert_true(obs_output_start(out));
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, error_thread, out), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_stops_with(out, 1, OBS_OUTPUT_ERROR);
}

/* The plugin stores its error, and the user's forced stop comes before the
 * "stop" is built. The forced stop cleared the code, and the "stop" said
 * success: the frontend showed no error for an output that failed. */
static void plugin_error_then_forced_stop(bool silent)
{
	obs_output_t *out = watch_stop_codes();
	rec.silent_stop = silent;
	obs_output_set_reconnect_callback(out, hold_then_refuse, NULL);
	assert_true(obs_output_start(out));
	assert_int_equal(os_event_init(&asked, OS_EVENT_TYPE_MANUAL), 0);
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, error_thread, out), 0);
	assert_int_equal(os_event_timedwait(asked, WAIT_MS), 0);
	obs_output_force_stop(out);
	os_event_signal(let_run);
	assert_int_equal(pthread_join(thread, NULL), 0);
	os_event_destroy(asked);
	obs_output_set_reconnect_callback(out, NULL, NULL);
	/* An answering plugin ends the capture first, and the network thread's
	 * end that comes after sends a second "stop", as in the C. */
	assert_stops_with(out, silent ? 1 : 2, OBS_OUTPUT_ERROR);
}

static void a_plugin_error_before_a_forced_stop_is_its_reason(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	plugin_error_then_forced_stop(true);
}

/* The plugin's stop answers with success after its error: an error that waits
 * for its "stop" is not replaced by a success, and the first "stop" carries it. */
static void a_success_answer_does_not_replace_a_waiting_error(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	plugin_error_then_forced_stop(false);
}

/* The forced stop comes first and the plugin answers it with an error: the
 * plugin's error is the reason, as in the C. */
static void an_error_answer_to_a_forced_stop_is_its_reason(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	obs_output_t *out = watch_stop_codes();
	rec.error_stop = true;
	assert_true(obs_output_start(out));
	obs_output_force_stop(out);
	assert_stops_with(out, 1, OBS_OUTPUT_ERROR);
}

/* ------------------------------------------------------------------------- */

/* A handler that stays in its call until the test lets it go. */
static os_event_t *in_handler;
static os_event_t *let_go;

static void hold_in_handler(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(cd);
	os_event_signal(in_handler);
	os_event_timedwait(let_go, WAIT_MS);
}

static void *end_thread(void *param)
{
	obs_output_end_data_capture(param);
	return NULL;
}

static obs_output_t *create_held_in_an_end(pthread_t *thread)
{
	assert_int_equal(os_event_init(&in_handler, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&let_go, OS_EVENT_TYPE_MANUAL), 0);
	obs_output_t *out = obs_output_create(ENCODED_ID, "held output", NULL, NULL);
	assert_non_null(out);
	signal_handler_connect(obs_output_get_signal_handler(out), "stop", hold_in_handler, NULL);
	assert_int_equal(pthread_create(thread, NULL, end_thread, out), 0);
	assert_int_equal(os_event_timedwait(in_handler, WAIT_MS), 0);
	return out;
}

static void a_release_beside_a_call_leaves_the_output_to_it(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	pthread_t thread;
	obs_output_t *out = create_held_in_an_end(&thread);
	/* It returns although the call cannot. */
	obs_output_release(out);
	assert_int_equal(os_atomic_load_long(&rec.destroys), 0);
	while (obs_wait_for_destroy_queue())
		;
	assert_int_equal(os_atomic_load_long(&rec.destroys), 0);
	os_event_signal(let_go);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_int_equal(os_event_timedwait(destroyed, WAIT_MS), 0);
	assert_int_equal(rec.destroys, 1);
	os_event_destroy(in_handler);
	os_event_destroy(let_go);
}

static void *let_go_later(void *param)
{
	UNUSED_PARAMETER(param);
	os_sleep_ms(100);
	os_event_signal(let_go);
	return NULL;
}

static void shutdown_in_handler(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(cd);
	if (rec.shutdown_in == SHUTDOWN_IN_HANDLER)
		shutdown_inside();
}

static void *stop_output(void *param)
{
	obs_output_stop(param);
	return NULL;
}

/* obs_shutdown() from inside a stop of an output (#7878) would wait for that
 * stop to end, which it never does, and would then free the core under the
 * stop. libobs refuses it with an error, and the core stays as it was: the
 * output starts and stops again, and the last case shuts down normally. */
static void a_shutdown_inside_a_stop_is_refused(enum shutdown_in where)
{
	obs_output_t *out = create(ATTEMPT_CONNECTS, 0);
	signal_handler_connect(obs_output_get_signal_handler(out), "stop", shutdown_in_handler, NULL);
	assert_true(obs_output_start(out));
	rec.shutdown_in = where;

	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, stop_output, out), 0);
	if (os_event_timedwait(shutdown_back, WAIT_MS) != 0) {
		/* The stop waits for itself: nothing after this can run. */
		fprintf(stderr, "obs_shutdown() inside the stop did not return\n");
		_exit(1);
	}
	assert_int_equal(pthread_join(thread, NULL), 0);
	rec.shutdown_in = SHUTDOWN_NOWHERE;
	assert_true(os_atomic_load_bool(&rec.shutdown_returned));
	assert_true(os_atomic_load_bool(&shutdown_refusal_logged));
	assert_true(obs_initialized());
	wait_inactive(out);

	/* a first start again, not a reconnect */
	os_atomic_set_long(&rec.starts, 0);
	assert_true(obs_output_start(out));
	assert_true(obs_output_active(out));
	obs_output_stop(out);
	wait_inactive(out);
	obs_output_release(out);
	assert_int_equal(os_event_timedwait(destroyed, WAIT_MS), 0);
	assert_int_equal(rec.destroys, 1);
}

static void a_shutdown_in_the_plugin_s_stop_is_refused(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	a_shutdown_inside_a_stop_is_refused(SHUTDOWN_IN_STOP);
}

static void a_shutdown_in_a_stop_handler_is_refused(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	a_shutdown_inside_a_stop_is_refused(SHUTDOWN_IN_HANDLER);
}

/* The last case: it shuts libobs down. */
static void a_shutdown_waits_for_an_output_that_was_left_to_a_call(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up || c_reference())
		skip();
	pthread_t thread, other;
	obs_output_t *out = create_held_in_an_end(&thread);
	obs_output_release(out);
	assert_int_equal(os_atomic_load_long(&rec.destroys), 0);
	assert_int_equal(pthread_create(&other, NULL, let_go_later, NULL), 0);
	obs_service_release(service);
	obs_shutdown();
	obs_up = false;
	assert_int_equal(os_atomic_load_long(&rec.destroys), 1);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_int_equal(pthread_join(other, NULL), 0);
	os_event_destroy(in_handler);
	os_event_destroy(let_go);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(a_reconnect_that_succeeds_and_a_stop_signal_in_order, setup, teardown),
		cmocka_unit_test_setup_teardown(a_stop_during_the_wait_signals_on_the_stopping_thread, setup, teardown),
		cmocka_unit_test_setup_teardown(a_release_during_the_wait_stops_without_a_stopping_signal, setup,
						teardown),
		cmocka_unit_test_setup_teardown(a_stop_in_the_start_of_an_attempt_returns, setup, teardown),
		cmocka_unit_test_setup_teardown(stops_and_a_release_race_with_the_attempts, setup, teardown),
		cmocka_unit_test_setup_teardown(every_reconnect_thread_is_joined, setup, teardown),
		cmocka_unit_test_setup_teardown(the_last_release_on_the_reconnect_thread_is_safe, setup, teardown),
		cmocka_unit_test_setup_teardown(the_last_release_inside_a_stop_is_safe, setup, teardown),
		cmocka_unit_test_setup_teardown(two_ends_start_one_thread, setup, teardown),
		cmocka_unit_test_setup_teardown(an_end_thread_that_asks_to_begin_is_joined, setup, teardown),
		cmocka_unit_test_setup_teardown(an_end_of_a_capture_in_the_plugin_s_destroy_starts_no_thread, setup,
						teardown),
		cmocka_unit_test_setup_teardown(an_end_on_a_thread_that_the_destroy_joins_starts_no_thread, setup,
						teardown),
		cmocka_unit_test_setup_teardown(an_end_of_no_capture_in_the_plugin_s_destroy_starts_no_thread, setup,
						teardown),
		cmocka_unit_test_setup_teardown(a_release_and_a_queue_wait_inside_a_stop_finish, setup, teardown),
		cmocka_unit_test_setup_teardown(a_release_and_a_queue_wait_on_the_reconnect_thread_finish, setup,
						teardown),
		cmocka_unit_test_setup_teardown(a_release_and_a_queue_wait_on_the_end_thread_finish, setup, teardown),
		cmocka_unit_test_setup_teardown(a_release_and_a_queue_wait_in_an_inactive_end_finish, setup, teardown),
		cmocka_unit_test_setup_teardown(a_release_and_a_queue_wait_in_a_second_end_finish, setup, teardown),
		cmocka_unit_test_setup_teardown(a_release_beside_a_call_leaves_the_output_to_it, setup, teardown),
		cmocka_unit_test_setup_teardown(the_end_thread_finishes_a_stop_that_waits_for_it, setup, teardown),
		cmocka_unit_test_setup_teardown(a_release_while_the_capture_ends_sends_stop, setup, teardown),
		cmocka_unit_test_setup_teardown(a_plugin_that_answers_before_the_end_thread_is_the_only_one, setup,
						teardown),
		cmocka_unit_test_setup_teardown(a_plugin_that_answers_after_libobs_sends_no_second_stop, setup,
						teardown),
		cmocka_unit_test_setup_teardown(a_start_inside_the_plugin_s_stop_gets_no_stop, setup, teardown),
		cmocka_unit_test_setup_teardown(a_stop_before_the_reconnect_is_not_undone, setup, teardown),
		cmocka_unit_test_setup_teardown(a_silent_stop_before_the_reconnect_is_not_undone, setup, teardown),
		cmocka_unit_test_setup_teardown(a_stop_answered_with_a_dropped_connection_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(a_plugin_error_is_the_reason_of_its_stop, setup, teardown),
		cmocka_unit_test_setup_teardown(a_plugin_error_before_a_forced_stop_is_its_reason, setup, teardown),
		cmocka_unit_test_setup_teardown(a_success_answer_does_not_replace_a_waiting_error, setup, teardown),
		cmocka_unit_test_setup_teardown(an_error_answer_to_a_forced_stop_is_its_reason, setup, teardown),
		cmocka_unit_test_setup_teardown(a_shutdown_in_the_plugin_s_stop_is_refused, setup, teardown),
		cmocka_unit_test_setup_teardown(a_shutdown_in_a_stop_handler_is_refused, setup, teardown),
		cmocka_unit_test_setup_teardown(a_shutdown_waits_for_an_output_that_was_left_to_a_call, setup,
						teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
