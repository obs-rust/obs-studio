#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif

/*
 * An output that is stopped while it waits to reconnect must finish
 * stopping, and destroying it must return (#3739).
 *
 * A stream through the FFmpeg muxer (ffmpeg_mpegts_muxer, for example an SRT
 * server that does not answer, from OBS or from the source-record plugin)
 * fails to connect: the muxer ends its data capture and libobs waits to
 * reconnect. A stop in that wait goes to obs_output_actual_stop(), which
 * resets the stopping event and calls the output's stop. ffmpeg_mux_stop()
 * only sets its stopping flag: the stop ends with the next packet, and an
 * output whose data capture ended gets none. Nothing signals the stopping
 * event, and obs_output_destroy() waits on it forever: OBS does not exit.
 *
 * The cases stop an output while it waits to reconnect, with a stop that
 * only sets a flag (ffmpeg_muxer) and with a stop that ends the stop itself
 * when the output is not active (rtmp_output). Both must stop, signal "stop"
 * once and be destroyed. A control stops a connected output.
 *
 * An output released in that wait with no stop first (by a plugin, a script
 * or the shutdown order) must be stopped by its destroy too (#6503). The
 * destroy stopped only an active output, so it freed the output while the
 * reconnect thread still waited on its event, and the thread then started
 * the freed output. The destroy's stop must run and signal "stop" once.
 *
 * Two stops of the same output must not run at the same time (#6491). An
 * encoder error force-stops its outputs from the encode thread
 * (full_stop() -> obs_output_force_stop()) while a stop from the UI, a
 * script or obs-websocket may already be in obs_output_actual_stop(), which
 * had no guard: both ran the whole stop at once (the output's own stop
 * twice, da_clear() of the same array twice). The case parks the output's
 * stop on one thread and force-stops the output from another. The stops
 * must run one after the other, the forced one must still run (its stop
 * time 0 ends a stop that waits for a packet), and the output must stop and
 * signal "stop" once.
 *
 * The output's destroy must not run while a stop of it still runs (#6678).
 * A destroy whose forced stop finds another stop running leaves it pending
 * for that stop and returns at once. The destroy then waited only on the
 * stopping event, which the first stop's end of capture signals, and went
 * on to the plugin's destroy and the frees while that stop, and then the
 * pending one, still ran on the output. The case parks a stop, releases the
 * last reference on another thread, and has the parked stop end the
 * capture and then wait for the plugin's destroy. The plugin's destroy must
 * come only after every stop has returned, and no stop may run after it.
 *
 * A stop must wait for the reconnect thread that is running (#6503). The
 * reconnect thread detached itself through output->reconnect_thread, which
 * names the newest reconnect thread: when its attempt failed fast (the
 * connect thread of rtmp_output signals the disconnect before the start
 * returns), the next reconnect thread had already been created, so the old
 * thread detached the new one, and then cleared reconnect_thread_active,
 * which the new thread had set. A stop then skipped the join, or joined a
 * detached thread, and returned while the new thread still ran on the
 * output; a release after it freed the output under that thread. The case
 * fails the first attempt that way, parks the second attempt in the
 * output's start, and stops the output from another thread: the stop must
 * not return while the parked attempt runs.
 *
 * The "reconnect" signal must carry the delay of the attempt that sends it
 * (#7014). output_reconnect() started the reconnect thread and only then
 * logged "Reconnecting in" and signalled, both reading
 * reconnect_retry_cur_msec. An attempt on that thread that fails fast runs
 * output_reconnect() again and grows the delay in between, so the first
 * signal carried the second attempt's delay (a data race under TSan). The
 * case holds the first attempt's log line until the second attempt has
 * logged its own: with a 3 s first delay, which grows to 4.35-4.65 s (the
 * exponent is 1.5 +- 0.05), the signals must carry 3 and 4.
 *
 * Each case runs in a child process with a watchdog, so a hang fails the case instead of
 * the test run. Core video needs a display, so the cases skip without one.
 */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define VENC_ID "test_reconnect_venc"
#define AENC_ID "test_reconnect_aenc"
#define OUTPUT_ID "test_reconnect_output"
#define WATCHDOG_MS 30000
/* long enough that the stop always comes before the reconnect */
#define RETRY_SEC 20

enum stop_kind {
	STOP_SETS_FLAG,     /* ffmpeg_mux_stop() */
	STOP_SIGNALS_ITSELF /* rtmp_stream_stop() on an output that is not active */
};

