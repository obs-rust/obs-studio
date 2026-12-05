/* A failed RTMP connection must leave its connect thread joinable.
 *
 * connect_thread() reports a failed connection with obs_output_signal_stop(),
 * then detached itself and only then cleared stream->connecting. Plugins
 * such as Aitum Multistream release the output from the "stop" signal (on
 * the UI thread, queued). When rtmp_stream_destroy() or rtmp_stream_stop()
 * runs in that window it sees connecting == true and joins a thread that
 * has detached itself: undefined behaviour. Upstream OBS 32.0.4 crashes in
 * _pthread_join ("BUG IN CLIENT OF LIBPTHREAD: pthread_join() state
 * corruption"); OBS-Studio-Rust froze its UI in __ulock_wait while the other
 * outputs kept streaming.
 *
 * The test builds the real rtmp-stream.c into this executable with a fake
 * output whose service has no server URL, so the connect thread fails at
 * once without any network. A wrapper around pthread_detach() records
 * whether the connect thread was detached.
 */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <pthread.h>

int fake_pthread_detach(pthread_t thread);

#define obs_output_get_name fake_output_get_name
#define obs_output_get_proc_handler fake_output_get_proc_handler
#define obs_output_can_begin_data_capture fake_output_can_begin_data_capture
#define obs_output_initialize_encoders fake_output_initialize_encoders
#define obs_output_get_service fake_output_get_service
#define obs_service_get_connect_info fake_service_get_connect_info
#define obs_output_get_settings fake_output_get_settings
#define obs_output_get_audio_encoder fake_output_get_audio_encoder
#define obs_output_get_video_encoder2 fake_output_get_video_encoder2
#define obs_output_get_delay fake_output_get_delay
#define obs_output_set_last_error fake_output_set_last_error
#define obs_output_signal_stop fake_output_signal_stop
#define obs_output_end_data_capture fake_output_end_data_capture
#define pthread_detach fake_pthread_detach

#include "rtmp-stream.c"

#undef pthread_detach

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

/* ------------------------------------------------------------------------- */
/* fakes */

static int fake_output;  /* only its address is used */
static int fake_service; /* only its address is used */
static proc_handler_t *proc_handler;

static struct rtmp_stream *watched;
static volatile bool connect_thread_detached;
static int stop_code;
static bool hold_in_stop;
static os_event_t *in_stop;
static os_event_t *release_stop;

#define FAKE_OUTPUT ((obs_output_t *)&fake_output)

int fake_pthread_detach(pthread_t thread)
{
	if (watched && pthread_equal(thread, watched->connect_thread))
		connect_thread_detached = true;
	return pthread_detach(thread);
}

const char *fake_output_get_name(const obs_output_t *output)
{
	(void)output;
	return "connect thread test";
}

proc_handler_t *fake_output_get_proc_handler(const obs_output_t *output)
{
	(void)output;
	return proc_handler;
}

bool fake_output_can_begin_data_capture(const obs_output_t *output, uint32_t flags)
{
	(void)output;
	(void)flags;
	return true;
}

bool fake_output_initialize_encoders(obs_output_t *output, uint32_t flags)
{
	(void)output;
	(void)flags;
	return true;
}

obs_service_t *fake_output_get_service(const obs_output_t *output)
{
	(void)output;
	return (obs_service_t *)&fake_service;
}

/* No server URL: try_connect() fails with OBS_OUTPUT_BAD_PATH. */
const char *fake_service_get_connect_info(const obs_service_t *service, uint32_t type)
{
	(void)service;
	(void)type;
	return "";
}

obs_data_t *fake_output_get_settings(const obs_output_t *output)
{
	(void)output;
	return obs_data_create();
}

obs_encoder_t *fake_output_get_audio_encoder(const obs_output_t *output, size_t idx)
{
	(void)output;
	(void)idx;
	return NULL;
}

