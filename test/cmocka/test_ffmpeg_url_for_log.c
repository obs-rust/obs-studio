#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include "obs-ffmpeg-url-log.h"

/*
 * Output URLs as obs-ffmpeg's log lines print them (obs-rust/obs-studio#6932).
 * Users upload their logs to get help, and an SRT, RIST or custom FFmpeg
 * output URL carries the stream's secrets in its query (passphrase=,
 * streamid=), its authority (user:password@) or its path (a stream key). The
 * printed form keeps the scheme, host and port and redacts the rest; a local
 * file path is printed as is.
 */

static void expect_printed(const char *url, const char *expected)
{
	char out[OBS_FFMPEG_URL_LOG_SIZE];
	memset(out, 'x', sizeof(out));
	const char *printed = obs_ffmpeg_url_for_log(out, sizeof(out), url);
	assert_ptr_equal(printed, out);
	if (strcmp(out, expected) != 0) {
		fprintf(stderr, "'%s' printed as '%s', expected '%s'\n", url ? url : "(NULL)", out, expected);
		fail();
	}
}

/* The usual SRT server field: the query carries the secrets. */
static void an_srt_query_is_redacted(void **state)
{
	(void)state;
	expect_printed("srt://ingest.example.com:9000?passphrase=hunter2hunter2&streamid=#!::r=live/key,m=publish",
		       "srt://ingest.example.com:9000?[redacted]");
	expect_printed("srt://ingest.example.com:9000?streamid=live/abc123",
		       "srt://ingest.example.com:9000?[redacted]");
}

/* RIST credentials go in the authority; the host and port stay. */
static void rist_credentials_are_redacted(void **state)
{
	(void)state;
	expect_printed("rist://user:s3cret@rist.example.com:1968", "rist://[redacted]@rist.example.com:1968");
	expect_printed("rist://user:s3cret@rist.example.com:1968?secret=abc&aes-type=128",
		       "rist://[redacted]@rist.example.com:1968?[redacted]");
	/* An "@" in the password: the host starts after the last one. */
	expect_printed("rist://user:p@ss@rist.example.com:1968", "rist://[redacted]@rist.example.com:1968");
}

/* A custom FFmpeg output to an RTMP server keeps the key in the path. */
static void a_path_is_redacted(void **state)
{
	(void)state;
	expect_printed("rtmp://live.example.com/app/live_123456_abcdef", "rtmp://live.example.com/[redacted]");
	expect_printed("http://example.com:8080/upload/stream.ts#frag", "http://example.com:8080/[redacted]");
	expect_printed("srt://host:9000#frag", "srt://host:9000#[redacted]");
}

/* An "@" after the authority is not credentials. */
static void an_at_sign_in_the_query_is_not_credentials(void **state)
{
	(void)state;
	expect_printed("srt://host:9000?streamid=me@example.com", "srt://host:9000?[redacted]");
	expect_printed("rtmp://host/app/a@b", "rtmp://host/[redacted]");
}

static void an_ipv6_host_is_kept(void **state)
{
	(void)state;
	expect_printed("srt://[2001:db8::1]:9000?passphrase=abcdefghij", "srt://[2001:db8::1]:9000?[redacted]");
	expect_printed("udp://[::1]:1234", "udp://[::1]:1234");
}

/* Nothing to hide: printed as it was. */
static void a_url_without_secrets_is_unchanged(void **state)
{
	(void)state;
	expect_printed("udp://239.0.0.1:1234", "udp://239.0.0.1:1234");
	expect_printed("srt://host:9000", "srt://host:9000");
	expect_printed("srt://host:9000/", "srt://host:9000/");
	expect_printed("tcp://", "tcp://");
}

/* A recording or custom output to a file: a path, not a URL. */
static void a_file_path_is_unchanged(void **state)
{
	(void)state;
	expect_printed("/home/user/Videos/2026-12-15 12-00-00.ts", "/home/user/Videos/2026-12-15 12-00-00.ts");
	expect_printed("C:\\Users\\user\\Videos\\out.mkv", "C:\\Users\\user\\Videos\\out.mkv");
	expect_printed("", "");
}

static void null_prints_as_null(void **state)
{
	(void)state;
	expect_printed(NULL, "(null)");
}

/* A small buffer truncates the printed form and stays NUL-terminated; it
 * never shows a secret that the full form would hide. */
static void a_small_buffer_truncates(void **state)
{
	(void)state;
	char out[16];
	memset(out, 'x', sizeof(out));
	obs_ffmpeg_url_for_log(out, sizeof(out), "rist://user:s3cret@rist.example.com:1968");
	assert_string_equal(out, "rist://[redacte");

	char tiny[1] = {'x'};
	obs_ffmpeg_url_for_log(tiny, sizeof(tiny), "srt://host:9000?passphrase=abcdefghij");
	assert_int_equal(tiny[0], '\0');

	char untouched = 'x';
	assert_ptr_equal(obs_ffmpeg_url_for_log(&untouched, 0, "srt://host"), &untouched);
	assert_int_equal(untouched, 'x');
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(an_srt_query_is_redacted),
		cmocka_unit_test(rist_credentials_are_redacted),
		cmocka_unit_test(a_path_is_redacted),
		cmocka_unit_test(an_at_sign_in_the_query_is_not_credentials),
		cmocka_unit_test(an_ipv6_host_is_kept),
		cmocka_unit_test(a_url_without_secrets_is_unchanged),
		cmocka_unit_test(a_file_path_is_unchanged),
		cmocka_unit_test(null_prints_as_null),
		cmocka_unit_test(a_small_buffer_truncates),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