enum result {
	RESULT_OK = 0,
	RESULT_NO_STARTUP = 10,
	RESULT_NO_START = 11,
	RESULT_NO_PACKETS = 12,
	RESULT_NOT_RECONNECTING = 13,
	RESULT_STOP_NOT_FINISHED = 14,
	RESULT_STOP_SIGNALS = 15,
	RESULT_STOPS_OVERLAP = 16,
	RESULT_NOT_PARKED = 17,
	RESULT_FORCED_STOP_LOST = 18,
	RESULT_DESTROY_DURING_STOP = 19,
	RESULT_STOP_AFTER_DESTROY = 20,
	RESULT_RECONNECT_NOT_PARKED = 21,
	RESULT_STOP_SKIPPED_RECONNECT_THREAD = 22,
	RESULT_RECONNECT_DELAYS = 23,
	RESULT_HUNG = 99,
};

static const char *result_name(int r)
{
	switch (r) {
	case RESULT_OK:
		return "ok";
	case RESULT_NO_STARTUP:
		return "obs startup failed";
	case RESULT_NO_START:
		return "obs_output_start() failed";
	case RESULT_NO_PACKETS:
		return "the output got no packet before the failure";
	case RESULT_NOT_RECONNECTING:
		return "the output did not wait to reconnect after the failure";
	case RESULT_STOP_NOT_FINISHED:
		return "the stop did not finish within 3 s";
	case RESULT_STOP_SIGNALS:
		return "the output did not signal \"stop\" exactly once";
	case RESULT_STOPS_OVERLAP:
		return "the output's stop ran on two threads at the same time";
	case RESULT_NOT_PARKED:
		return "the first stop did not reach the output's stop within 3 s";
	case RESULT_FORCED_STOP_LOST:
		return "the forced stop did not run the output's stop after the first one";
	case RESULT_DESTROY_DURING_STOP:
		return "the output's destroy ran while its stop was still running";
	case RESULT_STOP_AFTER_DESTROY:
		return "the output's stop ran after its destroy";
	case RESULT_RECONNECT_NOT_PARKED:
		return "the second reconnect attempt did not reach the output's start within 10 s";
	case RESULT_STOP_SKIPPED_RECONNECT_THREAD:
		return "the stop returned while a reconnect attempt still ran on the output";
	case RESULT_RECONNECT_DELAYS:
		return "the \"reconnect\" signals did not carry 3 s and 4 s";
	case RESULT_HUNG:
		return "hung (watchdog): obs_output_stop()/obs_output_release() did not return";
	default:
		return "unknown";
	}
}

static enum stop_kind stop_kind;
static uint8_t packet_byte;
static volatile long stop_signals;

/* #6491: the first call of the output's stop waits here until released */
static volatile bool park_first_stop;
static volatile long stops_running;
static volatile long stop_calls;
static volatile bool stops_overlapped;
static os_event_t *stop_parked;
static os_event_t *stop_unpark;

/* #6678: the parked first stop then waits (1 s at most) for the plugin's
 * destroy, which notes whether a stop still runs */
static volatile bool hold_first_stop_for_destroy;
static volatile bool destroyed;
static volatile bool destroy_during_stop;
static volatile bool stop_after_destroy;
static os_event_t *destroy_called;

/* #6503: the first reconnect attempt fails before its start returns, the
 * second waits in the output's start until released */
static volatile bool fail_fast_reconnect;
static volatile long start_calls;
static os_event_t *start_parked;
static os_event_t *start_unpark;

/* ------------------------------------------------------------------------- */
/* encoders: a packet for every frame */

static const char *enc_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "test encoder";
}

static void *enc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(settings);
	return encoder;
}

static void enc_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool enc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received,
		       enum obs_encoder_type type)
{
	UNUSED_PARAMETER(data);
	packet->data = &packet_byte;
	packet->size = 1;
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->type = type;
	packet->keyframe = true;
	*received = true;
	return true;
}

static bool venc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	return enc_encode(data, frame, packet, received, OBS_ENCODER_VIDEO);
}

static bool aenc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	return enc_encode(data, frame, packet, received, OBS_ENCODER_AUDIO);
}

static size_t aenc_frame_size(void *data)
{
	UNUSED_PARAMETER(data);
	return 1024;
}

