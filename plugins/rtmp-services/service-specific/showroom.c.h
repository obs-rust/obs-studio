#include "plugins/rtmp-services/build/rtmp-services.pch.h"

struct showroom_ingest_info {
	char *access_key;
	uint64_t last_time;
	struct showroom_ingest ingest;
};

static pthread_mutex_t showroom_mutex = PTHREAD_MUTEX_INITIALIZER;
static DARRAY(struct showroom_ingest_info) cur_ingests = {0};

void init_showroom_data(void)
{
	da_init(cur_ingests);
	pthread_mutex_init(&showroom_mutex, NULL);
}

void showroom_ingest_free(struct showroom_ingest *ingest)
{
	if (!ingest)
		return;
	bfree(ingest->url);
	bfree(ingest->key);
	ingest->url = NULL;
	ingest->key = NULL;
}

void free_showroom_data(void)
{
	pthread_mutex_lock(&showroom_mutex);
	for (size_t i = 0; i < cur_ingests.num; i++) {
		struct showroom_ingest_info *info = &cur_ingests.array[i];
		bfree(info->access_key);
		showroom_ingest_free(&info->ingest);
	}

	da_free(cur_ingests);
	pthread_mutex_unlock(&showroom_mutex);
	pthread_mutex_destroy(&showroom_mutex);
}

static size_t showroom_write_cb(void *data, size_t size, size_t nmemb, void *user_pointer)
{
	struct dstr *json = user_pointer;
	size_t realsize = size * nmemb;
	dstr_ncat(json, data, realsize);
	return realsize;
}

static struct showroom_ingest_info *showroom_find_ingest_locked(const char *access_key)
{
	for (size_t i = 0; i < cur_ingests.num; i++) {
		struct showroom_ingest_info *info = &cur_ingests.array[i];
		if (strcmp(info->access_key, access_key) == 0)
			return info;
	}

	return NULL;
}

#ifndef SEC_TO_NSEC
#define SEC_TO_NSEC 1000000000ULL
#endif

static bool get_ingest_from_json(const char *str, const char *access_key, struct showroom_ingest *out)
{
	json_error_t error;
	json_t *root = json_loads(str, JSON_REJECT_DUPLICATES, &error);
	if (!root)
		return false;

	const char *url_str = json_string_value(json_object_get(root, "streaming_url_rtmp"));
	const char *key_str = json_string_value(json_object_get(root, "streaming_key"));

	char *cached_url = bstrdup(url_str);
	char *cached_key = bstrdup(key_str);
	char *out_url = bstrdup(url_str);
	char *out_key = bstrdup(key_str);

	json_decref(root);

	pthread_mutex_lock(&showroom_mutex);
	struct showroom_ingest_info *info = showroom_find_ingest_locked(access_key);
	if (!info) {
		info = da_push_back_new(cur_ingests);
		info->access_key = bstrdup(access_key);
	}

	showroom_ingest_free(&info->ingest);
	info->ingest.url = cached_url;
	info->ingest.key = cached_key;
	info->last_time = os_gettime_ns() / SEC_TO_NSEC;
	pthread_mutex_unlock(&showroom_mutex);

	out->url = out_url;
	out->key = out_key;
	return true;
}

bool showroom_get_ingest(const char *server, const char *access_key, struct showroom_ingest *out)
{
	if (!out)
		return false;
	out->url = NULL;
	out->key = NULL;

	if (!server || !access_key)
		return false;

	pthread_mutex_lock(&showroom_mutex);
	struct showroom_ingest_info *info = showroom_find_ingest_locked(access_key);
	if (info) {
		/* this function is called a bunch of times for the same data,
		 * so in order to prevent multiple unnecessary queries in a
		 * short period of time, return the same data for 10 seconds */
		uint64_t ts_sec = os_gettime_ns() / SEC_TO_NSEC;
		if (ts_sec >= info->last_time && (ts_sec - info->last_time) < 10) {
			out->url = bstrdup(info->ingest.url);
			out->key = bstrdup(info->ingest.key);
			pthread_mutex_unlock(&showroom_mutex);
			return true;
		}
	}
	pthread_mutex_unlock(&showroom_mutex);

	CURL *curl_handle;
	CURLcode res;
	struct dstr json = {0};
	struct dstr uri = {0};
	long response_code = 0;
	bool success = false;

	curl_handle = curl_easy_init();
	if (!curl_handle) {
		blog(LOG_WARNING, "showroom_get_ingest: curl_easy_init() failed");
		return false;
	}

	dstr_copy(&uri, server);
	dstr_cat(&uri, access_key);
	curl_easy_setopt(curl_handle, CURLOPT_URL, uri.array);
	curl_easy_setopt(curl_handle, CURLOPT_SSL_VERIFYPEER, 1L);
	curl_easy_setopt(curl_handle, CURLOPT_SSL_VERIFYHOST, 2L);
	curl_easy_setopt(curl_handle, CURLOPT_TIMEOUT, 30L);
	curl_easy_setopt(curl_handle, CURLOPT_WRITEFUNCTION, showroom_write_cb);
	curl_easy_setopt(curl_handle, CURLOPT_WRITEDATA, (void *)&json);
	curl_obs_set_revoke_setting(curl_handle);

	res = curl_easy_perform(curl_handle);
	dstr_free(&uri);
	if (res != CURLE_OK) {
		blog(LOG_WARNING, "showroom_get_ingest: curl_easy_perform() failed: %s", curl_easy_strerror(res));
		goto cleanup;
	}

	curl_easy_getinfo(curl_handle, CURLINFO_RESPONSE_CODE, &response_code);
	if (response_code != 200) {
		blog(LOG_WARNING,
		     "showroom_get_ingest: curl_easy_perform() returned "
		     "code: %ld",
		     response_code);
		goto cleanup;
	}

	if (json.len == 0) {
		blog(LOG_WARNING, "showroom_get_ingest: curl_easy_perform() returned "
				  "empty response");
		goto cleanup;
	}

	success = get_ingest_from_json(json.array, access_key, out);

cleanup:
	curl_easy_cleanup(curl_handle);
	dstr_free(&json);
	return success;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef SEC_TO_NSEC
