#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif

#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include <util/pipe.h>

/* A byte from the parent ensures that the post-spawn resize has finished.
 * Probe the same descriptor so concurrent tests don't consume a second quota. */
static int check_capacity(int fd)
{
	if (getchar() != 'x')
		return 1;
	int actual = fcntl(fd, F_GETPIPE_SZ);
	if (actual <= 0)
		return 2;
	for (int requested = 1024 * 1024; requested > actual && requested >= 128 * 1024; requested /= 2) {
		if (fcntl(fd, F_SETPIPE_SZ, requested) >= 0)
			return 3;
	}
	return 0;
}

static void write_capacity(void **state)
{
	(void)state;
	os_process_args_t *args = os_process_args_create("/proc/self/exe");
	os_process_args_add_arg(args, "check-input");
	os_process_pipe_t *pp = os_process_pipe_create2(args, "w");
	os_process_args_destroy(args);
	assert_non_null(pp);
	const size_t sent = os_process_pipe_write(pp, (const uint8_t *)"x", 1);
	const int status = os_process_pipe_destroy(pp);
	assert_int_equal(sent, 1);
	assert_int_equal(status, 0);
}

static void read_capacity(void **state)
{
	(void)state;
	int sync_fds[2];
	assert_int_equal(pipe(sync_fds), 0);
	int saved = dup(STDIN_FILENO);
	assert_true(saved >= 0);
	assert_int_equal(dup2(sync_fds[0], STDIN_FILENO), STDIN_FILENO);
	close(sync_fds[0]);
	os_process_args_t *args = os_process_args_create("/proc/self/exe");
	os_process_args_add_arg(args, "check-output");
	os_process_pipe_t *pp = os_process_pipe_create2(args, "r");
	os_process_args_destroy(args);
	assert_int_equal(dup2(saved, STDIN_FILENO), STDIN_FILENO);
	close(saved);
	assert_non_null(pp);
	const ssize_t sent = write(sync_fds[1], "x", 1);
	close(sync_fds[1]);
	const int status = os_process_pipe_destroy(pp);
	assert_int_equal(sent, 1);
	assert_int_equal(status, 0);
}

int main(int argc, char **argv)
{
	if (argc == 2 && strcmp(argv[1], "check-input") == 0)
		return check_capacity(STDIN_FILENO);
	if (argc == 2 && strcmp(argv[1], "check-output") == 0)
		return check_capacity(STDOUT_FILENO);
	const struct CMUnitTest tests[] = {cmocka_unit_test(write_capacity), cmocka_unit_test(read_capacity)};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
