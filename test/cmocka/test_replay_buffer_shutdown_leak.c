/* Regression test for #7577: OBS hung on exit when something kept a
 * reference to an active replay buffer (a script that never released
 * obs_frontend_get_replay_buffer_output()).
 *
 * The frontend's release then does not destroy the output, so it is still
 * active when obs_shutdown() runs. obs_shutdown() stops core video first and
 * only then destroys the outputs that are left (obs_free_data()). The
 * destroy force-stops the output (timestamp 0) and waits on its stopping
 * event. The replay buffer finished a stop only in replay_buffer_data(), on
 * the next packet, and with core video stopped no packet comes: the destroy
 * waited forever. (A replay buffer that never got a packet is ended by
 * libobs itself, #3764; one on paused encoders by its stop, #224.)
 *
 * The test drives the real replay_buffer output (obs-ffmpeg-mux.c is built
 * into the executable) on trivial video and audio encoders with real core
 * video and audio. It registers the replay buffer under a second id with
 * the same callbacks, except that start and encoded_packet count the
 * packets that reach the plugin since its last start. Each scenario runs in
 * a child process with a watchdog and reports which stage it reached, so a
 * hang in obs_shutdown() is told apart from a stall during setup.
 *
 * Two more scenarios cover the interleavings around that stop: an output
 * already stopping when obs_shutdown() runs (an unforced stop waiting for
 * its next packet), and a delayed output, whose forced stop signals the
 * stopping event while its end-capture thread still stops the encoders. Its
 * video encoder's shutdown, on that thread, waits a moment, so the thread
 * still runs when the stopping event is signalled: obs_shutdown() has to
 * join it before it closes core audio.
 *
 * Core video needs a graphics module and libobs needs an X display on Linux,
 * so the tests skip without one (run under xvfb-run). They need fork(), so
 * they skip on Windows and macOS as well.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>

#if !defined(_WIN32) && !defined(__APPLE__)
#include <fcntl.h>
#include <signal.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>
#else
#define SCENARIO_UNSUPPORTED 1
#endif

#include <obs.h>
#include <obs-module.h>
#include <util/platform.h>
#include <util/threading.h>

extern struct obs_output_info replay_buffer;

/* obs-ffmpeg-mux.c looks up its UI strings through the module locale. */
const char *obs_module_text(const char *lookup)
{
	return lookup;
}

#define VENC_ID "test_rbsl_video_encoder"
#define AENC_ID "test_rbsl_audio_encoder"
#define COUNTED_RB_ID "test_rbsl_counted_replay_buffer"
#define DELAYED_ID "test_rbsl_delayed_output"

/* The delayed output's delay, and how long its video encoder's shutdown
 * holds the end-capture thread. */
#define DELAY_SEC 1
#define SLOW_SHUTDOWN_MS 500
/* How long the already-stopping replay buffer goes without packets once
 * obs_shutdown() is entered. */
#define HOLD_PACKETS_MS 300

/* How long setup may wait for packets. */
#define PACKET_TIMEOUT_MS 5000
/* How long obs_shutdown() may take. A healthy one takes well under 1 s. */
#define SHUTDOWN_TIMEOUT_MS 10000
/* Watchdog for the whole child. */
#define CHILD_TIMEOUT_MS 30000

enum result {
	RESULT_OK = 0,
	/* the core did not start: no graphics or audio backend here */
	RESULT_NO_BACKEND = 1,
	RESULT_NO_PACKETS = 2,
	/* a scenario prerequisite did not hold on a working core */
	RESULT_SETUP_FAILED = 3,
};

/* Stages the child reports to the parent through a pipe, one byte each. */
#define STAGE_STARTED 'S'
#define STAGE_DELIVERED 'D'
#define STAGE_SHUTDOWN_ENTERED 'E'
#define STAGE_SHUTDOWN_RETURNED 'R'

/* ------------------------------------------------------------------------- */
/* trivial encoders */

static uint8_t packet_byte;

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

/* Set by the delayed scenario: its video encoder's shutdown, which the
 * output's end-capture thread runs before it stops the audio encoders,
 * waits a moment. */
static volatile bool slow_video_shutdown;

static void venc_destroy(void *data)
{
	UNUSED_PARAMETER(data);
	if (os_atomic_load_bool(&slow_video_shutdown))
		os_sleep_ms(SLOW_SHUTDOWN_MS);
}

static bool venc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	packet->data = &packet_byte;
	packet->size = 1;
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->type = OBS_ENCODER_VIDEO;
	packet->keyframe = true;
	*received = true;
	return true;
}