static void register_encoders(void)
{
	struct obs_encoder_info venc = {
		.id = VENC_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = enc_name,
		.create = enc_create,
		.destroy = enc_destroy,
		.encode = venc_encode,
	};
	obs_register_encoder(&venc);

	struct obs_encoder_info aenc = {
		.id = AENC_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = enc_name,
		.create = enc_create,
		.destroy = enc_destroy,
		.encode = aenc_encode,
		.get_frame_size = aenc_frame_size,
	};
	obs_register_encoder(&aenc);
}

/* ------------------------------------------------------------------------- */
/* a stream output: the first packet at or after the stop time ends the data
 * capture (ffmpeg_muxer); a stop while not active either only sets the flag
 * (ffmpeg_muxer) or signals the stop (rtmp_output) */

struct stream {
	obs_output_t *output;
	volatile bool active;
	volatile bool stopping;
	volatile long long stop_usec;
	volatile long packets;
};

static struct stream *last_stream;

static const char *stream_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "test stream";
}

static void *stream_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	struct stream *s = bzalloc(sizeof(*s));
	s->output = output;
	last_stream = s;
	return s;
}

static void stream_destroy(void *data)
{
	if (os_atomic_load_long(&stops_running) > 0) {
		os_atomic_set_bool(&destroy_during_stop, true);
		if (destroy_called)
			os_event_signal(destroy_called);
		/* let the running stop and the pending one return before the
		 * output is freed under them */
		os_sleep_ms(1000);
	}
	os_atomic_set_bool(&destroyed, true);
	if (destroy_called)
		os_event_signal(destroy_called);
	if (last_stream == data)
		last_stream = NULL;
	bfree(data);
}

static void *connect_fail_thread(void *param)
{
	obs_output_signal_stop(param, OBS_OUTPUT_DISCONNECTED);
	return NULL;
}

static bool stream_start(void *data)
{
	struct stream *s = data;
	long call = os_atomic_inc_long(&start_calls);
	if (fail_fast_reconnect && call == 2) {
		/* rtmp_output: its connect thread fails before the start
		 * returns, and the next attempt is scheduled from it */
		pthread_t thread;
		if (pthread_create(&thread, NULL, connect_fail_thread, s->output) == 0)
			pthread_join(thread, NULL);
		return true;
	}
	if (fail_fast_reconnect && call == 3) {
		os_event_signal(start_parked);
		os_event_timedwait(start_unpark, 5000);
		return false;
	}
	if (!obs_output_can_begin_data_capture(s->output, 0))
		return false;
	if (!obs_output_initialize_encoders(s->output, 0))
		return false;
	os_atomic_set_bool(&s->stopping, false);
	os_atomic_set_bool(&s->active, true);
	return obs_output_begin_data_capture(s->output, 0);
}

static void stream_stop_body(struct stream *s, uint64_t ts);

static void stream_stop(void *data, uint64_t ts)
{
	if (os_atomic_load_bool(&destroyed)) {
		os_atomic_set_bool(&stop_after_destroy, true);
		return;
	}
	if (os_atomic_inc_long(&stops_running) > 1)
		os_atomic_set_bool(&stops_overlapped, true);
	long call = os_atomic_inc_long(&stop_calls);
	if (park_first_stop && call == 1) {
		os_event_signal(stop_parked);
		os_event_timedwait(stop_unpark, 3000);
	}
	stream_stop_body(data, ts);
	if (hold_first_stop_for_destroy && call == 1)
		os_event_timedwait(destroy_called, 1000);
	os_atomic_dec_long(&stops_running);
}

static void stream_stop_body(struct stream *s, uint64_t ts)
{
	if (stop_kind == STOP_SIGNALS_ITSELF && !os_atomic_load_bool(&s->active)) {
		obs_output_signal_stop(s->output, OBS_OUTPUT_SUCCESS);
		return;
	}
	s->stop_usec = (long long)(ts / 1000);
	os_atomic_set_bool(&s->stopping, true);
}

static void stream_packet(void *data, struct encoder_packet *packet)
{
	struct stream *s = data;
	if (!packet || !os_atomic_load_bool(&s->active))
		return;
	os_atomic_inc_long(&s->packets);
	if (os_atomic_load_bool(&s->stopping) && packet->sys_dts_usec >= s->stop_usec) {
		os_atomic_set_bool(&s->active, false);
		obs_output_end_data_capture(s->output);
	}
}

static void register_output(void)
{
	struct obs_output_info info = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED,
		.get_name = stream_name,
		.create = stream_create,
		.destroy = stream_destroy,
		.start = stream_start,
		.stop = stream_stop,
		.encoded_packet = stream_packet,
	};
	obs_register_output(&info);
}

