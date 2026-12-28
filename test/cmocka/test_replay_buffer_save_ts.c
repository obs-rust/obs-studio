/* The replay buffer's save timestamp (save_ts) is written by the thread that
 * asks for a save and read and cleared by the encoder's packet callback
 * (#8046). This test pauses the encoder thread at the join before it clears
 * the request, asks for another save from the requesting thread, and checks
 * that the newer request survives the completion of the earlier one and
 * starts its own save later.
 *
 * obs-ffmpeg-mux.c is built into the test. The mux thread is replaced by a
 * worker that waits until the test lets it finish, so the test controls when
 * an active mux ends. No display or OBS core is needed.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>
#include <cmocka.h>

#include "plugins/obs-ffmpeg/build/obs-ffmpeg-mux.pch.h"

static int test_pthread_create(pthread_t *thread, void *arg);
static int test_pthread_join(pthread_t thread);
static uint64_t test_gettime_ns(void);

#define pthread_create(thread, attr, start, arg) test_pthread_create((thread), (arg))
#define pthread_join(thread, retval) test_pthread_join((thread))
#define os_gettime_ns test_gettime_ns
#include "plugins/obs-ffmpeg/obs-ffmpeg-mux.c.h"
#undef os_gettime_ns
#undef pthread_join
#undef pthread_create

#define USEC 1000ULL
#define FIRST_TS INT64_C(1000000)
#define SECOND_TS INT64_C(2000000)
#define PACKET_TS INT64_C(3000000)

static signal_handler_t *signals;
static char fake_output;
static char fake_encoder;
static int saving_calls;
static bool encoder_paused;
static uint64_t fake_time_ns;
static bool join_hook_armed;
static int join_hook_calls;
static int mux_threads_created;
static os_event_t *join_reached;
static os_event_t *join_release;
static os_event_t *mux_release;
static os_event_t *mux_finished;

const char *obs_module_text(const char *text)
{
	return text;
}

const char *obs_output_get_name(const obs_output_t *output)
{
	(void)output;
	return "replay";
}

signal_handler_t *obs_output_get_signal_handler(const obs_output_t *output)
{
	(void)output;
	return signals;
}

obs_encoder_t *obs_output_get_video_encoder(const obs_output_t *output)
{
	(void)output;
	return (obs_encoder_t *)&fake_encoder;
}

bool obs_encoder_paused(const obs_encoder_t *encoder)
{
	(void)encoder;
	return encoder_paused;
}

static void on_saving(void *data, calldata_t *cd)
{
	(void)data;
	(void)cd;
	saving_calls++;
}

static void ignore_log(int level, const char *format, va_list args, void *data)
{
	(void)level;
	(void)format;
	(void)args;
	(void)data;
}

static uint64_t test_gettime_ns(void)
{
	return fake_time_ns;
}

static void *finished_thread(void *arg)
{
	(void)arg;
	return NULL;
}

static void *fake_mux_thread(void *arg)
{
	struct ffmpeg_muxer *stream = arg;

	os_event_wait(mux_release);
	for (size_t i = 0; i < stream->mux_packets.num; i++)
		obs_encoder_packet_release(&stream->mux_packets.array[i]);
	da_free(stream->mux_packets);
	os_atomic_set_bool(&stream->muxing, false);
	os_event_signal(mux_finished);
	return NULL;
}

static int test_pthread_create(pthread_t *thread, void *arg)
{
	mux_threads_created++;
	return pthread_create(thread, NULL, fake_mux_thread, arg);
}

static int test_pthread_join(pthread_t thread)
{
	if (join_hook_armed) {
		join_hook_calls++;
		os_event_signal(join_reached);
		os_event_wait(join_release);
	}
	return pthread_join(thread, NULL);
}

static struct ffmpeg_muxer *new_stream(void)
{
	struct ffmpeg_muxer *stream = bzalloc(sizeof(*stream));
	stream->output = (obs_output_t *)&fake_output;
	os_atomic_set_bool(&stream->active, true);
	return stream;
}

static void request_save(struct ffmpeg_muxer *stream, int64_t ts_usec)
{
	fake_time_ns = (uint64_t)ts_usec * USEC;
	save_replay_proc(stream, NULL);
}

static void send_packet(struct ffmpeg_muxer *stream, int64_t sys_dts_usec)
{
	struct encoder_packet packet = {0};
	packet.type = OBS_ENCODER_VIDEO;
	packet.pts = sys_dts_usec;
	packet.dts = sys_dts_usec;
	packet.dts_usec = sys_dts_usec;
	packet.sys_dts_usec = sys_dts_usec;
	packet.timebase_num = 1;
	packet.timebase_den = 1000;
	replay_buffer_data(stream, &packet);
}

static void wait_for_mux_end(struct ffmpeg_muxer *stream)
{
	os_event_signal(mux_release);
	assert_int_equal(os_event_wait(mux_finished), 0);
	assert_false(os_atomic_load_bool(&stream->muxing));
}

static void finish_mux(struct ffmpeg_muxer *stream)
{
	if (!stream->mux_thread_joinable)
		return;
	os_event_signal(mux_release);
	assert_int_equal(pthread_join(stream->mux_thread, NULL), 0);
	stream->mux_thread_joinable = false;
}

static void *encoder_packet_thread(void *arg)
{
	send_packet(arg, PACKET_TS);
	return NULL;
}

static int setup(void **state)
{
	signals = signal_handler_create();
	signal_handler_add(signals, "void saving(ptr output)");
	signal_handler_connect(signals, "saving", on_saving, NULL);
	base_set_log_handler(ignore_log, NULL);

	assert_int_equal(os_event_init(&join_reached, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&join_release, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&mux_release, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&mux_finished, OS_EVENT_TYPE_AUTO), 0);

	saving_calls = 0;
	encoder_paused = false;
	fake_time_ns = 0;
	join_hook_armed = false;
	join_hook_calls = 0;
	mux_threads_created = 0;
	*state = new_stream();
	return 0;
}

static int teardown(void **state)
{
	struct ffmpeg_muxer *stream = *state;

	if (stream) {
		join_hook_armed = false;
		os_event_signal(join_release);
		if (stream->mux_thread_joinable) {
			os_event_signal(mux_release);
			pthread_join(stream->mux_thread, NULL);
			stream->mux_thread_joinable = false;
		}
		replay_buffer_clear(stream);
		da_free(stream->mux_packets);
		bfree(stream);
	}

	os_event_destroy(join_reached);
	os_event_destroy(join_release);
	os_event_destroy(mux_release);
	os_event_destroy(mux_finished);
	base_set_log_handler(NULL, NULL);
	signal_handler_destroy(signals);
	return 0;
}

/* A request stored while the encoder thread is between matching the packet
 * and clearing the matched request stays pending. The matched save still
 * starts, and the newer request starts a second save after that mux ends. */