static bool aenc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	packet->data = &packet_byte;
	packet->size = 1;
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->type = OBS_ENCODER_AUDIO;
	*received = true;
	return true;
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
		.destroy = venc_destroy,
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
/* the real replay buffer, counting the packets that reach it */

static volatile long plugin_packets;
/* Packets the replay buffer does not see, so a stop of it stays waiting
 * for its next packet. */
static volatile bool hold_packets;

static bool counted_start(void *data)
{
	os_atomic_set_long(&plugin_packets, 0);
	return replay_buffer.start(data);
}

static void counted_packet(void *data, struct encoder_packet *packet)
{
	if (packet)
		os_atomic_inc_long(&plugin_packets);
	if (packet && os_atomic_load_bool(&hold_packets))
		return;
	replay_buffer.encoded_packet(data, packet);
}

/* A plain encoded output, for the delay: begins and ends its capture. */
static const char *delayed_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "delayed output";
}

static void *delayed_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	return output;
}

static void delayed_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool delayed_start(void *data)
{
	obs_output_t *output = data;
	os_atomic_set_long(&plugin_packets, 0);
	if (!obs_output_can_begin_data_capture(output, 0) || !obs_output_initialize_encoders(output, 0))
		return false;
	return obs_output_begin_data_capture(output, 0);
}

static void delayed_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	obs_output_end_data_capture(data);
}

static void delayed_packet(void *data, struct encoder_packet *packet)
{
	UNUSED_PARAMETER(data);
	if (packet)
		os_atomic_inc_long(&plugin_packets);
}

static void register_outputs(void)
{
	struct obs_output_info counted = replay_buffer;
	counted.id = COUNTED_RB_ID;
	counted.start = counted_start;
	counted.encoded_packet = counted_packet;
	obs_register_output(&counted);

	struct obs_output_info delayed = {
		.id = DELAYED_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED,
		.encoded_video_codecs = "h264",
		.encoded_audio_codecs = "aac",
		.get_name = delayed_name,
		.create = delayed_create,
		.destroy = delayed_destroy,
		.start = delayed_start,
		.stop = delayed_stop,
		.encoded_packet = delayed_packet,
	};
	obs_register_output(&delayed);
}

/* ------------------------------------------------------------------------- */

#ifndef SCENARIO_UNSUPPORTED

enum scenario {
	/* the owner's reference is the only one: its release destroys */
	SCENARIO_BALANCED,
	/* an extra reference keeps the active output alive to obs_shutdown() */
	SCENARIO_LEAKED_REFERENCE,
	/* as above, after an unforced stop that still waits for its packet */
	SCENARIO_LEAKED_STOPPING,
	/* a leaked delayed output, whose end-capture thread is slow */
	SCENARIO_LEAKED_DELAYED,
};

static const char *scenario_name(enum scenario scenario)
{
	switch (scenario) {
	case SCENARIO_BALANCED:
		return "balanced release";
	case SCENARIO_LEAKED_REFERENCE:
		return "leaked active replay buffer";
	case SCENARIO_LEAKED_STOPPING:
		return "leaked replay buffer already stopping";
	case SCENARIO_LEAKED_DELAYED:
		return "leaked delayed output";
	}
	return "?";
}

static int stage_fd = -1;

static void report_stage(char stage)
{
	if (stage_fd >= 0 && write(stage_fd, &stage, 1) != 1)
		_exit(RESULT_SETUP_FAILED);
}

static bool wait_plugin_packets(long count, int timeout_ms)
{
	for (int i = 0; i < timeout_ms / 10; i++) {
		if (os_atomic_load_long(&plugin_packets) >= count)
			return true;
		os_sleep_ms(10);
	}
	return os_atomic_load_long(&plugin_packets) >= count;
}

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
		.adapter = 0,
		.gpu_conversion = false,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "obs_reset_video failed: %d\n", ret);
		return false;
	}

	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed\n");
		return false;
	}

	register_encoders();
	register_outputs();
	return true;
}

static void *release_packets_thread(void *data)
{
	UNUSED_PARAMETER(data);
	os_sleep_ms(HOLD_PACKETS_MS);
	os_atomic_set_bool(&hold_packets, false);
	return NULL;
}

static enum result run_scenario(enum scenario scenario)
{
	if (!init_core())
		return RESULT_NO_BACKEND;

	const bool delayed = scenario == SCENARIO_LEAKED_DELAYED;
	obs_encoder_t *venc = obs_video_encoder_create(VENC_ID, "venc", NULL, NULL);
	obs_encoder_t *aenc = obs_audio_encoder_create(AENC_ID, "aenc", NULL, 0, NULL);
	obs_output_t *rb = obs_output_create(delayed ? DELAYED_ID : COUNTED_RB_ID, "replay buffer", NULL, NULL);
	if (!venc || !aenc || !rb) {
		fprintf(stderr, "could not create the encoders or the output\n");
		return RESULT_SETUP_FAILED;
	}
	if (delayed)
		obs_output_set_delay(rb, DELAY_SEC, 0);