static void on_stop(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(cd);
	os_atomic_inc_long(&stop_signals);
}

/* ------------------------------------------------------------------------- */
/* one case, in a child process */

static bool init_core(void)
{
	if (!obs_startup("en-US", NULL, NULL))
		return false;

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS)
		return false;

	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	return obs_reset_audio(&oai);
}

static bool wait_for(obs_output_t *output, bool (*cond)(const obs_output_t *), bool want, int timeout_ms)
{
	for (int i = 0; i < timeout_ms / 10; i++) {
		if (cond(output) == want)
			return true;
		os_sleep_ms(10);
	}
	return cond(output) == want;
}

static int run_case(bool reconnecting, enum stop_kind kind, bool release_only)
{
	if (!init_core())
		return RESULT_NO_STARTUP;
	register_encoders();
	register_output();
	stop_kind = kind;

	obs_encoder_t *venc = obs_video_encoder_create(VENC_ID, "video", NULL, NULL);
	obs_encoder_t *aenc = obs_audio_encoder_create(AENC_ID, "audio", NULL, 0, NULL);
	obs_output_t *output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	obs_encoder_set_video(venc, obs_get_video());
	obs_encoder_set_audio(aenc, obs_get_audio());
	obs_output_set_video_encoder(output, venc);
	obs_output_set_audio_encoder(output, aenc, 0);
	obs_output_set_reconnect_settings(output, 5, RETRY_SEC);
	signal_handler_connect(obs_output_get_signal_handler(output), "stop", on_stop, NULL);

	if (!obs_output_start(output))
		return RESULT_NO_START;

	os_sleep_ms(1000);
	long packets = last_stream ? os_atomic_load_long(&last_stream->packets) : 0;
	if (packets == 0)
		return RESULT_NO_PACKETS;

	if (reconnecting) {
		/* the connection fails, as ffmpeg-mux reports for a server that
		 * does not answer: the output ends and libobs waits to reconnect */
		os_atomic_set_bool(&last_stream->active, false);
		obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
		if (!wait_for(output, obs_output_reconnecting, true, 3000))
			return RESULT_NOT_RECONNECTING;
		/* the data capture has ended (its end runs on a thread) */
		os_sleep_ms(200);
	}

	if (release_only) {
		/* no stop: the destroy must stop it and end the reconnect wait */
		obs_output_release(output);
		obs_encoder_release(venc);
		obs_encoder_release(aenc);
		long signals = os_atomic_load_long(&stop_signals);
		fprintf(stderr, "%ld packets, released while reconnecting, %ld \"stop\" signals\n", packets, signals);
		if (signals != 1)
			return RESULT_STOP_SIGNALS;
		obs_shutdown();
		return RESULT_OK;
	}

	obs_output_stop(output);

	/* a stop that never finishes would make the release below wait on the
	 * stopping event forever: report it instead */
	if (!wait_for(output, obs_output_active, false, 3000)) {
		fprintf(stderr, "%ld packets before the stop, still active 3 s after it\n", packets);
		return RESULT_STOP_NOT_FINISHED;
	}

	obs_output_release(output);
	obs_encoder_release(venc);
	obs_encoder_release(aenc);
	long signals = os_atomic_load_long(&stop_signals);
	fprintf(stderr, "%ld packets before the stop, stopped and destroyed, %ld \"stop\" signals\n", packets, signals);
	if (signals != 1)
		return RESULT_STOP_SIGNALS;
	obs_shutdown();
	return RESULT_OK;
}

static void *stop_thread(void *param)
{
	obs_output_stop(param);
	return NULL;
}

