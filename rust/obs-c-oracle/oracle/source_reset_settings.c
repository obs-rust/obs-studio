/* Tier 3: the original extracted obs_source_reset_settings() and the
 * production clear adapter. Both sides run on source_update.c's fixture (real
 * private source layout, recording update callback, real source and core
 * signal handlers, optional reentrant nested call through the same entry), and
 * both reach the same exported obs_source_update() and obs_data_clear(). */
#include "obs-internal.h"
#include <stdio.h>
#include <string.h>

void oracle_obs_source_reset_settings(obs_source_t *source, obs_data_t *settings);
#define obs_source_reset_settings oracle_obs_source_reset_settings
#include "obs-source-reset-settings.c.h"
#undef obs_source_reset_settings
#include "source_reset_settings_fields.inc"

struct source_reset_settings_log {
	unsigned count;
	int level;
	char message[256];
};
#if defined(__GNUC__) || defined(__clang__)
static void source_reset_settings_capture(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void source_reset_settings_capture(int level, const char *format, va_list args, void *param)
{
	struct source_reset_settings_log *log = param;
	log->count++;
	log->level = level;
	vsnprintf(log->message, sizeof(log->message), format, args);
}

/* A NULL source: both sides log once at debug with the same message. */
typedef void (*source_reset_settings_fn)(obs_source_t *, obs_data_t *);
typedef void (*source_reset_settings_get_log)(log_handler_t *, void **);
typedef void (*source_reset_settings_set_log)(log_handler_t, void *);
bool oracle_source_reset_settings_logs(source_reset_settings_fn reset, source_reset_settings_get_log get_log,
				       source_reset_settings_set_log set_log, obs_data_t *incoming);
bool oracle_source_reset_settings_logs(source_reset_settings_fn reset, source_reset_settings_get_log get_log,
				       source_reset_settings_set_log set_log, obs_data_t *incoming)
{
	log_handler_t old_handler;
	void *old_param;
	get_log(&old_handler, &old_param);
	struct source_reset_settings_log r = {0}, c = {0};
	set_log(source_reset_settings_capture, &r);
	reset(NULL, incoming);
	set_log(source_reset_settings_capture, &c);
	oracle_obs_source_reset_settings(NULL, incoming);
	set_log(old_handler, old_param);
	return r.count == 1 && c.count == 1 && r.level == LOG_DEBUG && c.level == LOG_DEBUG &&
	       strcmp(r.message, "obs_source_reset_settings: Null 'source' parameter") == 0 &&
	       strcmp(r.message, c.message) == 0;
}
