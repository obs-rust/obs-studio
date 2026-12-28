/* The built obs-ffmpeg-mux process (#7693): its exit code and files for a
 * recording that ends well, one that is cut off, and files that cannot be
 * opened. Nothing of the helper is compiled in, so the same cases run the C
 * and the Rust helper, and the sanitizer lanes check its writer thread and
 * what it frees: a report changes the exit code.
 *
 * What the files hold is compared with the C helper's byte by byte in
 * rust/obs-studio-rust/tests/cli/ffmpeg_mux_helper.rs. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.h"

/* FFM_ERROR as an exit code. */
#define EXIT_ERROR 255
#define PAYLOAD 4096
#define PACKETS 64

static char directory[256];

static void path_in(char *path, size_t size, const char *name)
{
	snprintf(path, size, "%s/%s", directory, name);
}

static long long size_of(const char *name)
{
	char path[512];
	struct stat info;
	path_in(path, sizeof(path), name);
	return stat(path, &info) == 0 ? (long long)info.st_size : -1;
}

static void send_message(FILE *pipe, enum ffm_packet_type type, uint32_t claimed, const void *data, size_t sent)
{
	static int64_t time;
	struct ffm_packet_info info = {.size = claimed, .type = type, .pts = time, .dts = time};
	time += PAYLOAD / 4;
	fwrite(&info, sizeof(info), 1, pipe);
	if (sent)
		fwrite(data, sent, 1, pipe);
}

static void send_recording(FILE *pipe)
{
	static const uint8_t data[PAYLOAD];
	send_message(pipe, FFM_PACKET_AUDIO, 0, NULL, 0);
	for (int i = 0; i < PACKETS; i++)
		send_message(pipe, FFM_PACKET_AUDIO, PAYLOAD, data, PAYLOAD);
}

static void send_split(FILE *pipe, const char *name)
{
	char path[512];
	path_in(path, sizeof(path), name);
	send_recording(pipe);
	send_message(pipe, FFM_PACKET_CHANGE_FILE, (uint32_t)strlen(path), path, strlen(path));
	send_recording(pipe);
}

/* Starts the helper on `name`. Its stdin is `*pipe_out`. */
static pid_t start(const char *name, FILE **pipe_out)
{
	char out[512];
	int ends[2];
	path_in(out, sizeof(out), name);
	assert_int_equal(pipe(ends), 0);

	const pid_t child = fork();
	assert_true(child >= 0);
	if (child == 0) {
		dup2(ends[0], STDIN_FILENO);
		close(ends[0]);
		close(ends[1]);
		alarm(60);
		execl(FFMPEG_MUX_PATH, "obs-ffmpeg-mux", out, "0", "1", "pcm_s16le", "a", "128", "48000", "1024", "0",
		      "2", "", "", (char *)NULL);
		_exit(99);
	}
	close(ends[0]);
	*pipe_out = fdopen(ends[1], "wb");
	assert_non_null(*pipe_out);
	return child;
}

/* Ends the recording and returns the exit code, or -1 for a signal. */
static int finish(pid_t child, FILE *pipe)
{
	int status = 0;
	fclose(pipe);
	assert_int_equal(waitpid(child, &status, 0), child);
	if (WIFSIGNALED(status))
		fprintf(stderr, "the helper was killed by signal %d\n", WTERMSIG(status));
	return WIFEXITED(status) ? WEXITSTATUS(status) : -1;
}

static int setup(void **state)
{
	(void)state;
	const char *tmp = getenv("TMPDIR");
	snprintf(directory, sizeof(directory), "%s/obs-ffmpeg-mux-process-XXXXXX", tmp && *tmp ? tmp : "/tmp");
	/* The helper may end before it has read everything. */
	signal(SIGPIPE, SIG_IGN);
	return mkdtemp(directory) ? 0 : -1;
}

static int teardown(void **state)
{
	(void)state;
	static const char *const names[] = {"out.mkv", "next.mkv"};
	for (size_t i = 0; i < sizeof(names) / sizeof(names[0]); i++) {
		char path[512];
		path_in(path, sizeof(path), names[i]);
		unlink(path);
	}
	return rmdir(directory);
}

/* ------------------------------------------------------------------------- */

static void a_recording_ends_well(void **state)
{
	(void)state;
	FILE *pipe;
	const pid_t child = start("out.mkv", &pipe);
	send_recording(pipe);
	assert_int_equal(finish(child, pipe), FFM_SUCCESS);
	assert_true(size_of("out.mkv") > PACKETS * PAYLOAD);
}

static void a_split_makes_two_files(void **state)
{
	(void)state;
	FILE *pipe;
	const pid_t child = start("out.mkv", &pipe);
	send_split(pipe, "next.mkv");
	assert_int_equal(finish(child, pipe), FFM_SUCCESS);
	assert_true(size_of("out.mkv") > PACKETS * PAYLOAD);
	assert_true(size_of("next.mkv") > PACKETS * PAYLOAD);
}

static void a_cut_off_packet_keeps_the_file(void **state)
{
	(void)state;
	FILE *pipe;
	const pid_t child = start("out.mkv", &pipe);
	send_recording(pipe);
	send_message(pipe, FFM_PACKET_AUDIO, PAYLOAD, "part", 4);
	assert_int_equal(finish(child, pipe), EXIT_ERROR);
	assert_true(size_of("out.mkv") > PACKETS * PAYLOAD);
}

static void a_file_that_cannot_be_opened_is_an_error(void **state)
{
	(void)state;
	FILE *pipe;
	const pid_t child = start("missing/out.mkv", &pipe);
	send_recording(pipe);
	assert_int_equal(finish(child, pipe), EXIT_ERROR);
}

static void a_next_file_that_cannot_be_opened_keeps_the_first(void **state)
{
	(void)state;
	FILE *pipe;
	const pid_t child = start("out.mkv", &pipe);
	send_split(pipe, "missing/next.mkv");
	assert_int_equal(finish(child, pipe), EXIT_ERROR);
	assert_true(size_of("out.mkv") > PACKETS * PAYLOAD);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(a_recording_ends_well, setup, teardown),
		cmocka_unit_test_setup_teardown(a_split_makes_two_files, setup, teardown),
		cmocka_unit_test_setup_teardown(a_cut_off_packet_keeps_the_file, setup, teardown),
		cmocka_unit_test_setup_teardown(a_file_that_cannot_be_opened_is_an_error, setup, teardown),
		cmocka_unit_test_setup_teardown(a_next_file_that_cannot_be_opened_keeps_the_first, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
