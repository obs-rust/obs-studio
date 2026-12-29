/* A capture that follows the default device, on a server that does not say that
 * the default changed (obs-rust/obs-studio#4944): after a device was plugged
 * back in, PipeWire sometimes announces the device only. The capture stayed on
 * the old device then, and recorded silence.
 *
 * The real event and timer path of the plugin, without a sound server. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include "plugins/linux-pulseaudio/pulse-input.c.h"

/* The server's answer, and what the source did. */
static const char *default_sink;
static struct pulse_data *followed;
static bool source_alive;
static unsigned weak_refs;
static unsigned streams_ended;
static char recorded[64];
static int stream_token;

static struct {
	pulse_reconnected_cb cb;
	void *userdata;
	uint64_t delay_usec;
	unsigned calls;
} timer;

const char *obs_module_text(const char *text)
{
	return text;
}
int_fast32_t pulse_init(void)
{
	fail();
	return -1;
}
void pulse_unref(void)
{
	fail();
}
int_fast32_t pulse_get_source_info_list(pa_source_info_cb_t cb, void *userdata)
{
	(void)cb;
	(void)userdata;
	fail();
	return -1;
}
int_fast32_t pulse_get_sink_info_list(pa_sink_info_cb_t cb, void *userdata)
{
	(void)cb;
	(void)userdata;
	fail();
	return -1;
}
void pulse_add_reconnected_callback(pulse_reconnected_cb cb, void *userdata)
{
	(void)cb;
	(void)userdata;
	fail();
}
void pulse_remove_reconnected_callback(pulse_reconnected_cb cb, void *userdata)
{
	(void)cb;
	(void)userdata;
	fail();
}
void pulse_add_source_event_callback(pulse_source_event_cb cb, void *userdata)
{
	(void)cb;
	(void)userdata;
	fail();
}
void pulse_remove_source_event_callback(pulse_source_event_cb cb, void *userdata)
{
	(void)cb;
	(void)userdata;
	fail();
}
void __wrap_obs_source_set_async_compensation(obs_source_t *source, bool enabled)
{
	(void)source;
	(void)enabled;
	fail();
}

void pulse_lock(void) {}
void pulse_unlock(void) {}
void pulse_signal(int wait_for_accept)
{
	(void)wait_for_accept;
}
bool pulse_connected(void)
{
	return true;
}

int_fast32_t pulse_get_server_info(pa_server_info_cb_t cb, void *userdata)
{
	pa_server_info info = {.server_name = "test", .server_version = "test", .default_sink_name = default_sink};
	cb(NULL, &info, userdata);
	return 0;
}

int_fast32_t pulse_get_source_info(pa_source_info_cb_t cb, const char *name, void *userdata)
{
	pa_source_info info = {.name = name, .sample_spec = {PA_SAMPLE_FLOAT32LE, 48000, 2}};
	cb(NULL, &info, 0, userdata);
	cb(NULL, NULL, 1, userdata);
	return 0;
}

void pulse_call_later(pulse_reconnected_cb cb, void *userdata, void (*free_userdata)(void *), uint64_t delay_usec)
{
	assert_non_null(free_userdata);
	assert_null(timer.cb);
	timer.cb = cb;
	timer.userdata = userdata;
	timer.delay_usec = delay_usec;
	timer.calls++;
}

pa_stream *pulse_stream_new(const char *name, const pa_sample_spec *spec, const pa_channel_map *map)
{
	(void)name;
	(void)spec;
	(void)map;
	return (pa_stream *)&stream_token;
}
void pulse_stream_free(pa_stream *stream)
{
	assert_ptr_equal(stream, &stream_token);
	streams_ended++;
}

const char *__wrap_obs_source_get_name(const obs_source_t *source)
{
	(void)source;
	return "capture";
}
void __wrap_pa_stream_set_read_callback(pa_stream *stream, pa_stream_request_cb_t cb, void *userdata)
{
	(void)stream;
	(void)cb;
	(void)userdata;
}
void __wrap_pa_stream_set_state_callback(pa_stream *stream, pa_stream_notify_cb_t cb, void *userdata)
{
	(void)stream;
	(void)cb;
	(void)userdata;
}
int __wrap_pa_stream_connect_record(pa_stream *stream, const char *device, const pa_buffer_attr *attr,
				    pa_stream_flags_t flags)
{
	(void)stream;
	(void)attr;
	(void)flags;
	snprintf(recorded, sizeof(recorded), "%s", device);
	return 0;
}
pa_stream_state_t __wrap_pa_stream_get_state(const pa_stream *stream)
{
	(void)stream;
	return PA_STREAM_READY;
}
uint32_t __wrap_pa_stream_get_device_index(const pa_stream *stream)
{
	(void)stream;
	return 7;
}