	obs_encoder_set_video(venc, obs_get_video());
	obs_encoder_set_audio(aenc, obs_get_audio());
	obs_output_set_video_encoder(rb, venc);
	obs_output_set_audio_encoder(rb, aenc, 0);

	if (!obs_output_start(rb)) {
		fprintf(stderr, "replay buffer failed to start\n");
		return RESULT_SETUP_FAILED;
	}
	report_stage(STAGE_STARTED);

	/* Packets reached the plugin since this start, so the stop is not
	 * the one libobs ends for an output that never got a packet. */
	if (!wait_plugin_packets(30, PACKET_TIMEOUT_MS + DELAY_SEC * 1000) || !obs_output_active(rb))
		return RESULT_NO_PACKETS;
	report_stage(STAGE_DELIVERED);

	/* The leak: a reference nobody releases. */
	obs_output_t *leaked = NULL;
	if (scenario != SCENARIO_BALANCED) {
		leaked = obs_output_get_ref(rb);
		if (!leaked) {
			fprintf(stderr, "no extra reference to the output\n");
			return RESULT_SETUP_FAILED;
		}
	}

	/* An unforced stop, whose next packet the replay buffer does not see:
	 * it is still stopping when obs_shutdown() runs. */
	if (scenario == SCENARIO_LEAKED_STOPPING) {
		os_atomic_set_bool(&hold_packets, true);
		obs_output_stop(rb);
	}
	if (delayed) {
		if (!obs_output_active(rb) || obs_output_get_delay(rb) != DELAY_SEC) {
			fprintf(stderr, "the delayed output is not active with its delay\n");
			return RESULT_SETUP_FAILED;
		}
		os_atomic_set_bool(&slow_video_shutdown, true);
	}

	/* The frontend's exit path: the owner releases, without a stop. */
	obs_output_release(rb);
	obs_encoder_release(venc);
	obs_encoder_release(aenc);

	if (leaked && !obs_output_active(leaked)) {
		fprintf(stderr, "the leaked output is no longer active\n");
		return RESULT_SETUP_FAILED;
	}

	/* The held packets come back a moment into obs_shutdown(), so the
	 * stop that waits for one can end. */
	pthread_t release_thread;
	bool release_started = false;
	if (scenario == SCENARIO_LEAKED_STOPPING) {
		if (pthread_create(&release_thread, NULL, release_packets_thread, NULL) != 0) {
			fprintf(stderr, "could not start the packet release thread\n");
			return RESULT_SETUP_FAILED;
		}
		release_started = true;
	}

	report_stage(STAGE_SHUTDOWN_ENTERED);
	obs_shutdown();
	if (release_started)
		pthread_join(release_thread, NULL);
	report_stage(STAGE_SHUTDOWN_RETURNED);
	return RESULT_OK;
}

static const char *stage_name(char stage)
{
	switch (stage) {
	case STAGE_STARTED:
		return "started, waiting for packets";
	case STAGE_DELIVERED:
		return "packets delivered, before obs_shutdown()";
	case STAGE_SHUTDOWN_ENTERED:
		return "inside obs_shutdown()";
	case STAGE_SHUTDOWN_RETURNED:
		return "obs_shutdown() returned";
	default:
		return "setup, before the start";
	}
}

/* Runs the scenario in a child. Returns its result, or fails the test when
 * it crashed or a stage did not finish in time. */