/* #6491: a forced stop (an encoder error) while a stop runs */
static int run_overlap_case(void)
{
	if (!init_core())
		return RESULT_NO_STARTUP;
	register_encoders();
	register_output();
	stop_kind = STOP_SETS_FLAG;
	park_first_stop = true;
	if (os_event_init(&stop_parked, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&stop_unpark, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_NO_STARTUP;

	obs_encoder_t *venc = obs_video_encoder_create(VENC_ID, "video", NULL, NULL);
	obs_encoder_t *aenc = obs_audio_encoder_create(AENC_ID, "audio", NULL, 0, NULL);
	obs_output_t *output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	obs_encoder_set_video(venc, obs_get_video());
	obs_encoder_set_audio(aenc, obs_get_audio());
	obs_output_set_video_encoder(output, venc);
	obs_output_set_audio_encoder(output, aenc, 0);
	signal_handler_connect(obs_output_get_signal_handler(output), "stop", on_stop, NULL);

	if (!obs_output_start(output))
		return RESULT_NO_START;

	os_sleep_ms(1000);
	long packets = last_stream ? os_atomic_load_long(&last_stream->packets) : 0;
	if (packets == 0)
		return RESULT_NO_PACKETS;

	pthread_t thread;
	if (pthread_create(&thread, NULL, stop_thread, output) != 0)
		return RESULT_NO_START;
	if (os_event_timedwait(stop_parked, 3000) != 0) {
		os_event_signal(stop_unpark);
		pthread_join(thread, NULL);
		return RESULT_NOT_PARKED;
	}

	/* what full_stop() does for an encoder error, while the stop above
	 * is inside the output's stop */
	obs_output_force_stop(output);

	os_event_signal(stop_unpark);
	pthread_join(thread, NULL);

	bool overlapped = os_atomic_load_bool(&stops_overlapped);
	long calls = os_atomic_load_long(&stop_calls);
	if (!wait_for(output, obs_output_active, false, 3000)) {
		fprintf(stderr, "%ld stop calls, still active 3 s after the stops\n", calls);
		return overlapped ? RESULT_STOPS_OVERLAP : RESULT_STOP_NOT_FINISHED;
	}

	obs_output_release(output);
	obs_encoder_release(venc);
	obs_encoder_release(aenc);
	long signals = os_atomic_load_long(&stop_signals);
	fprintf(stderr, "%ld packets, %ld calls of the output's stop, overlapped: %s, %ld \"stop\" signals\n", packets,
		calls, overlapped ? "yes" : "no", signals);
	if (overlapped)
		return RESULT_STOPS_OVERLAP;
	if (calls != 2)
		return RESULT_FORCED_STOP_LOST;
	if (signals != 1)
		return RESULT_STOP_SIGNALS;
	obs_shutdown();
	return RESULT_OK;
}

static void *release_thread(void *param)
{
	obs_output_release(param);
	return NULL;
}

/* #6678: the last release while a stop runs */
static int run_destroy_during_stop_case(void)
{
	if (!init_core())
		return RESULT_NO_STARTUP;
	register_encoders();
	register_output();
	stop_kind = STOP_SETS_FLAG;
	park_first_stop = true;
	hold_first_stop_for_destroy = true;
	if (os_event_init(&stop_parked, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&stop_unpark, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&destroy_called, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_NO_STARTUP;

	obs_encoder_t *venc = obs_video_encoder_create(VENC_ID, "video", NULL, NULL);
	obs_encoder_t *aenc = obs_audio_encoder_create(AENC_ID, "audio", NULL, 0, NULL);
	obs_output_t *output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	obs_encoder_set_video(venc, obs_get_video());
	obs_encoder_set_audio(aenc, obs_get_audio());
	obs_output_set_video_encoder(output, venc);
	obs_output_set_audio_encoder(output, aenc, 0);

	if (!obs_output_start(output))
		return RESULT_NO_START;

	os_sleep_ms(1000);
	long packets = last_stream ? os_atomic_load_long(&last_stream->packets) : 0;
	if (packets == 0)
		return RESULT_NO_PACKETS;

	pthread_t stopper;
	if (pthread_create(&stopper, NULL, stop_thread, output) != 0)
		return RESULT_NO_START;
	if (os_event_timedwait(stop_parked, 3000) != 0) {
		os_event_signal(stop_unpark);
		pthread_join(stopper, NULL);
		return RESULT_NOT_PARKED;
	}

	/* the last reference goes on another thread while the stop is parked;
	 * the destroy's own forced stop finds that stop running */
	pthread_t releaser;
	if (pthread_create(&releaser, NULL, release_thread, output) != 0)
		return RESULT_NO_START;
	os_sleep_ms(100);

	/* the parked stop sets its flag, the next packet ends the capture and
	 * signals the stopping event, and the stop waits for the destroy */
	os_event_signal(stop_unpark);
	pthread_join(stopper, NULL);
	pthread_join(releaser, NULL);

	obs_encoder_release(venc);
	obs_encoder_release(aenc);
	bool during = os_atomic_load_bool(&destroy_during_stop);
	bool after = os_atomic_load_bool(&stop_after_destroy);
	fprintf(stderr,
		"%ld packets, %ld calls of the output's stop, destroy during a stop: %s, stop after destroy: %s\n",
		packets, os_atomic_load_long(&stop_calls), during ? "yes" : "no", after ? "yes" : "no");
	if (during)
		return RESULT_DESTROY_DURING_STOP;
	if (after)
		return RESULT_STOP_AFTER_DESTROY;
	obs_shutdown();
	return RESULT_OK;
}

struct stop_call {
	obs_output_t *output;
	volatile bool returned;
};

static void *timed_stop_thread(void *param)
{
	struct stop_call *call = param;
	obs_output_stop(call->output);
	os_atomic_set_bool(&call->returned, true);
	return NULL;
}

/* #6503: stopped while a reconnect attempt runs, after an attempt that
 * failed fast */
static int run_stop_during_reconnect_attempt_case(void)
{
	if (!init_core())
		return RESULT_NO_STARTUP;
	register_encoders();
	register_output();
	stop_kind = STOP_SIGNALS_ITSELF;
	fail_fast_reconnect = true;
	if (os_event_init(&start_parked, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&start_unpark, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_NO_STARTUP;

	obs_encoder_t *venc = obs_video_encoder_create(VENC_ID, "video", NULL, NULL);
	obs_encoder_t *aenc = obs_audio_encoder_create(AENC_ID, "audio", NULL, 0, NULL);
	obs_output_t *output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	obs_encoder_set_video(venc, obs_get_video());
	obs_encoder_set_audio(aenc, obs_get_audio());
	obs_output_set_video_encoder(output, venc);
	obs_output_set_audio_encoder(output, aenc, 0);
	/* the first attempt after 1 s, the second about 1.5 s after it */
	obs_output_set_reconnect_settings(output, 5, 1);
	signal_handler_connect(obs_output_get_signal_handler(output), "stop", on_stop, NULL);

	if (!obs_output_start(output))
		return RESULT_NO_START;

	os_sleep_ms(1000);
	long packets = last_stream ? os_atomic_load_long(&last_stream->packets) : 0;
	if (packets == 0)
		return RESULT_NO_PACKETS;

	os_atomic_set_bool(&last_stream->active, false);
	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
	if (os_event_timedwait(start_parked, 10000) != 0) {
		os_event_signal(start_unpark);
		return RESULT_RECONNECT_NOT_PARKED;
	}

	struct stop_call call = {.output = output};
	pthread_t thread;
	if (pthread_create(&thread, NULL, timed_stop_thread, &call) != 0) {
		os_event_signal(start_unpark);
		return RESULT_NO_START;
	}
	/* the stop signals the reconnect stop event and must then wait for
	 * the reconnect thread, which is parked in the output's start */
	os_sleep_ms(1000);
	bool returned_early = os_atomic_load_bool(&call.returned);
	os_event_signal(start_unpark);
	pthread_join(thread, NULL);

	fprintf(stderr, "%ld packets, %ld starts, the stop returned while the attempt ran: %s\n", packets,
		os_atomic_load_long(&start_calls), returned_early ? "yes" : "no");
	if (returned_early)
		return RESULT_STOP_SKIPPED_RECONNECT_THREAD;

	obs_output_release(output);
	obs_encoder_release(venc);
	obs_encoder_release(aenc);
	obs_shutdown();
	return RESULT_OK;
}

/* #7014: the "reconnect" signals and the "Reconnecting in" lines */
#define MAX_RECONNECT_SIGNALS 4
static volatile long reconnect_slots;
/* Counted once the signal's delay is stored (#7654). */
static volatile long reconnect_signals;
static long long reconnect_timeouts[MAX_RECONNECT_SIGNALS];
static volatile long reconnect_lines;
static os_event_t *second_reconnect_line;

static void on_reconnect(void *param, calldata_t *data)
{
	UNUSED_PARAMETER(param);
	long n = os_atomic_inc_long(&reconnect_slots) - 1;
	if (n < MAX_RECONNECT_SIGNALS)
		reconnect_timeouts[n] = calldata_int(data, "timeout_sec");
	os_atomic_inc_long(&reconnect_signals);
}

/* Holds the first "Reconnecting in" line (the first attempt, on the thread
 * that signalled the disconnect) until the second attempt has logged its
 * own, so that attempt has stored its delay before the first one signals. */
static void hold_first_reconnect_line(int level, const char *format, va_list args, void *param)
{
	UNUSED_PARAMETER(level);
	UNUSED_PARAMETER(param);
	char line[512];
	vsnprintf(line, sizeof(line), format, args);
	fprintf(stderr, "%s\n", line);
	if (!strstr(line, "Reconnecting in"))
		return;
	long n = os_atomic_inc_long(&reconnect_lines);
	if (n == 1)
		os_event_timedwait(second_reconnect_line, 10000);
	else if (n == 2)
		os_event_signal(second_reconnect_line);
}

static int run_reconnect_signal_delay_case(void)
{
	if (os_event_init(&second_reconnect_line, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_NO_STARTUP;
	base_set_log_handler(hold_first_reconnect_line, NULL);
	if (!init_core())
		return RESULT_NO_STARTUP;
	register_encoders();
	register_output();
	stop_kind = STOP_SIGNALS_ITSELF;
	fail_fast_reconnect = true;
	if (os_event_init(&start_parked, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&start_unpark, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_NO_STARTUP;
	/* the third start (the third attempt) returns at once */
	os_event_signal(start_unpark);

	obs_encoder_t *venc = obs_video_encoder_create(VENC_ID, "video", NULL, NULL);
	obs_encoder_t *aenc = obs_audio_encoder_create(AENC_ID, "audio", NULL, 0, NULL);
	obs_output_t *output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	obs_encoder_set_video(venc, obs_get_video());
	obs_encoder_set_audio(aenc, obs_get_audio());
	obs_output_set_video_encoder(output, venc);
	obs_output_set_audio_encoder(output, aenc, 0);
	/* the first attempt after 3 s, the second about 4.5 s after it */
	obs_output_set_reconnect_settings(output, 5, 3);
	signal_handler_connect(obs_output_get_signal_handler(output), "stop", on_stop, NULL);
	signal_handler_connect(obs_output_get_signal_handler(output), "reconnect", on_reconnect, NULL);

	if (!obs_output_start(output))
		return RESULT_NO_START;

	os_sleep_ms(1000);
	long packets = last_stream ? os_atomic_load_long(&last_stream->packets) : 0;
	if (packets == 0)
		return RESULT_NO_PACKETS;

	os_atomic_set_bool(&last_stream->active, false);
	/* the first attempt; its thread starts the output after 3 s, which
	 * fails before the start returns and runs the second attempt */
	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);

	/* the held line only orders the delays: the second attempt sends its
	 * signal on the reconnect thread, before or after the first one */
	for (int waited = 0; waited < 10000 && os_atomic_load_long(&reconnect_signals) < 2; waited += 10)
		os_sleep_ms(10);
	long signals = os_atomic_load_long(&reconnect_signals);
	fprintf(stderr, "%ld packets, %ld starts, %ld reconnect signals:", packets, os_atomic_load_long(&start_calls),
		signals);
	for (long i = 0; i < signals && i < MAX_RECONNECT_SIGNALS; i++)
		fprintf(stderr, " %lld s", reconnect_timeouts[i]);
	fprintf(stderr, "\n");

	obs_output_stop(output);
	obs_output_release(output);
	obs_encoder_release(venc);
	obs_encoder_release(aenc);
	obs_shutdown();

	/* each attempt carries its own delay, 3 s and 4 s in either order */
	if (signals != 2 || reconnect_timeouts[0] + reconnect_timeouts[1] != 7 ||
	    (reconnect_timeouts[0] != 3 && reconnect_timeouts[1] != 3))
		return RESULT_RECONNECT_DELAYS;
	return RESULT_OK;
}

static int wait_child(pid_t pid)
{
	int status = 0;
	for (int waited = 0; waited < WATCHDOG_MS; waited += 50) {
		pid_t done = waitpid(pid, &status, WNOHANG);
		if (done == pid)
			return WIFEXITED(status) ? WEXITSTATUS(status) : RESULT_HUNG;
		os_sleep_ms(50);
	}
	kill(pid, SIGKILL);
	waitpid(pid, &status, 0);
	return RESULT_HUNG;
}

static int run_in_child(bool reconnecting, enum stop_kind kind, bool release_only)
{
	fflush(stderr);
	pid_t pid = fork();
	if (pid < 0)
		return RESULT_HUNG;
	if (pid == 0)
		_exit(run_case(reconnecting, kind, release_only));
	return wait_child(pid);
}

static int run_overlap_in_child(void)
{
	fflush(stderr);
	pid_t pid = fork();
	if (pid < 0)
		return RESULT_HUNG;
	if (pid == 0)
		_exit(run_overlap_case());
	return wait_child(pid);
}

static int run_destroy_during_stop_in_child(void)
{
	fflush(stderr);
	pid_t pid = fork();
	if (pid < 0)
		return RESULT_HUNG;
	if (pid == 0)
		_exit(run_destroy_during_stop_case());
	return wait_child(pid);
}

static int run_stop_during_reconnect_attempt_in_child(void)
{
	fflush(stderr);
	pid_t pid = fork();
	if (pid < 0)
		return RESULT_HUNG;
	if (pid == 0)
		_exit(run_stop_during_reconnect_attempt_case());
	return wait_child(pid);
}

static int run_reconnect_signal_delay_in_child(void)
{
	fflush(stderr);
	pid_t pid = fork();
	if (pid < 0)
		return RESULT_HUNG;
	if (pid == 0)
		_exit(run_reconnect_signal_delay_case());
	return wait_child(pid);
}

static bool have_display(void)
{
	const char *display = getenv("DISPLAY");
	return display && *display;
}

static void check_result(int r, const char *label)
{
	if (r == RESULT_NO_STARTUP) {
		fprintf(stderr, "skipped: %s\n", result_name(r));
		skip();
	}
	if (r != RESULT_OK) {
		fprintf(stderr, "%s: %s\n", label, result_name(r));
		fail();
	}
}

static void expect(bool reconnecting, enum stop_kind kind, bool release_only, const char *label)
{
	if (!have_display()) {
		fprintf(stderr, "skipped: no display\n");
		skip();
	}
	check_result(run_in_child(reconnecting, kind, release_only), label);
}

/* #3739: ffmpeg_muxer, stopped while it waits to reconnect */
static void flag_stop_while_reconnecting_finishes(void **state)
{
	UNUSED_PARAMETER(state);
	expect(true, STOP_SETS_FLAG, false, "stop sets a flag, while reconnecting");
}

/* rtmp_output ends the stop itself: it must still signal "stop" once */
static void self_signalling_stop_while_reconnecting_finishes(void **state)
{
	UNUSED_PARAMETER(state);
	expect(true, STOP_SIGNALS_ITSELF, false, "stop signals itself, while reconnecting");
}

/* control: a connected output stops with its next packet, as before */
static void stop_while_connected_finishes(void **state)
{
	UNUSED_PARAMETER(state);
	expect(false, STOP_SETS_FLAG, false, "stop while connected");
}

/* #6503: released while it waits to reconnect, with no stop first */
static void flag_release_while_reconnecting_stops(void **state)
{
	UNUSED_PARAMETER(state);
	expect(true, STOP_SETS_FLAG, true, "released, stop sets a flag, while reconnecting");
}

static void self_signalling_release_while_reconnecting_stops(void **state)
{
	UNUSED_PARAMETER(state);
	expect(true, STOP_SIGNALS_ITSELF, true, "released, stop signals itself, while reconnecting");
}

/* #6491: an encoder error force-stops the output while a stop runs */
static void forced_stop_during_stop_runs_after_it(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display()) {
		fprintf(stderr, "skipped: no display\n");
		skip();
	}
	check_result(run_overlap_in_child(), "forced stop while a stop runs");
}

/* #6678: the output is released while a stop of it runs */
static void destroy_during_stop_waits_for_it(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display()) {
		fprintf(stderr, "skipped: no display\n");
		skip();
	}
	check_result(run_destroy_during_stop_in_child(), "released while a stop runs");
}

/* #6503: stopped while a reconnect attempt runs, after one that failed
 * fast */
static void stop_waits_for_reconnect_attempt(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display()) {
		fprintf(stderr, "skipped: no display\n");
		skip();
	}
	check_result(run_stop_during_reconnect_attempt_in_child(), "stopped while a reconnect attempt runs");
}

/* #7014: an attempt that fails fast grows the delay before the attempt
 * before it signals */
static void reconnect_signal_carries_its_own_delay(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display()) {
		fprintf(stderr, "skipped: no display\n");
		skip();
	}
	check_result(run_reconnect_signal_delay_in_child(), "the reconnect signals' delays");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(flag_stop_while_reconnecting_finishes),
		cmocka_unit_test(self_signalling_stop_while_reconnecting_finishes),
		cmocka_unit_test(stop_while_connected_finishes),
		cmocka_unit_test(flag_release_while_reconnecting_stops),
		cmocka_unit_test(self_signalling_release_while_reconnecting_stops),
		cmocka_unit_test(forced_stop_during_stop_runs_after_it),
		cmocka_unit_test(destroy_during_stop_waits_for_it),
		cmocka_unit_test(stop_waits_for_reconnect_attempt),
		cmocka_unit_test(reconnect_signal_carries_its_own_delay),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