obs_encoder_t *fake_output_get_video_encoder2(const obs_output_t *output, size_t idx)
{
	(void)output;
	(void)idx;
	return NULL;
}

uint32_t fake_output_get_delay(const obs_output_t *output)
{
	(void)output;
	return 0;
}

void fake_output_set_last_error(obs_output_t *output, const char *message)
{
	(void)output;
	(void)message;
}

/* Runs on the connect thread, like the real "stop" signal. */
void fake_output_signal_stop(obs_output_t *output, int code)
{
	(void)output;
	stop_code = code;
	os_event_signal(in_stop);
	if (hold_in_stop)
		os_event_wait(release_stop);
}

void fake_output_end_data_capture(obs_output_t *output)
{
	(void)output;
}

/* ------------------------------------------------------------------------- */
/* helpers */

static struct rtmp_stream *start_failing_stream(bool hold)
{
	connect_thread_detached = false;
	stop_code = OBS_OUTPUT_SUCCESS;
	hold_in_stop = hold;
	assert_int_equal(os_event_init(&in_stop, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&release_stop, OS_EVENT_TYPE_MANUAL), 0);
	proc_handler = proc_handler_create();

	struct rtmp_stream *stream = rtmp_stream_create(NULL, FAKE_OUTPUT);
	assert_non_null(stream);
	watched = stream;
	assert_true(rtmp_stream_start(stream));
	assert_int_equal(os_event_timedwait(in_stop, 10000), 0);
	assert_int_equal(stop_code, OBS_OUTPUT_BAD_PATH);
	return stream;
}

static void finish(void)
{
	watched = NULL;
	os_event_destroy(in_stop);
	os_event_destroy(release_stop);
	proc_handler_destroy(proc_handler);
	proc_handler = NULL;
}

struct destroyer {
	struct rtmp_stream *stream;
	os_event_t *done;
};

/* What the plugin's queued obs_output_release() ends in, on another thread. */
static void *destroy_stream(void *data)
{
	struct destroyer *d = data;
	rtmp_stream_destroy(d->stream);
	os_event_signal(d->done);
	return NULL;
}

/* ------------------------------------------------------------------------- */
/* cases */

/* After a failed connection the connect thread is still joinable, and the
 * output's destroy joins it. */
static void failed_connect_stays_joinable(void **state)
{
	(void)state;
	struct rtmp_stream *stream = start_failing_stream(false);

	for (int i = 0; i < 1000 && connecting(stream); i++)
		os_sleep_ms(5);
	assert_false(connecting(stream));
	if (connect_thread_detached)
		fail_msg("the connect thread detached itself after a failed connection");

	rtmp_stream_destroy(stream);
	finish();
}

/* The report: the output is destroyed while the connect thread is still
 * reporting the failure (connecting is still true). Destroy must wait for
 * that thread and return, and the thread must not detach itself meanwhile. */
static void destroy_during_failure_report(void **state)
{
	(void)state;
	struct rtmp_stream *stream = start_failing_stream(true);
	assert_true(connecting(stream));

	struct destroyer d = {stream, NULL};
	assert_int_equal(os_event_init(&d.done, OS_EVENT_TYPE_MANUAL), 0);
	pthread_t destroyer_thread;
	assert_int_equal(pthread_create(&destroyer_thread, NULL, destroy_stream, &d), 0);

	/* Let destroy reach its join, then let the connect thread finish. */
	os_sleep_ms(100);
	os_event_signal(release_stop);

	bool returned = os_event_timedwait(d.done, 10000) == 0;
	if (!returned)
		fail_msg("rtmp_stream_destroy() did not return after a failed connection");
	pthread_join(destroyer_thread, NULL);
	os_event_destroy(d.done);
	if (connect_thread_detached)
		fail_msg("the connect thread detached itself while destroy was joining it");
	finish();
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(failed_connect_stays_joinable),
		cmocka_unit_test(destroy_during_failure_report),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
