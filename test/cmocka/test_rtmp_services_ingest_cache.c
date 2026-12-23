/* obs-rust/obs-studio#7539: nimotv and showroom ingest caches must guard
 * shared state with a mutex, return caller-owned copies so concurrent refresh
 * or darray reallocation cannot UAF callers, and guard curl_easy_escape()
 * against NULL returns. */

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include "plugins/rtmp-services/build/rtmp-services.pch.h"

struct fake_curl_handle {
	char url[512];
	size_t (*write_cb)(void *, size_t, size_t, void *);
	void *write_data;
	long response_code;
};

static volatile long fake_clock_sec = 1000;
static volatile long fake_generation = 1;
static volatile long fake_curl_performs = 0;
static volatile long fake_escape_fail = 0;
static volatile long fake_init_fail = 0;
static volatile long fake_http_code = 200;

static time_t fake_time(time_t *tloc)
{
	time_t now = (time_t)os_atomic_load_long(&fake_clock_sec);
	if (tloc)
		*tloc = now;
	return now;
}

static uint64_t fake_os_gettime_ns(void)
{
	return (uint64_t)os_atomic_load_long(&fake_clock_sec) * 1000000000ULL;
}

static CURL *fake_curl_easy_init(void)
{
	if (os_atomic_load_long(&fake_init_fail))
		return NULL;
	return (CURL *)calloc(1, sizeof(struct fake_curl_handle));
}

static char *fake_curl_easy_escape(CURL *handle, const char *string, int length)
{
	(void)handle;
	if (os_atomic_load_long(&fake_escape_fail) || !string)
		return NULL;
	size_t len = length > 0 ? (size_t)length : strlen(string);
	char *copy = malloc(len + 1);
	if (!copy)
		return NULL;
	memcpy(copy, string, len);
	copy[len] = '\0';
	return copy;
}

static void fake_curl_free(void *ptr)
{
	free(ptr);
}

static CURLcode fake_curl_easy_setopt(CURL *handle, CURLoption option, ...)
{
	struct fake_curl_handle *h = (struct fake_curl_handle *)handle;
	va_list ap;
	va_start(ap, option);
	switch (option) {
	case CURLOPT_URL: {
		const char *url = va_arg(ap, const char *);
		if (h && url)
			snprintf(h->url, sizeof(h->url), "%s", url);
		break;
	}
	case CURLOPT_WRITEFUNCTION:
		if (h)
			h->write_cb = va_arg(ap, size_t (*)(void *, size_t, size_t, void *));
		break;
	case CURLOPT_WRITEDATA:
		if (h)
			h->write_data = va_arg(ap, void *);
		break;
	default:
		break;
	}
	va_end(ap);
	return CURLE_OK;
}

static CURLcode fake_curl_easy_perform(CURL *handle)
{
	struct fake_curl_handle *h = (struct fake_curl_handle *)handle;
	if (!h)
		return CURLE_FAILED_INIT;

	long gen = os_atomic_load_long(&fake_generation);
	long code = os_atomic_load_long(&fake_http_code);
	h->response_code = code;
	os_atomic_inc_long(&fake_curl_performs);

	if (code == 200 && h->write_cb) {
		char body[256];
		if (strstr(h->url, "nimo.tv") != NULL) {
			snprintf(body, sizeof(body),
				 "{\"ingests\":[{\"url\":\"rtmp://nimo-%ld.example/live\"}]}", gen);
		} else {
			snprintf(body, sizeof(body),
				 "{\"streaming_url_rtmp\":\"rtmp://showroom-%ld.example/live\","
				 "\"streaming_key\":\"sk-%ld\"}",
				 gen, gen);
		}
		h->write_cb(body, 1, strlen(body), h->write_data);
	}
	return CURLE_OK;
}

static CURLcode fake_curl_easy_getinfo(CURL *handle, CURLINFO info, ...)
{
	struct fake_curl_handle *h = (struct fake_curl_handle *)handle;
	va_list ap;
	va_start(ap, info);
	if (info == CURLINFO_RESPONSE_CODE) {
		long *out = va_arg(ap, long *);
		if (out && h)
			*out = h->response_code;
	}
	va_end(ap);
	return CURLE_OK;
}

static void fake_curl_easy_cleanup(CURL *handle)
{
	free(handle);
}

static const char *fake_curl_easy_strerror(CURLcode code)
{
	(void)code;
	return "fake curl error";
}

#undef curl_easy_init
#undef curl_easy_escape
#undef curl_free
#undef curl_easy_setopt
#undef curl_easy_perform
#undef curl_easy_getinfo
#undef curl_easy_cleanup
#undef curl_easy_strerror
#undef time
#undef os_gettime_ns