void __wrap_obs_weak_source_addref(obs_weak_source_t *source)
{
	(void)source;
	weak_refs++;
}
void __wrap_obs_weak_source_release(obs_weak_source_t *source)
{
	(void)source;
	assert_true(weak_refs > 0);
	weak_refs--;
}
obs_source_t *__wrap_obs_weak_source_get_source(obs_weak_source_t *source)
{
	(void)source;
	return source_alive ? (obs_source_t *)followed : NULL;
}
void *__wrap_obs_obj_get_data(void *source)
{
	return source;
}
void __wrap_obs_source_release(obs_source_t *source)
{
	(void)source;
}
void __wrap_obs_queue_task(enum obs_task_type type, obs_task_t task, void *param, bool wait)
{
	assert_int_equal(type, OBS_TASK_UI);
	assert_false(wait);
	task(param);
}

/* ------------------------------------------------------------------------- */

static struct pulse_data capture;

/* A running capture of the monitor of sink "old". */
static void start(bool is_default)
{
	default_sink = "old";
	capture = (struct pulse_data){.device = bstrdup("old.monitor"), .is_default = is_default};
	capture.source = (obs_source_t *)&capture;
	capture.weak_source = (obs_weak_source_t *)&capture;
	capture.stream = (pa_stream *)&stream_token;
	snprintf(recorded, sizeof(recorded), "old.monitor");
	followed = &capture;
}

static int setup(void **state)
{
	(void)state;
	memset(&timer, 0, sizeof(timer));
	source_alive = true;
	weak_refs = 0;
	streams_ended = 0;
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	bfree(capture.device);
	memset(&capture, 0, sizeof(capture));
	return 0;
}

/* As pulse-wrapper hands them on: a device event without its facility. */
static void server_announces(pa_subscription_event_type_t type)
{
	pulse_source_event(capture.weak_source, type, 8);
}

static void fire_timer(void)
{
	pulse_reconnected_cb cb = timer.cb;
	assert_non_null(cb);
	timer.cb = NULL;
	cb(timer.userdata);
}

/* The new device becomes the default a moment after it appeared, and no event
 * says so. */
static void a_missed_default_is_found(void **state)
{
	(void)state;
	start(true);
	server_announces(PA_SUBSCRIPTION_EVENT_NEW);
	assert_string_equal(recorded, "old.monitor");
	assert_int_equal(timer.calls, 1);
	assert_int_equal(timer.delay_usec, PULSE_DEFAULT_RECHECK_USEC);

	default_sink = "new";
	fire_timer();
	assert_string_equal(recorded, "new.monitor");
	assert_int_equal(streams_ended, 1);
	assert_int_equal(timer.calls, 1);
	assert_int_equal(weak_refs, 0);
}

/* The usual case: the event comes, and the look afterwards changes nothing. */
static void an_announced_default_starts_one_stream(void **state)
{
	(void)state;
	start(true);
	server_announces(PA_SUBSCRIPTION_EVENT_NEW);
	default_sink = "new";
	server_announces(PA_SUBSCRIPTION_EVENT_SERVER | PA_SUBSCRIPTION_EVENT_CHANGE);
	assert_string_equal(recorded, "new.monitor");

	fire_timer();
	assert_string_equal(recorded, "new.monitor");
	assert_int_equal(streams_ended, 1);
	assert_int_equal(weak_refs, 0);
}

/* A device that does not become the default must not interrupt the capture. */
static void another_device_does_not_restart(void **state)
{
	(void)state;
	start(true);
	server_announces(PA_SUBSCRIPTION_EVENT_NEW);
	fire_timer();
	assert_string_equal(recorded, "old.monitor");
	assert_int_equal(streams_ended, 0);
	assert_int_equal(weak_refs, 0);
}

static void a_chosen_device_is_not_looked_at_again(void **state)
{
	(void)state;
	start(false);
	server_announces(PA_SUBSCRIPTION_EVENT_NEW);
	assert_int_equal(timer.calls, 0);
	assert_int_equal(streams_ended, 0);
	assert_int_equal(weak_refs, 0);
}

static void a_source_removed_meanwhile_is_left_alone(void **state)
{
	(void)state;
	start(true);
	server_announces(PA_SUBSCRIPTION_EVENT_NEW);
	default_sink = "new";
	source_alive = false;
	fire_timer();
	assert_string_equal(recorded, "old.monitor");
	assert_int_equal(weak_refs, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(a_missed_default_is_found, setup, teardown),
		cmocka_unit_test_setup_teardown(an_announced_default_starts_one_stream, setup, teardown),
		cmocka_unit_test_setup_teardown(another_device_does_not_restart, setup, teardown),
		cmocka_unit_test_setup_teardown(a_chosen_device_is_not_looked_at_again, setup, teardown),
		cmocka_unit_test_setup_teardown(a_source_removed_meanwhile_is_left_alone, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
