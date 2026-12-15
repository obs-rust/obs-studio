#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "frontend/utility/config-dir-private-host-posix.c.h"

/*
 * The frontend's configuration roots are private to their user on POSIX hosts
 * (obs-rust/obs-studio#6526). os_mkdir() creates them 0755, and the stream
 * keys, OAuth tokens and obs-websocket password below them were readable by
 * any local user who could enter the home directory.
 *
 * config_dir_make_private() removes group and other access from a directory
 * the current user owns, keeps the owner's and the setuid/setgid/sticky bits,
 * leaves the files below it alone, and leaves another user's directory as it
 * is. Each case works in a fresh directory under TMPDIR.
 */

struct fixture {
	char base[256];
	char root[300];
	char file[340];
};

static mode_t mode_of(const char *path)
{
	struct stat st;
	assert_int_equal(stat(path, &st), 0);
	return st.st_mode & 07777;
}

static int setup(void **state)
{
	struct fixture *f = calloc(1, sizeof(*f));
	if (!f)
		return -1;
	const char *tmp = getenv("TMPDIR");
	snprintf(f->base, sizeof(f->base), "%s/obs-config-dir-private-XXXXXX", tmp && *tmp ? tmp : "/tmp");
	if (!mkdtemp(f->base)) {
		free(f);
		return -1;
	}
	snprintf(f->root, sizeof(f->root), "%s/obs-studio", f->base);
	snprintf(f->file, sizeof(f->file), "%s/global.ini", f->root);
	if (mkdir(f->root, 0755) != 0) {
		rmdir(f->base);
		free(f);
		return -1;
	}
	*state = f;
	return 0;
}

static int teardown(void **state)
{
	struct fixture *f = *state;
	unlink(f->file);
	chmod(f->root, 0700);
	rmdir(f->root);
	rmdir(f->base);
	free(f);
	return 0;
}

/* Sets root's mode, checking it took: umask does not apply to chmod(). */
static void set_mode(const char *path, mode_t mode)
{
	assert_int_equal(chmod(path, mode), 0);
	assert_int_equal(mode_of(path), mode);
}

/* root goes from `from` to `to`, and reports that it changed. */
static void expect_made_private(const struct fixture *f, mode_t from, mode_t to)
{
	set_mode(f->root, from);
	if (config_dir_make_private(f->root) != CONFIG_DIR_MADE_PRIVATE || mode_of(f->root) != to) {
		fprintf(stderr, "a root at %04o ended at %04o, expected %04o\n", (unsigned)from,
			(unsigned)mode_of(f->root), (unsigned)to);
		fail();
	}
}

/* The usual case: a root os_mkdir() made under umask 022. The files below it
 * keep their modes; the root alone keeps other users out. */
static void a_world_readable_root_becomes_private(void **state)
{
	struct fixture *f = *state;
	int fd = open(f->file, O_WRONLY | O_CREAT | O_EXCL, 0644);
	assert_true(fd >= 0);
	close(fd);
	assert_int_equal(chmod(f->file, 0644), 0);

	expect_made_private(f, 0755, 0700);
	assert_int_equal(mode_of(f->file), 0644);
}

/* Newer distributions' homes are 0750 or 0700, but a group-readable root is
 * still readable by the group. */
static void a_group_readable_root_becomes_private(void **state)
{
	expect_made_private(*state, 0750, 0700);
}

/* Search access alone lets another user open a file whose name they know. */
static void a_traversable_root_becomes_private(void **state)
{
	expect_made_private(*state, 0711, 0700);
}

static void a_group_writable_root_becomes_private(void **state)
{
	expect_made_private(*state, 0777, 0700);
}

/* The owner's bits are the owner's choice; only group and other go. */
static void the_owner_bits_are_kept(void **state)
{
	expect_made_private(*state, 0570, 0500);
}

/* A setgid or sticky bit the user set stays. */
static void the_special_bits_are_kept(void **state)
{
	struct fixture *f = *state;
	expect_made_private(f, 01755, 01700);

	/* setgid on a directory needs membership of its group, which the owner
	 * of a fresh directory has; skip where the host refuses it anyway. */
	if (chmod(f->root, 02775) != 0 || mode_of(f->root) != 02775)
		skip();
	expect_made_private(f, 02775, 02700);
}

static void a_private_root_is_left_alone(void **state)
{
	struct fixture *f = *state;
	set_mode(f->root, 0700);
	assert_int_equal(config_dir_make_private(f->root), CONFIG_DIR_ALREADY_PRIVATE);
	assert_int_equal(mode_of(f->root), 0700);
}

/* Another user's directory (a shared location the user picked) is not ours
 * to change. As root the case makes one; otherwise it uses "/", which root
 * owns and the call could not change anyway. */
static void another_users_directory_is_left_alone(void **state)
{
	struct fixture *f = *state;
	const char *path = "/";
	if (geteuid() == 0) {
		set_mode(f->root, 0755);
		assert_int_equal(chown(f->root, 65534, 65534), 0);
		path = f->root;
	} else {
		struct stat st;
		assert_int_equal(stat(path, &st), 0);
		if (st.st_uid == geteuid())
			skip();
	}

	mode_t before = mode_of(path);
	if (config_dir_make_private(path) != CONFIG_DIR_NOT_OWNED) {
		fprintf(stderr, "%s, owned by another user, was not reported as not owned\n", path);
		fail();
	}
	assert_int_equal(mode_of(path), before);
}

static void a_missing_root_is_an_error(void **state)
{
	struct fixture *f = *state;
	char missing[400];
	snprintf(missing, sizeof(missing), "%s/missing", f->root);
	errno = 0;
	assert_int_equal(config_dir_make_private(missing), CONFIG_DIR_ERROR);
	assert_int_equal(errno, ENOENT);
}

static void a_file_is_not_a_root(void **state)
{
	struct fixture *f = *state;
	int fd = open(f->file, O_WRONLY | O_CREAT | O_EXCL, 0644);
	assert_true(fd >= 0);
	close(fd);
	assert_int_equal(chmod(f->file, 0644), 0);

	errno = 0;
	assert_int_equal(config_dir_make_private(f->file), CONFIG_DIR_ERROR);
	assert_int_equal(errno, ENOTDIR);
	assert_int_equal(mode_of(f->file), 0644);
}

static void a_null_path_is_an_error(void **state)
{
	(void)state;
	errno = 0;
	assert_int_equal(config_dir_make_private(NULL), CONFIG_DIR_ERROR);
	assert_int_equal(errno, EINVAL);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(a_world_readable_root_becomes_private, setup, teardown),
		cmocka_unit_test_setup_teardown(a_group_readable_root_becomes_private, setup, teardown),
		cmocka_unit_test_setup_teardown(a_traversable_root_becomes_private, setup, teardown),
		cmocka_unit_test_setup_teardown(a_group_writable_root_becomes_private, setup, teardown),
		cmocka_unit_test_setup_teardown(the_owner_bits_are_kept, setup, teardown),
		cmocka_unit_test_setup_teardown(the_special_bits_are_kept, setup, teardown),
		cmocka_unit_test_setup_teardown(a_private_root_is_left_alone, setup, teardown),
		cmocka_unit_test_setup_teardown(another_users_directory_is_left_alone, setup, teardown),
		cmocka_unit_test_setup_teardown(a_missing_root_is_an_error, setup, teardown),
		cmocka_unit_test_setup_teardown(a_file_is_not_a_root, setup, teardown),
		cmocka_unit_test_setup_teardown(a_null_path_is_an_error, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