#define curl_easy_init fake_curl_easy_init
#define curl_easy_escape fake_curl_easy_escape
#define curl_free fake_curl_free
#define curl_easy_setopt fake_curl_easy_setopt
#define curl_easy_perform fake_curl_easy_perform
#define curl_easy_getinfo fake_curl_easy_getinfo
#define curl_easy_cleanup fake_curl_easy_cleanup
#define curl_easy_strerror fake_curl_easy_strerror
#define time fake_time
#define os_gettime_ns fake_os_gettime_ns

#include "plugins/rtmp-services/service-specific/nimotv.c.h"
#include "plugins/rtmp-services/service-specific/showroom.c.h"

#undef curl_easy_init
#undef curl_easy_escape
#undef curl_free
#undef curl_easy_setopt
#undef curl_easy_perform
#undef curl_easy_getinfo
#undef curl_easy_cleanup
#undef curl_easy_strerror
#undef time
#undef os_gettime_ns

static void reset_fakes(void)
{
	os_atomic_set_long(&fake_clock_sec, 1000);
	os_atomic_set_long(&fake_generation, 1);
	os_atomic_set_long(&fake_curl_performs, 0);
	os_atomic_set_long(&fake_escape_fail, 0);
	os_atomic_set_long(&fake_init_fail, 0);
	os_atomic_set_long(&fake_http_code, 200);
}

static void nimotv_returned_url_survives_refresh(void **state)
{
	(void)state;
	reset_fakes();

	const char *first = nimotv_get_ingest("stream-key");
	assert_non_null(first);
	assert_string_equal(first, "rtmp://nimo-1.example/live");

	/* Expire the 2-second cache and refresh to generation 2. */
	os_atomic_set_long(&fake_clock_sec, 1010);
	os_atomic_set_long(&fake_generation, 2);

	const char *second = nimotv_get_ingest("stream-key");
	assert_non_null(second);
	assert_string_equal(second, "rtmp://nimo-2.example/live");

	/* Previous caller's URL must remain readable without UAF. */
	assert_string_equal(first, "rtmp://nimo-1.example/live");
}

static void nimotv_escape_oom_returns_null(void **state)
{
	(void)state;
	reset_fakes();
	os_atomic_set_long(&fake_clock_sec, 2000);
	os_atomic_set_long(&fake_escape_fail, 1);

	const char *url = nimotv_get_ingest("stream-key");
	assert_null(url);
}

static void showroom_returned_ingest_survives_realloc(void **state)
{
	(void)state;
	reset_fakes();

	struct showroom_ingest *first = showroom_get_ingest("https://showroom.example/api?k=", "key-0");
	assert_non_null(first);
	assert_string_equal(first->url, "rtmp://showroom-1.example/live");
	assert_string_equal(first->key, "sk-1");

	/* Insert enough distinct keys to force cur_ingests darray reallocation. */
	for (int i = 1; i <= 16; i++) {
		char key_buf[32];
		snprintf(key_buf, sizeof(key_buf), "key-%d", i);
		struct showroom_ingest *other = showroom_get_ingest("https://showroom.example/api?k=", key_buf);
		assert_non_null(other);
		assert_string_equal(other->url, "rtmp://showroom-1.example/live");
	}

	/* First caller's ingest pointer and strings must remain valid without UAF. */
	assert_string_equal(first->url, "rtmp://showroom-1.example/live");
	assert_string_equal(first->key, "sk-1");

	free_showroom_data();
}

static void showroom_returned_ingest_survives_refresh_and_unload(void **state)
{
	(void)state;
	reset_fakes();

	struct showroom_ingest *first = showroom_get_ingest("https://showroom.example/api?k=", "shared-key");
	assert_non_null(first);
	assert_string_equal(first->url, "rtmp://showroom-1.example/live");
	assert_string_equal(first->key, "sk-1");

	/* Expire the 10-second cache and refresh. */
	os_atomic_set_long(&fake_clock_sec, 1020);
	os_atomic_set_long(&fake_generation, 2);

	struct showroom_ingest *second = showroom_get_ingest("https://showroom.example/api?k=", "shared-key");
	assert_non_null(second);
	assert_string_equal(second->url, "rtmp://showroom-2.example/live");
	assert_string_equal(second->key, "sk-2");

	/* Previous caller's data must remain readable even after refresh and unload. */
	assert_string_equal(first->url, "rtmp://showroom-1.example/live");
	assert_string_equal(first->key, "sk-1");

	free_showroom_data();

	assert_string_equal(first->url, "rtmp://showroom-1.example/live");
	assert_string_equal(second->url, "rtmp://showroom-2.example/live");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(nimotv_returned_url_survives_refresh),
		cmocka_unit_test(nimotv_escape_oom_returns_null),
		cmocka_unit_test(showroom_returned_ingest_survives_realloc),
		cmocka_unit_test(showroom_returned_ingest_survives_refresh_and_unload),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
