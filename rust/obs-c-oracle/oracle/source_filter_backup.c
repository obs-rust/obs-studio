/* The C reference of the backup and the real adapter; obs_save_source,
 * obs_source_get_ref and obs_source_release are fixture seams, the fb_
 * stand-ins (the real names are the Rust exports in the same test binary).
 * Tier 2 exercises the unchanged characterization with the real serializer.
 *
 * The MSVC UCRT headers define snprintf, sprintf and friends inline in every
 * object that includes them. A COFF link of an unrelated test (the obs-util
 * lib test) can then take this archive member for snprintf and fail on its
 * obs_data_* references, depending only on the member order. So this member
 * neither defines nor calls them: _NO_CRT_STDIO_INLINE turns the inline
 * definitions into declarations, and the small formatters below cover the
 * fixture's names and the one %s log message. */
#define _NO_CRT_STDIO_INLINE
#include <errno.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"
static obs_data_t *fb_save_source(obs_source_t *source);
static obs_source_t *fb_get_ref(obs_source_t *source);
static void fb_release(obs_source_t *source);
obs_data_array_t *oracle_obs_source_backup_filters(obs_source_t *source);
#define obs_save_source fb_save_source
#define obs_source_get_ref fb_get_ref
#define obs_source_release fb_release
#define obs_source_backup_filters oracle_obs_source_backup_filters
#include "obs-source-filter-backup.c.h"
#undef obs_source_backup_filters
#include "source_filter_backup_fields.inc"
#undef obs_save_source
#undef obs_source_get_ref
#undef obs_source_release

/* The filter is being destroyed: no reference can be taken. */
#define ORACLE_FILTER_BACKUP_NO_REF 253
#define ORACLE_FILTER_BACKUP_NULL_SAVE 254

/* What the first save does to the list. */
enum backup_change {
	BACKUP_CHANGE_NONE,
	BACKUP_CHANGE_GROW,
	BACKUP_CHANGE_SHRINK,
	BACKUP_CHANGE_SWAP_ENDS,
	BACKUP_CHANGE_CLEAR,
};

static void backup_append(char *out, size_t size, size_t *len, const char *text)
{
	while (*text && *len + 1 < size)
		out[(*len)++] = *text++;
	out[*len] = '\0';
}

static void backup_name(char *out, size_t size, const char *prefix, unsigned value)
{
	char digits[12];
	size_t n = 0, len = 0;
	do {
		digits[n++] = (char)('0' + value % 10);
		value /= 10;
	} while (value);
	backup_append(out, size, &len, prefix);
	while (n && len + 1 < size)
		out[len++] = digits[--n];
	out[len] = '\0';
}

/* Formats only %s and %%, enough for the null-parameter blog() message. */
static void backup_format(char *out, size_t size, const char *format, va_list args)
{
	size_t len = 0;
	out[0] = '\0';
	for (; *format && len + 1 < size; format++) {
		if (format[0] == '%' && format[1] == 's') {
			backup_append(out, size, &len, va_arg(args, const char *));
			format++;
		} else if (format[0] == '%' && format[1] == '%') {
			backup_append(out, size, &len, "%");
			format++;
		} else {
			out[len++] = *format;
			out[len] = '\0';
		}
	}
}

struct backup_fixture;
struct backup_entry {
	struct obs_source source;
	struct backup_fixture *owner;
	unsigned char value;
	unsigned refs;
};

struct backup_fixture {
	struct obs_source parent;
	struct backup_entry entries[16];
	obs_source_t *items[16];
	size_t saves;
	/* References only under the lock; saves and releases only without it. */
	bool locked_right;
	unsigned change;
};

static void backup_expect_lock(struct backup_fixture *fixture, bool locked)
{
	/* The fixture's mutex is not recursive, so this thread sees its own lock. */
	int result = pthread_mutex_trylock(&fixture->parent.filter_mutex);
	fixture->locked_right = fixture->locked_right && result == (locked ? EBUSY : 0);
	if (result == 0)
		pthread_mutex_unlock(&fixture->parent.filter_mutex);
}

static void backup_change_list(struct backup_fixture *fixture)
{
	size_t *num = &fixture->parent.filters.num;
	obs_source_t **items = fixture->items;
	switch (fixture->change) {
	case BACKUP_CHANGE_GROW:
		if (*num < 16)
			(*num)++;
		break;
	case BACKUP_CHANGE_SHRINK:
		(*num)--;
		break;
	case BACKUP_CHANGE_SWAP_ENDS: {
		obs_source_t *first = items[0];
		items[0] = items[*num - 1];
		items[*num - 1] = first;
		break;
	}
	case BACKUP_CHANGE_CLEAR:
		*num = 0;
		break;
	default:
		break;
	}
}

static obs_source_t *fb_get_ref(obs_source_t *source)
{
	struct backup_entry *entry = source->context.data;
	backup_expect_lock(entry->owner, true);
	if (entry->value == ORACLE_FILTER_BACKUP_NO_REF)
		return NULL;
	entry->refs++;
	return source;
}

