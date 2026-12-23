#pragma once

#include <stdbool.h>

struct showroom_ingest {
	char *url;
	char *key;
};

extern void init_showroom_data(void);
extern void free_showroom_data(void);
extern void showroom_ingest_free(struct showroom_ingest *ingest);
extern bool showroom_get_ingest(const char *server, const char *access_key, struct showroom_ingest *out);
