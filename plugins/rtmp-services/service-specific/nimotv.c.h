#include "plugins/rtmp-services/build/rtmp-services.pch.h"

struct nimotv_mem_struct {
	char *memory;
	size_t size;
};

static pthread_mutex_t nimotv_mutex = PTHREAD_MUTEX_INITIALIZER;
static char *current_ingest = NULL;
static time_t last_time = -1;

void init_nimotv_data(void)
{
	pthread_mutex_init(&nimotv_mutex, NULL);
}

void unload_nimotv_data(void)
{
	pthread_mutex_lock(&nimotv_mutex);
	bfree(current_ingest);
	current_ingest = NULL;
	last_time = -1;
	pthread_mutex_unlock(&nimotv_mutex);
	pthread_mutex_destroy(&nimotv_mutex);
}

static size_t nimotv_write_cb(void *contents, size_t size, size_t nmemb, void *userp)
{
	size_t realsize = size * nmemb;
	struct nimotv_mem_struct *mem = (struct nimotv_mem_struct *)userp;

	char *ptr = realloc(mem->memory, mem->size + realsize + 1);
	if (ptr == NULL) {
		blog(LOG_WARNING, "nimotv_write_cb: realloc returned NULL");
		return 0;
	}

	mem->memory = ptr;
	memcpy(&(mem->memory[mem->size]), contents, realsize);
	mem->size += realsize;
	mem->memory[mem->size] = 0;

	return realsize;
}

static char *load_ingest(const char *json)
{
	json_t *root = json_loads(json, 0, NULL);
	char *ingest = NULL;
	if (!root)
		return ingest;

	json_t *recommended_ingests = json_object_get(root, "ingests");
	if (recommended_ingests) {
		json_t *recommended = json_array_get(recommended_ingests, 0);
		if (recommended) {
			json_t *item_url = json_object_get(recommended, "url");
			if (item_url) {
				const char *url = json_string_value(item_url);
				ingest = bstrdup(url);
			}
		}
	}

	json_decref(root);
	return ingest;
}

char *nimotv_get_ingest(const char *key)
{
	pthread_mutex_lock(&nimotv_mutex);
	if (current_ingest != NULL) {
		time_t now = time(NULL);
		double diff = difftime(now, last_time);
		if (diff >= 0.0 && diff < 2.0) {
			char *cached = bstrdup(current_ingest);
			pthread_mutex_unlock(&nimotv_mutex);
			blog(LOG_INFO, "nimotv_get_ingest: returning ingest from cache: %s", cached);
			return cached;
		}
	}
	pthread_mutex_unlock(&nimotv_mutex);

	if (!key) {
		blog(LOG_WARNING, "nimotv_get_ingest: missing stream key");
		return NULL;
	}

	CURL *curl_handle;
	CURLcode res;
	struct nimotv_mem_struct chunk;
	struct dstr uri;
	long response_code = 0;

	curl_handle = curl_easy_init();
	if (!curl_handle) {
		blog(LOG_WARNING, "nimotv_get_ingest: curl_easy_init() failed");
		return NULL;
	}

	char *encoded_key = curl_easy_escape(curl_handle, key, 0);
	if (!encoded_key) {
		blog(LOG_WARNING, "nimotv_get_ingest: curl_easy_escape() failed");
		curl_easy_cleanup(curl_handle);
		return NULL;
	}

	chunk.memory = malloc(1); /* will be grown as needed by realloc */
	if (!chunk.memory) {
		blog(LOG_WARNING, "nimotv_get_ingest: malloc() failed");
		curl_free(encoded_key);
		curl_easy_cleanup(curl_handle);
		return NULL;
	}
	chunk.memory[0] = 0;
	chunk.size = 0; /* no data at this point */

	dstr_init(&uri);
	dstr_copy(&uri, "https://globalcdnweb.nimo.tv/api/ingests/nimo?id=");
	dstr_ncat(&uri, encoded_key, strlen(encoded_key));
	curl_free(encoded_key);

	curl_easy_setopt(curl_handle, CURLOPT_URL, uri.array);
	curl_easy_setopt(curl_handle, CURLOPT_SSL_VERIFYPEER, 1L);
	curl_easy_setopt(curl_handle, CURLOPT_SSL_VERIFYHOST, 2L);
	curl_easy_setopt(curl_handle, CURLOPT_TIMEOUT, 3L);
	curl_easy_setopt(curl_handle, CURLOPT_WRITEFUNCTION, nimotv_write_cb);
	curl_easy_setopt(curl_handle, CURLOPT_WRITEDATA, (void *)&chunk);
	curl_obs_set_revoke_setting(curl_handle);

	res = curl_easy_perform(curl_handle);
	dstr_free(&uri);

	if (res != CURLE_OK) {
		blog(LOG_WARNING, "nimotv_get_ingest: curl_easy_perform() failed: %s", curl_easy_strerror(res));
		curl_easy_cleanup(curl_handle);
		free(chunk.memory);
		return NULL;
	}

	curl_easy_getinfo(curl_handle, CURLINFO_RESPONSE_CODE, &response_code);
	if (response_code != 200) {
		blog(LOG_WARNING, "nimotv_get_ingest: curl_easy_perform() returned code: %ld", response_code);
		curl_easy_cleanup(curl_handle);
		free(chunk.memory);
		return NULL;
	}

	curl_easy_cleanup(curl_handle);

	if (chunk.size == 0) {
		blog(LOG_WARNING, "nimotv_get_ingest: curl_easy_perform() returned empty response");
		free(chunk.memory);
		return NULL;
	}

	char *loaded = load_ingest(chunk.memory);
	free(chunk.memory);

	pthread_mutex_lock(&nimotv_mutex);
	bfree(current_ingest);
	current_ingest = loaded;
	last_time = time(NULL);
	char *result = bstrdup(current_ingest);
	pthread_mutex_unlock(&nimotv_mutex);

	blog(LOG_INFO, "nimotv_get_ingest: returning ingest: %s", result ? result : "(null)");

	return result;
}