static void a_newer_request_survives_the_earlier_save(void **state)
{
	struct ffmpeg_muxer *stream = *state;
	pthread_t previous_thread;
	pthread_t encoder_thread;
	int reached;

	assert_int_equal(pthread_create(&previous_thread, NULL, finished_thread, NULL), 0);
	stream->mux_thread = previous_thread;
	stream->mux_thread_joinable = true;

	request_save(stream, FIRST_TS);
	assert_true(stream->save_ts == FIRST_TS);

	os_event_reset(join_reached);
	os_event_reset(join_release);
	join_hook_armed = true;
	join_hook_calls = 0;

	assert_int_equal(pthread_create(&encoder_thread, NULL, encoder_packet_thread, stream), 0);

	reached = os_event_timedwait(join_reached, 5000);
	if (reached == 0) {
		request_save(stream, SECOND_TS);
	}
	os_event_signal(join_release);
	assert_int_equal(pthread_join(encoder_thread, NULL), 0);
	join_hook_armed = false;

	assert_int_equal(reached, 0);
	assert_int_equal(join_hook_calls, 1);
	assert_int_equal(saving_calls, 1);
	assert_int_equal(mux_threads_created, 1);
	assert_true(os_atomic_load_bool(&stream->muxing));
	assert_true(stream->save_ts == SECOND_TS);

	wait_for_mux_end(stream);

	/* The newer request now matches and starts its own save. */
	send_packet(stream, PACKET_TS);
	assert_int_equal(saving_calls, 2);
	assert_int_equal(mux_threads_created, 2);
	assert_true(stream->save_ts == 0);
	finish_mux(stream);
}