static void fb_release(obs_source_t *source)
{
	struct backup_entry *entry = source->context.data;
	backup_expect_lock(entry->owner, false);
	entry->owner->locked_right = entry->owner->locked_right && entry->refs == 1;
	entry->refs--;
}

static obs_data_t *fb_save_source(obs_source_t *source)
{
	struct backup_entry *entry = source->context.data;
	struct backup_fixture *fixture = entry->owner;
	backup_expect_lock(fixture, false);
	fixture->locked_right = fixture->locked_right && entry->refs == 1;
	if (++fixture->saves == 1)
		backup_change_list(fixture);
	/* A save that fails gives NULL; the loop pushes it all the same. */
	if (entry->value == ORACLE_FILTER_BACKUP_NULL_SAVE)
		return NULL;
	char name[32], uuid[32];
	backup_name(name, sizeof(name), "filter-", (unsigned)entry->value);
	backup_name(uuid, sizeof(uuid), "uuid-", (unsigned)entry->value);
	obs_data_t *saved = obs_data_create();
	obs_data_set_string(saved, "name", name);
	obs_data_set_string(saved, "id", "backup_filter");
	obs_data_set_string(saved, "versioned_id", "backup_filter");
	obs_data_set_string(saved, "uuid", uuid);
	obs_data_set_bool(saved, "enabled", (entry->value & 1) != 0);
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "marker", entry->value);
	obs_data_set_int(settings, "save_ordinal", (long long)fixture->saves);
	obs_data_set_obj(saved, "settings", settings);
	obs_data_release(settings);
	return saved;
}

void *oracle_filter_backup_new(const unsigned char *values, size_t count, unsigned change);
void *oracle_filter_backup_new(const unsigned char *values, size_t count, unsigned change)
{
	if (count > 16)
		return NULL;
	struct backup_fixture *fixture = calloc(1, sizeof(*fixture));
	if (!fixture)
		return NULL;
	if (pthread_mutex_init(&fixture->parent.filter_mutex, NULL) != 0) {
		free(fixture);
		return NULL;
	}
	fixture->locked_right = true;
	fixture->change = change;
	for (size_t i = 0; i < 16; i++) {
		fixture->entries[i].owner = fixture;
		fixture->entries[i].value = i < count ? values[i] : 238;
		fixture->entries[i].source.context.data = &fixture->entries[i];
		fixture->items[i] = &fixture->entries[i].source;
	}
	fixture->parent.filters.array = fixture->items;
	fixture->parent.filters.num = count;
	fixture->parent.filters.capacity = 16;
	return fixture;
}

bool oracle_filter_backup_healthy(void *handle, size_t expected_saves, size_t expected_count);
bool oracle_filter_backup_healthy(void *handle, size_t expected_saves, size_t expected_count)
{
	struct backup_fixture *fixture = handle;
	int result = pthread_mutex_trylock(&fixture->parent.filter_mutex);
	if (result != 0)
		return false;
	pthread_mutex_unlock(&fixture->parent.filter_mutex);
	bool ok = fixture->locked_right && fixture->saves == expected_saves &&
		  fixture->parent.filters.array == fixture->items && fixture->parent.filters.capacity == 16 &&
		  fixture->parent.filters.num == expected_count;
	for (size_t i = 0; i < 16; i++)
		ok = ok && fixture->entries[i].refs == 0 &&
		     (fixture->change == BACKUP_CHANGE_SWAP_ENDS ||
		      fixture->items[i] == &fixture->entries[i].source);
	return ok;
}

bool oracle_filter_backup_free(void *handle);
bool oracle_filter_backup_free(void *handle)
{
	struct backup_fixture *fixture = handle;
	int result = pthread_mutex_destroy(&fixture->parent.filter_mutex);
	free(fixture);
	return result == 0;
}

struct backup_log {
	unsigned count;
	int level;
	char message[128];
};
#if defined(__GNUC__) || defined(__clang__)
static void backup_capture(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void backup_capture(int level, const char *format, va_list args, void *param)
{
	struct backup_log *log = param;
	log->count++;
	log->level = level;
	backup_format(log->message, sizeof(log->message), format, args);
}

typedef obs_data_array_t *(*backup_fn)(obs_source_t *);
typedef void (*backup_get_log)(log_handler_t *, void **);
typedef void (*backup_set_log)(log_handler_t, void *);
bool oracle_filter_backup_logs(backup_fn backup, backup_get_log get, backup_set_log set);
bool oracle_filter_backup_logs(backup_fn backup, backup_get_log get, backup_set_log set)
{
	log_handler_t old;
	void *param;
	get(&old, &param);
	struct backup_log r = {0}, c = {0};
	set(backup_capture, &r);
	obs_data_array_t *rust_value = backup(NULL);
	set(backup_capture, &c);
	obs_data_array_t *c_value = oracle_obs_source_backup_filters(NULL);
	set(old, param);
	return !rust_value && !c_value && r.count == 1 && c.count == 1 && r.level == LOG_DEBUG &&
	       c.level == LOG_DEBUG && strcmp(r.message, "obs_source_backup_filters: Null 'source' parameter") == 0 &&
	       strcmp(r.message, c.message) == 0;
}
