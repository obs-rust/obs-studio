/* What obs-ffmpeg-mux, the helper process OBS records through, does with a
 * damaged message on its pipe (obs-rust/obs-studio#7693): it must exit with
 * FFM_ERROR and finish the file with every packet that came before.
 *
 * - A header cut off part way ended the helper with FFM_SUCCESS.
 * - A new file name of UINT32_MAX bytes was read into a 0-byte allocation.
 * - A codec header, or a packet, for a track that does not exist was used as
 *   an index outside the helper's arrays.
 * - A message of an unknown type was recorded as audio.
 *
 * The hybrid build refuses all of them in rust/obs-mux-protocol, so this test
 * is built for that backend only. The file is included with main() renamed,
 * and each case runs in a child process with stdin on a temporary file, so
 * the exit status is the helper's and a crash fails one case. */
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

#include "plugins/obs-ffmpeg/ffmpeg-mux/build/ffmpeg-mux.pch.h"

int ffmpeg_mux_main(int argc, char *argv[]);
#include "plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.c.h"

#define SAMPLES 1024
#define PAYLOAD (SAMPLES * 2 * (int)sizeof(int16_t))
#define PACKETS 3
#define EXIT_ERROR (FFM_ERROR & 0xff)

struct pipe_data {
	uint8_t *bytes;
	size_t size;
};

static char out_path[512];
static char next_path[512];
static char in_path[512];

static void temp_path(char *buf, size_t size, const char *name)
{
	const char *tmp = getenv("TMPDIR");
	snprintf(buf, size, "%s/obs-ffmpeg-mux-protocol-%ld-%s", tmp && *tmp ? tmp : "/tmp", (long)getpid(), name);
}

static void send_bytes(struct pipe_data *pipe, const void *data, size_t size)
{
	pipe->bytes = realloc(pipe->bytes, pipe->size + size + 1);
	assert_non_null(pipe->bytes);
	if (size)
		memcpy(pipe->bytes + pipe->size, data, size);
	pipe->size += size;
}

static void send_info(struct pipe_data *pipe, uint32_t type, uint32_t index, uint32_t size, int64_t ts)
{
	struct ffm_packet_info info;
	memset(&info, 0, sizeof(info));
	info.pts = ts;
	info.dts = ts;
	info.size = size;
	info.index = index;
	/* The raw value, so an unknown one can be sent. */
	memcpy(&info.type, &type, sizeof(type));
	info.keyframe = true;
	send_bytes(pipe, &info, sizeof(info));
}

/* The PCM track's empty codec header, then PACKETS whole packets. */
static void send_recording(struct pipe_data *pipe)
{
	static const uint8_t samples[PAYLOAD];

	send_info(pipe, FFM_PACKET_AUDIO, 0, 0, 0);
	for (int i = 0; i < PACKETS; i++) {
		send_info(pipe, FFM_PACKET_AUDIO, 0, PAYLOAD, (int64_t)i * SAMPLES);
		send_bytes(pipe, samples, sizeof(samples));
	}
}

