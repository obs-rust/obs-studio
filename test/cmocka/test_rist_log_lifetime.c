#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
#include <cmocka.h>

#include "obs-ffmpeg-rist.h"

/* librist keeps one process-wide copy of the logging settings for code that
 * has no session at hand: rist_sender_create() and rist_receiver_create()
 * log "Starting in Main Profile Mode" through it. rist_logging_set() copies
 * the first caller's settings there, callback argument included, and never
 * replaces them. If that argument is a session's context, every later
 * session logs through a pointer that was freed with the first one.
 *
 * Each case runs real librist sessions one after another in a child
 * process (librist's settings are per process) built with AddressSanitizer.
 * Both log callbacks below read through their context the way av_log()
 * does (*(AVClass **)avcl), so a freed context is a heap-use-after-free
 * report. Nothing listens on the sender's 127.0.0.1 port; nothing remote
 * is contacted. */

#define SENDER_URL "rist://127.0.0.1:47961"
#define START_LOG "Starting in Main Profile Mode"
#define MAX_CONTEXTS 8

static const void *live[MAX_CONTEXTS];
static int start_logs;
static int stale_logs;

static void set_live(const void *ctx, bool alive)
{
	for (int i = 0; i < MAX_CONTEXTS; i++) {
		if (alive ? !live[i] : live[i] == ctx) {
			live[i] = alive ? ctx : NULL;
			return;
		}
	}
}

static void check_context(const void *ctx)
{
	if (!ctx)
		return;
	const void *volatile cls = *(const void *const *)ctx;
	(void)cls;
	for (int i = 0; i < MAX_CONTEXTS; i++)
		if (live[i] == ctx)
			return;
	stale_logs++;
}

static void count_start(const char *msg)
{
	if (msg && strstr(msg, START_LOG))
		start_logs++;
}

/* obs-ffmpeg-rist.h's log_cb() hands librist's messages to av_log(). */
void av_log(void *avcl, int level, const char *fmt, ...)
{
	(void)level;
	check_context(avcl);
	if (strcmp(fmt, "%s") == 0) {
		va_list args;
		va_start(args, fmt);
		count_start(va_arg(args, const char *));
		va_end(args);
	}
}

/* An OBS RIST output session, allocated and freed as connect_mpegts_url()
 * and close_mpegts_url() do. */
static bool obs_session(void)
{
	URLContext *h = av_mallocz(sizeof(*h));
	h->priv_data = av_mallocz(sizeof(RISTContext));
	h->url = (char *)SENDER_URL;
	set_live(h, true);
	int ret = librist_open(h, h->url);
	if (ret == 0)
		librist_close(h);
	set_live(h, false);
	av_freep(&h->priv_data);
	av_freep(&h);
	return ret == 0;
}

/* Another librist user in the process, set up like FFmpeg's
 * libavformat/librist.c (a rist:// Media Source): its own log callback with
 * its own context as the argument, freed when the session ends. */
struct other_session {
	const void *cls;
	struct rist_logging_settings logging_settings;
};

static int other_log_cb(void *arg, enum rist_log_level level, const char *msg)
{
	(void)level;
	check_context(arg);
	count_start(msg);
	return 0;
}

static bool other_session(void)
{
	struct other_session *o = calloc(1, sizeof(*o));
	struct rist_logging_settings *settings = &o->logging_settings;
	*settings = (struct rist_logging_settings)LOGGING_SETTINGS_INITIALIZER;
	set_live(o, true);
	bool ok = rist_logging_set(&settings, RIST_LOG_INFO, other_log_cb, o, NULL, NULL) == 0;
	struct rist_ctx *ctx = NULL;
	ok = ok && rist_receiver_create(&ctx, RIST_PROFILE_MAIN, settings) == 0;
	if (ctx)
		rist_destroy(ctx);
	set_live(o, false);
	free(o);
	return ok;
}

enum scenario {
	OBS_OUTPUT_TWICE,
	MEDIA_SOURCE_TWICE_THEN_OUTPUT,
};

static int run_scenario(enum scenario scenario)
{
	switch (scenario) {
	case OBS_OUTPUT_TWICE:
		if (!obs_session() || !obs_session())
			return 10;
		return start_logs == 2 ? 0 : 11;
	case MEDIA_SOURCE_TWICE_THEN_OUTPUT:
		/* What obs_module_load() does before any source exists. */
		librist_set_global_logging();
		if (!other_session() || !other_session() || !obs_session())
			return 10;
		return start_logs == 3 ? 0 : 11;
	}
	return 12;
}

static void run_in_child(enum scenario scenario, const char *what)
{
	fflush(NULL);
	pid_t pid = fork();
	assert_true(pid >= 0);
	if (pid == 0) {
		int code = run_scenario(scenario);
		if (code == 0 && stale_logs)
			code = 13;
		if (code)
			fprintf(stderr, "%s: exit %d, %d start log(s), %d through a freed context\n", what, code,
				start_logs, stale_logs);
		fflush(NULL);
		_exit(code);
	}

	int status = 0;
	assert_int_equal(waitpid(pid, &status, 0), pid);
	if (!WIFEXITED(status) || WEXITSTATUS(status) != 0) {
		fprintf(stderr, "%s: a session logged through a freed context (%s %d)\n", what,
			WIFEXITED(status) ? "exit" : "signal",
			WIFEXITED(status) ? WEXITSTATUS(status) : WTERMSIG(status));
		fail();
	}
}

/* Starting a RIST stream again after stopping it. */
static void a_second_output_session_logs_through_a_live_context(void **state)
{
	(void)state;
	run_in_child(OBS_OUTPUT_TWICE, "two RIST output sessions");
}

/* A rist:// Media Source restarted, then a RIST stream started. */
static void another_librist_users_context_never_becomes_the_log_context(void **state)
{
	(void)state;
	run_in_child(MEDIA_SOURCE_TWICE_THEN_OUTPUT, "two other sessions, then an output");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_second_output_session_logs_through_a_live_context),
		cmocka_unit_test(another_librist_users_context_never_becomes_the_log_context),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