static int run_in_child(enum scenario scenario)
{
	int fds[2];
	if (pipe(fds) != 0) {
		fprintf(stderr, "pipe failed\n");
		fail();
	}

	fflush(stderr);
	pid_t pid = fork();
	if (pid == 0) {
		close(fds[0]);
		stage_fd = fds[1];
		signal(SIGSEGV, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		signal(SIGILL, SIG_DFL);
		signal(SIGFPE, SIG_DFL);
		signal(SIGABRT, SIG_DFL);
		/* a hung output cannot be torn down: leave without cleanup */
		_exit((int)run_scenario(scenario));
	}
	close(fds[1]);
	if (pid < 0) {
		fprintf(stderr, "fork failed\n");
		fail();
	}
	fcntl(fds[0], F_SETFL, fcntl(fds[0], F_GETFL) | O_NONBLOCK);

	char stage = 0;
	uint64_t shutdown_entered_ns = 0;
	int status = 0;
	pid_t r = 0;
	const char *timeout = NULL;
	for (int i = 0; i < CHILD_TIMEOUT_MS / 10; i++) {
		char c;
		while (read(fds[0], &c, 1) == 1) {
			stage = c;
			if (c == STAGE_SHUTDOWN_ENTERED)
				shutdown_entered_ns = os_gettime_ns();
		}
		r = waitpid(pid, &status, WNOHANG);
		if (r != 0)
			break;
		if (stage == STAGE_SHUTDOWN_ENTERED &&
		    os_gettime_ns() - shutdown_entered_ns > (uint64_t)SHUTDOWN_TIMEOUT_MS * 1000000ULL) {
			timeout = "obs_shutdown() did not return";
			break;
		}
		os_sleep_ms(10);
	}
	if (r == 0) {
		kill(pid, SIGKILL);
		waitpid(pid, &status, 0);
		fprintf(stderr, "scenario %d: %s within %d ms; last stage: %s\n", (int)scenario,
			timeout ? timeout : "the child did not finish",
			timeout ? SHUTDOWN_TIMEOUT_MS : CHILD_TIMEOUT_MS, stage_name(stage));
		close(fds[0]);
		fail();
	}
	char c;
	while (read(fds[0], &c, 1) == 1)
		stage = c;
	close(fds[0]);
	if (WIFSIGNALED(status)) {
		fprintf(stderr, "scenario %d crashed with signal %d; last stage: %s\n", (int)scenario, WTERMSIG(status),
			stage_name(stage));
		fail();
	}
	int result = WEXITSTATUS(status);
	if (result == RESULT_OK && stage != STAGE_SHUTDOWN_RETURNED) {
		fprintf(stderr, "scenario %d exited without reaching the end of obs_shutdown()\n", (int)scenario);
		fail();
	}
	return result;
}

static bool have_display(void)
{
	const char *display = getenv("DISPLAY");
	return display && *display;
}

/* Skips only without a display or a core that starts; once the core runs,
 * a scenario prerequisite that does not hold fails the test. */
static void expect_ok(enum scenario scenario, const char *what)
{
	if (!have_display())
		skip();
	int r = run_in_child(scenario);
	if (r == RESULT_NO_BACKEND)
		skip();
	if (r != RESULT_OK) {
		fprintf(stderr, "%s: expected result %d, got %d\n", what, RESULT_OK, r);
		fail();
	}
	fprintf(stderr, "scenario %d (%s): ran to the end of obs_shutdown()\n", (int)scenario, scenario_name(scenario));
}
#endif

/* Control: the owner's release destroys the active replay buffer while core
 * video still runs, then obs_shutdown() has no output left to stop. */
static void shutdown_after_balanced_release_returns(void **state)
{
	UNUSED_PARAMETER(state);
#ifdef SCENARIO_UNSUPPORTED
	skip();
#else
	expect_ok(SCENARIO_BALANCED, "obs_shutdown after the replay buffer's last release");
#endif
}

/* #7577: a leaked reference keeps the replay buffer active until
 * obs_shutdown() destroys it after core video stopped. */
static void shutdown_with_leaked_active_replay_buffer_returns(void **state)
{
	UNUSED_PARAMETER(state);
#ifdef SCENARIO_UNSUPPORTED
	skip();
#else
	expect_ok(SCENARIO_LEAKED_REFERENCE, "obs_shutdown with a leaked active replay buffer");
#endif
}

/* #7577 review: the leaked replay buffer is already stopping (an unforced
 * stop waiting for its next packet) when obs_shutdown() runs. */
static void shutdown_with_leaked_stopping_replay_buffer_returns(void **state)
{
	UNUSED_PARAMETER(state);
#ifdef SCENARIO_UNSUPPORTED
	skip();
#else
	expect_ok(SCENARIO_LEAKED_STOPPING, "obs_shutdown with a leaked replay buffer already stopping");
#endif
}

/* #7577 review: a leaked delayed output's forced stop signals the stopping
 * event before its end-capture thread stopped the audio encoder; that
 * thread must end before obs_shutdown() closes core audio. */
static void shutdown_with_leaked_delayed_output_returns(void **state)
{
	UNUSED_PARAMETER(state);
#ifdef SCENARIO_UNSUPPORTED
	skip();
#else
	expect_ok(SCENARIO_LEAKED_DELAYED, "obs_shutdown with a leaked delayed output");
#endif
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(shutdown_after_balanced_release_returns),
		cmocka_unit_test(shutdown_with_leaked_active_replay_buffer_returns),
		cmocka_unit_test(shutdown_with_leaked_stopping_replay_buffer_returns),
		cmocka_unit_test(shutdown_with_leaked_delayed_output_returns),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