/* While a mux is active, a matching packet leaves the request pending
 * instead of starting a save or clearing it. */
static void an_active_mux_leaves_the_request_pending(void **state)
{
	struct ffmpeg_muxer *stream = *state;

	request_save(stream, FIRST_TS);
	send_packet(stream, PACKET_TS);
	assert_int_equal(saving_calls, 1);
	assert_int_equal(mux_threads_created, 1);
	assert_true(os_atomic_load_bool(&stream->muxing));
	assert_true(stream->save_ts == 0);

	request_save(stream, SECOND_TS);
	send_packet(stream, PACKET_TS);
	assert_int_equal(saving_calls, 1);
	assert_int_equal(mux_threads_created, 1);
	assert_true(stream->save_ts == SECOND_TS);

	wait_for_mux_end(stream);
	send_packet(stream, PACKET_TS);
	assert_int_equal(saving_calls, 2);
	assert_int_equal(mux_threads_created, 2);
	assert_true(stream->save_ts == 0);
	finish_mux(stream);
}

/* A request made while the encoder is paused is ignored and does not
 * replace a pending request; once unpaused, the pending request saves. */
static void a_paused_encoder_does_not_replace_a_request(void **state)
{
	struct ffmpeg_muxer *stream = *state;

	encoder_paused = true;
	request_save(stream, SECOND_TS);
	assert_true(stream->save_ts == 0);

	encoder_paused = false;
	request_save(stream, FIRST_TS);
	assert_true(stream->save_ts == FIRST_TS);

	encoder_paused = true;
	request_save(stream, SECOND_TS);
	assert_true(stream->save_ts == FIRST_TS);

	encoder_paused = false;
	send_packet(stream, PACKET_TS);
	assert_int_equal(saving_calls, 1);
	assert_int_equal(mux_threads_created, 1);
	assert_true(stream->save_ts == 0);
	finish_mux(stream);
}

/* Clearing the buffer drops a pending request; deactivating it does too. */
static void buffer_teardown_clears_a_pending_request(void **state)
{
	struct ffmpeg_muxer *stream = *state;

	request_save(stream, FIRST_TS);
	send_packet(stream, FIRST_TS - 1);
	assert_true(stream->save_ts == FIRST_TS);
	assert_int_equal(saving_calls, 0);
	assert_true(stream->packets.size > 0);

	replay_buffer_clear(stream);
	assert_true(stream->save_ts == 0);
	assert_int_equal(stream->packets.size, 0);

	send_packet(stream, PACKET_TS);
	assert_int_equal(saving_calls, 0);
	assert_int_equal(mux_threads_created, 0);
	assert_true(stream->save_ts == 0);

	request_save(stream, SECOND_TS);
	assert_true(stream->save_ts == SECOND_TS);
	deactivate_replay_buffer(stream, 0);
	assert_false(os_atomic_load_bool(&stream->active));
	assert_true(stream->save_ts == 0);
	assert_int_equal(stream->packets.size, 0);

	request_save(stream, FIRST_TS);
	assert_true(stream->save_ts == 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(a_newer_request_survives_the_earlier_save, setup, teardown),
		cmocka_unit_test_setup_teardown(an_active_mux_leaves_the_request_pending, setup, teardown),
		cmocka_unit_test_setup_teardown(a_paused_encoder_does_not_replace_a_request, setup, teardown),
		cmocka_unit_test_setup_teardown(buffer_teardown_clears_a_pending_request, setup, teardown),
	};
	return cmocka_run_group_tests_name("replay_buffer_save_ts", tests, NULL, NULL);
}