/* The helper's exit status with `pipe` as its input, or -1 for a crash. */
static int run_helper(struct pipe_data *pipe)
{
	FILE *f = fopen(in_path, "wb");
	assert_non_null(f);
	assert_int_equal(fwrite(pipe->bytes, 1, pipe->size, f), pipe->size);
	assert_int_equal(fclose(f), 0);
	free(pipe->bytes);

	fflush(stdout);
	fflush(stderr);
	pid_t child = fork();
	assert_true(child >= 0);
	if (child == 0) {
		char *argv[] = {"obs-ffmpeg-mux", out_path, "0", "1", "pcm_s16le", "a", "128",
				"48000",          "1024",   "0", "2", NULL};
		/* A crash must end the child, not return to cmocka's handler. */
		signal(SIGSEGV, SIG_DFL);
		signal(SIGABRT, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		signal(SIGILL, SIG_DFL);
		signal(SIGFPE, SIG_DFL);
		if (!freopen(in_path, "rb", stdin))
			_exit(99);
		alarm(30);
		_exit(ffmpeg_mux_main((int)(sizeof(argv) / sizeof(argv[0])) - 1, argv));
	}

	int status = 0;
	assert_int_equal(waitpid(child, &status, 0), child);
	if (WIFSIGNALED(status))
		fprintf(stderr, "the helper was killed by signal %d\n", WTERMSIG(status));
	return WIFEXITED(status) ? WEXITSTATUS(status) : -1;
}

/* The packets a player finds in `path`, and that its trailer was written. */
static int packets_in(const char *path)
{
	AVFormatContext *input = NULL;
	if (avformat_open_input(&input, path, NULL, NULL) < 0)
		return -1;

	int count = 0;
	AVPacket *packet = av_packet_alloc();
	assert_non_null(packet);
	while (av_read_frame(input, packet) >= 0) {
		if (packet->size == PAYLOAD)
			count++;
		av_packet_unref(packet);
	}
	/* Matroska knows its duration only once the trailer is written. */
	if (input->duration <= 0)
		count = -2;
	av_packet_free(&packet);
	avformat_close_input(&input);
	return count;
}

static int setup(void **state)
{
	(void)state;
	temp_path(out_path, sizeof(out_path), "out.mkv");
	temp_path(next_path, sizeof(next_path), "next.mkv");
	temp_path(in_path, sizeof(in_path), "stdin");
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	unlink(out_path);
	unlink(next_path);
	unlink(in_path);
	return 0;
}

/* ------------------------------------------------------------------------- */

static void clean_end_is_a_success(void **state)
{
	(void)state;
	struct pipe_data pipe = {0};
	send_recording(&pipe);
	/* A track the file does not have is skipped, as before the port. */
	send_info(&pipe, FFM_PACKET_AUDIO, 1, 4, 0);
	send_bytes(&pipe, "skip", 4);

	assert_int_equal(run_helper(&pipe), FFM_SUCCESS);
	assert_int_equal(packets_in(out_path), PACKETS);
}

static void cut_off_header_keeps_the_file(void **state)
{
	(void)state;
	for (size_t part = 1; part < sizeof(struct ffm_packet_info); part += 10) {
		struct pipe_data pipe = {0};
		send_recording(&pipe);
		send_info(&pipe, FFM_PACKET_AUDIO, 0, PAYLOAD, PACKETS * SAMPLES);
		pipe.size -= sizeof(struct ffm_packet_info) - part;

		assert_int_equal(run_helper(&pipe), EXIT_ERROR);
		assert_int_equal(packets_in(out_path), PACKETS);
	}
}

static void cut_off_payload_keeps_the_file(void **state)
{
	(void)state;
	struct pipe_data pipe = {0};
	send_recording(&pipe);
	send_info(&pipe, FFM_PACKET_AUDIO, 0, PAYLOAD, PACKETS * SAMPLES);
	send_bytes(&pipe, "part", 4);

	assert_int_equal(run_helper(&pipe), EXIT_ERROR);
	assert_int_equal(packets_in(out_path), PACKETS);
}

static void damaged_message_keeps_the_file(void **state)
{
	(void)state;
	static const struct {
		const char *name;
		uint32_t type, index, size;
	} damaged[] = {
		{"oversized packet", FFM_PACKET_AUDIO, 0, UINT32_MAX},
		{"unknown type", 7, 0, PAYLOAD},
		{"negative track", FFM_PACKET_AUDIO, 0x80000000u, 64},
		{"oversized file name", FFM_PACKET_CHANGE_FILE, 0, UINT32_MAX},
	};
	/* More data than any small allocation holds, so that a read past one shows. */
	const size_t trailing = 1024 * 1024;
	uint8_t *data = malloc(trailing);
	assert_non_null(data);
	memset(data, 'x', trailing);

	int failed = 0;
	for (size_t i = 0; i < sizeof(damaged) / sizeof(damaged[0]); i++) {
		struct pipe_data pipe = {0};
		send_recording(&pipe);
		send_info(&pipe, damaged[i].type, damaged[i].index, damaged[i].size, PACKETS * SAMPLES);
		send_bytes(&pipe, data, trailing);

		int ret = run_helper(&pipe);
		int packets = packets_in(out_path);
		if (ret != EXIT_ERROR || packets != PACKETS) {
			fprintf(stderr, "%s: exit %d, %d packets\n", damaged[i].name, ret, packets);
			failed++;
		}
		unlink(out_path);
	}
	free(data);
	assert_int_equal(failed, 0);
}

static void damaged_codec_header_is_an_error(void **state)
{
	(void)state;
	static const struct {
		const char *name;
		uint32_t type, index, size;
	} damaged[] = {
		{"track the recording does not have", FFM_PACKET_AUDIO, 1, 4},
		{"track far outside", FFM_PACKET_AUDIO, 0x7fffffffu, 4},
		{"file change", FFM_PACKET_CHANGE_FILE, 0, 4},
		{"unknown type", 7, 0, 4},
		{"oversized", FFM_PACKET_AUDIO, 0, UINT32_MAX},
	};

	int failed = 0;
	for (size_t i = 0; i < sizeof(damaged) / sizeof(damaged[0]); i++) {
		struct pipe_data pipe = {0};
		send_info(&pipe, damaged[i].type, damaged[i].index, damaged[i].size, 0);
		send_bytes(&pipe, "data", 4);

		int ret = run_helper(&pipe);
		if (ret != EXIT_ERROR || access(out_path, F_OK) == 0) {
			fprintf(stderr, "%s: exit %d\n", damaged[i].name, ret);
			failed++;
		}
		unlink(out_path);
	}
	assert_int_equal(failed, 0);
}

/* A split recording whose second part breaks: both files are kept. */
static void split_recording_keeps_both_files(void **state)
{
	(void)state;
	struct pipe_data pipe = {0};
	send_recording(&pipe);
	send_info(&pipe, FFM_PACKET_CHANGE_FILE, 0, (uint32_t)strlen(next_path), 0);
	send_bytes(&pipe, next_path, strlen(next_path));
	send_recording(&pipe);
	send_bytes(&pipe, "part of a header", 16);

	assert_int_equal(run_helper(&pipe), EXIT_ERROR);
	assert_int_equal(packets_in(out_path), PACKETS);
	assert_int_equal(packets_in(next_path), PACKETS);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(clean_end_is_a_success, setup, teardown),
		cmocka_unit_test_setup_teardown(cut_off_header_keeps_the_file, setup, teardown),
		cmocka_unit_test_setup_teardown(cut_off_payload_keeps_the_file, setup, teardown),
		cmocka_unit_test_setup_teardown(damaged_message_keeps_the_file, setup, teardown),
		cmocka_unit_test_setup_teardown(damaged_codec_header_is_an_error, setup, teardown),
		cmocka_unit_test_setup_teardown(split_recording_keeps_both_files, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
