/* obs_get_source_by_uuid() and obs_get_canvas_by_uuid() must not read past
 * the string they are given.
 *
 * Both look the UUID up in a uthash table keyed on the 36-character UUID
 * string, and HASH_FIND hashes and compares exactly UUID_STR_LENGTH bytes
 * of the key, whatever its length. A shorter string made them read up to
 * 35 bytes past its terminator. Short strings reach them from outside:
 * scene collections saved before canvases existed have no "canvas_uuid",
 * so obs_load_source_type() looks up "" for every scene (ASan reports a
 * global-buffer-overflow there in test_scene_duplicate_scale_ref), and
 * obs-websocket passes the client's sourceUuid / sceneUuid / canvasUuid
 * request fields straight through.
 *
 * The cases put a short UUID at the very end of a readable page with an
 * unmapped page behind it, so an over-read faults instead of reading
 * whatever follows. Each lookup runs in a child process; the child must
 * exit normally with the lookup returning NULL. A real UUID must still be
 * found. NULL must be refused too.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <obs.h>
#include <util/base.h>
#include <util/platform.h>

#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define INPUT_ID "uuid_bounds_input"

static void quiet_log(int level, const char *format, va_list args, void *param)
{
	(void)level;
	(void)format;
	(void)args;
	(void)param;
}

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "uuid bounds input";
}

static void *input_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return bzalloc(1);
}

static void input_destroy(void *data)
{
	bfree(data);
}

static obs_source_t *source;
static char *guarded;
static size_t page;

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		return -1;

	struct obs_source_info info = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.get_name = input_name,
		.create = input_create,
		.destroy = input_destroy,
	};
	obs_register_source(&info);

	/* The table must not be empty, or HASH_FIND returns before it hashes
	 * the key. */
	source = obs_source_create(INPUT_ID, "uuid bounds", NULL, NULL);
	if (!source)
		return -1;

	page = (size_t)sysconf(_SC_PAGESIZE);
	guarded = mmap(NULL, page * 2, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
	if (guarded == MAP_FAILED)
		return -1;
	if (mprotect(guarded + page, page, PROT_NONE) != 0)
		return -1;
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	munmap(guarded, page * 2);
	obs_source_release(source);
	obs_shutdown();
	return 0;
}

/* Copies text (with its terminator) so that the terminator is the last
 * readable byte. */
static const char *at_page_end(const char *text)
{
	size_t size = strlen(text) + 1;
	char *dst = guarded + page - size;
	memcpy(dst, text, size);
	return dst;
}

enum lookup {
	LOOKUP_SOURCE,
	LOOKUP_CANVAS,
};

/* Runs the lookup in a child. Returns 0 if the child found nothing and
 * exited normally, 1 if it found something, or the signal that killed it. */
static int lookup_in_child(enum lookup which, const char *uuid)
{
	fflush(NULL);
	pid_t pid = fork();
	assert_true(pid >= 0);
	if (pid == 0) {
		signal(SIGSEGV, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		void *found = which == LOOKUP_SOURCE ? (void *)obs_get_source_by_uuid(uuid)
						     : (void *)obs_get_canvas_by_uuid(uuid);
		_exit(found ? 1 : 0);
	}
	int status = 0;
	assert_int_equal(waitpid(pid, &status, 0), pid);
	if (WIFSIGNALED(status))
		return 100 + WTERMSIG(status);
	assert_true(WIFEXITED(status));
	return WEXITSTATUS(status);
}

static void short_source_uuid_is_not_over_read(void **state)
{
	(void)state;
	assert_int_equal(lookup_in_child(LOOKUP_SOURCE, at_page_end("")), 0);
	assert_int_equal(lookup_in_child(LOOKUP_SOURCE, at_page_end("abc")), 0);
	/* One character short of a UUID. */
	char almost[UUID_STR_LENGTH + 1];
	memcpy(almost, obs_source_get_uuid(source), sizeof(almost));
	almost[UUID_STR_LENGTH - 1] = '\0';
	assert_int_equal(lookup_in_child(LOOKUP_SOURCE, at_page_end(almost)), 0);
}

/* The main canvas is always in the canvas table. */
static void short_canvas_uuid_is_not_over_read(void **state)
{
	(void)state;
	assert_int_equal(lookup_in_child(LOOKUP_CANVAS, at_page_end("")), 0);
	assert_int_equal(lookup_in_child(LOOKUP_CANVAS, at_page_end("not-a-uuid")), 0);
}

static void real_uuid_is_found(void **state)
{
	(void)state;
	const char *uuid = at_page_end(obs_source_get_uuid(source));
	obs_source_t *found = obs_get_source_by_uuid(uuid);
	assert_ptr_equal(found, source);
	obs_source_release(found);

	/* A longer string that starts with the UUID is not that UUID. */
	char longer[UUID_STR_LENGTH + 2];
	memcpy(longer, obs_source_get_uuid(source), UUID_STR_LENGTH);
	longer[UUID_STR_LENGTH] = 'x';
	longer[UUID_STR_LENGTH + 1] = '\0';
	assert_null(obs_get_source_by_uuid(longer));
}

static void null_uuid_is_refused(void **state)
{
	(void)state;
	assert_int_equal(lookup_in_child(LOOKUP_SOURCE, NULL), 0);
	assert_int_equal(lookup_in_child(LOOKUP_CANVAS, NULL), 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(short_source_uuid_is_not_over_read),
		cmocka_unit_test(short_canvas_uuid_is_not_over_read),
		cmocka_unit_test(real_uuid_is_found),
		cmocka_unit_test(null_uuid_is_refused),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
