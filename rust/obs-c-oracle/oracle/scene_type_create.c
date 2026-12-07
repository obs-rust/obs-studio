/* Tier 3 (#6291): the unchanged scene_create(), scene_getname() and
 * group_getname() of libobs/obs-scene-type-create.c.h, renamed
 * oracle_scene_create() and the like, against the Rust exports.
 *
 * Both create from the same real-layout source (of the group type or not)
 * through the same recording stand-ins for bzalloc(), the source's signal
 * handler and signal_handler_add_array(), pthread_mutex_init_recursive()
 * (each mutex answering as scripted), blog(), the core's private data read
 * and bfree(); obs is a thread-local stand-in core here and group_info a
 * stand-in type. The exports reach them through the production adapter
 * (libobs/obs-scene-type-create-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). Each
 * stand-in call is logged with its arguments and answer, then the answer
 * and, for a record, its fields. Planted mutants of the original run
 * through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define STC_TLS __declspec(thread)
#else
#define STC_TLS _Thread_local
#endif

#define STC_LOG_MAX 16
#define STC_ALLOC_MAX 2

enum stc_op {
	OP_ALLOC = 1,
	OP_GET_HANDLER,
	OP_ADD_ARRAY,
	OP_INIT_RECURSIVE,
	OP_BLOG,
	OP_GET_BOOL,
	OP_FREE,
	OP_ANSWER,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct stc_script {
	bool group;
	bool audio_fails;
	bool video_fails;
	bool absolute;
};

/* `a`: a pointer as an index (0 NULL, 1 the record, 2 the source, 3 the
 * signal handler, 4 the record's audio mutex, 5 its video mutex, 6 the
 * private data, 99 anything else) or a small code; `d`: a value. */
struct stc_entry {
	unsigned op;
	unsigned a;
	int64_t d;
};

struct stc_log {
	unsigned count;
	struct stc_entry entries[STC_LOG_MAX];
};

struct stc_run {
	struct stc_log *log;
	const struct stc_script *script;
	struct obs_source *source;
	unsigned allocs;
	struct obs_scene *records[STC_ALLOC_MAX];
	/* Never dereferenced. */
	char handler;
	char private_data;
};

static STC_TLS struct stc_run *current_run;
static STC_TLS struct obs_core *stc_obs;

static unsigned which(const void *ptr)
{
	struct stc_run *run = current_run;
	struct obs_scene *scene = run->allocs ? run->records[run->allocs - 1] : NULL;
	if (!ptr)
		return 0;
	if (scene && ptr == scene)
		return 1;
	if (ptr == run->source)
		return 2;
	if (ptr == &run->handler)
		return 3;
	if (scene && ptr == &scene->audio_mutex)
		return 4;
	if (scene && ptr == &scene->video_mutex)
		return 5;
	if (ptr == &run->private_data)
		return 6;
	return 99;
}

static void record(unsigned op, unsigned a, int64_t d)
{
	struct stc_log *log = current_run->log;
	if (log->count < STC_LOG_MAX) {
		struct stc_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = a;
		e->d = d;
	}
	log->count++;
}

/* FNV-1a over every string of a NULL-terminated array, with the count. */
static int64_t hash_strings(const char **strings)
{
	uint64_t h = 1469598103934665603ULL;
	unsigned count = 0;
	for (; strings && strings[count]; count++) {
		for (const char *c = strings[count]; *c; c++) {
			h ^= (unsigned char)*c;
			h *= 1099511628211ULL;
		}
		h ^= 0xff;
		h *= 1099511628211ULL;
	}
	return (int64_t)((h & ~0xffULL) | count);
}

/* The stand-ins both sides go through. */
static void *stc_rec_bzalloc(size_t size)
{
	struct stc_run *run = current_run;
	if (run->allocs >= STC_ALLOC_MAX)
		abort();
	struct obs_scene *scene = calloc(1, size);
	if (!scene)
		abort();
	run->records[run->allocs++] = scene;
	record(OP_ALLOC, size == sizeof(struct obs_scene), (int64_t)size);
	return scene;
}

static signal_handler_t *stc_rec_get_handler(const obs_source_t *source)
{
	record(OP_GET_HANDLER, which(source), 0);
	return (signal_handler_t *)&current_run->handler;
}

static bool stc_rec_add_array(signal_handler_t *handler, const char **signal_decls)
{
	record(OP_ADD_ARRAY, which(handler), hash_strings(signal_decls));
	return true;
}

static int stc_rec_init_recursive(pthread_mutex_t *mutex)
{
	unsigned id = which(mutex);
	const struct stc_script *script = current_run->script;
	int answer = 0;
	if (id == 4 && script->audio_fails)
		answer = -1;
	if (id == 5 && script->video_fails)
		answer = -1;
	record(OP_INIT_RECURSIVE, id, answer);
	return answer;
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void stc_rec_blog(int level, const char *format, ...)
{
	char line[256];
	va_list args;
	va_start(args, format);
	vsnprintf(line, sizeof(line), format, args);
	va_end(args);
	unsigned id = 99;
	if (strcmp(line, "scene_create: Couldn't initialize audio mutex") == 0)
		id = 1;
	else if (strcmp(line, "scene_create: Couldn't initialize video mutex") == 0)
		id = 2;
	record(OP_BLOG, id, level);
}

static bool stc_rec_get_bool(obs_data_t *data, const char *name)
{
	bool value = current_run->script->absolute;
	record(OP_GET_BOOL, which(data), (strcmp(name, "AbsoluteCoordinates") == 0) | (value << 1));
	return value;
}

/* The record is freed after the run, so a later read is still logged
 * against it. */
static void stc_rec_bfree(void *ptr)
{
	record(OP_FREE, which(ptr), 0);
}

extern const struct obs_source_info stc_group_info;
const struct obs_source_info stc_group_info = {.id = "group"};

#undef bzalloc
#undef bfree
#undef blog
#undef pthread_mutex_init_recursive
#undef signal_handler_add_array
#undef obs_source_get_signal_handler
#undef obs_data_get_bool
#define obs stc_obs
#define group_info stc_group_info
#define bzalloc stc_rec_bzalloc
#define bfree stc_rec_bfree
#define blog stc_rec_blog
#define pthread_mutex_init_recursive stc_rec_init_recursive
#define signal_handler_add_array stc_rec_add_array
#define obs_source_get_signal_handler stc_rec_get_handler
#define obs_data_get_bool stc_rec_get_bool

/* The production adapter the Rust exports call, under its real names. */
#define obs_scene_signals stc_adapter_signals
#include "libobs/obs-scene-type-create-fields.c.h"
#undef obs_scene_signals

/* The original. */
#define obs_scene_signals stc_original_signals
#define scene_getname oracle_scene_getname
#define group_getname oracle_group_getname
#define scene_create oracle_scene_create
#include "libobs/obs-scene-type-create.c.h"
#undef scene_create
#undef group_getname
#undef scene_getname

typedef void *(*create_fn)(obs_data_t *settings, obs_source_t *source);
typedef const char *(*name_fn)(void *unused);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	/* No group check: every record is a scene. */
	bool no_group;
	/* A group's custom size is not set. */
	bool no_custom_size;
	/* The signals are added after the mutexes. */
	bool signals_last;
	/* The video mutex is initialized first. */
	bool video_first;
	/* An audio mutex failure answers NULL without freeing the record. */
	bool audio_leaks;
	/* A video mutex failure goes on as if it succeeded. */
	bool video_ignored;
	/* The private data is read before the mutexes. */
	bool absolute_early;
	/* absolute_coordinates is not stored. */
	bool no_absolute;
	/* The two log lines swapped. */
	bool logs_swapped;
	/* A signal array missing its last declaration. */
	bool short_signals;
};

#define STC_MUTANTS 10

static const struct mutant_shape shapes[STC_MUTANTS] = {
	{.no_group = true},     {.no_custom_size = true}, {.signals_last = true},   {.video_first = true},
	{.audio_leaks = true},  {.video_ignored = true},  {.absolute_early = true}, {.no_absolute = true},
	{.logs_swapped = true}, {.short_signals = true},
};

static STC_TLS const struct mutant_shape *current_shape;

static void mutant_signals(obs_source_t *source)
{
	const struct mutant_shape *m = current_shape;
	const char *shorter[10];
	/* A loop, not memcpy: MSVC warns C4090 (an error under -WX) when an
	 * array of const char pointers is passed as void *. */
	for (size_t i = 0; i < sizeof(shorter) / sizeof(shorter[0]); i++)
		shorter[i] = stc_original_signals[i];
	if (m->short_signals)
		shorter[8] = NULL;
	signal_handler_add_array(obs_source_get_signal_handler(source), shorter);
}

static bool mutant_mutex(struct obs_scene *scene, bool video)
{
	const struct mutant_shape *m = current_shape;
	if (pthread_mutex_init_recursive(video ? &scene->video_mutex : &scene->audio_mutex) == 0)
		return true;
	if (video && m->video_ignored)
		return true;
	if (video != m->logs_swapped)
		blog(LOG_ERROR, "scene_create: Couldn't initialize video "
				"mutex");
	else
		blog(LOG_ERROR, "scene_create: Couldn't initialize audio "
				"mutex");
	if (!video && m->audio_leaks)
		return false;
	bfree(scene);
	return false;
}

static void *mutant_create(obs_data_t *settings, struct obs_source *source)
{
	const struct mutant_shape *m = current_shape;
	struct obs_scene *scene = bzalloc(sizeof(struct obs_scene));
	scene->source = source;
	UNUSED_PARAMETER(settings);

	if (!m->no_group && strcmp(source->info.id, group_info.id) == 0) {
		scene->is_group = true;
		if (!m->no_custom_size)
			os_atomic_store_bool(&scene->custom_size, true);
	}

	bool absolute = false;
	if (m->absolute_early)
		absolute = obs_data_get_bool(obs->data.private_data, "AbsoluteCoordinates");
	if (!m->signals_last)
		mutant_signals(source);
	if (!mutant_mutex(scene, m->video_first))
		return NULL;
	if (!mutant_mutex(scene, !m->video_first))
		return NULL;
	if (m->signals_last)
		mutant_signals(source);
	if (!m->absolute_early)
		absolute = obs_data_get_bool(obs->data.private_data, "AbsoluteCoordinates");
	if (!m->no_absolute)
		scene->absolute_coordinates = absolute;
	return scene;
}

#undef obs_scene_signals
#undef obs_data_get_bool
#undef obs_source_get_signal_handler
#undef signal_handler_add_array
#undef pthread_mutex_init_recursive
#undef blog
#undef bfree
#undef bzalloc
#undef group_info
#undef obs

/* One call of `fn` on a fresh source and core built from the script; the
 * answer and the record's fields go last in the log. */
static void run_one(create_fn fn, const struct stc_script *script, struct stc_log *log)
{
	struct stc_run run;
	memset(&run, 0, sizeof(run));
	memset(log, 0, sizeof(*log));
	run.log = log;
	run.script = script;

	/* A copy, so the type comparison compares contents. */
	char id[8];
	snprintf(id, sizeof(id), "%s", script->group ? "group" : "scene");
	struct obs_source *source = calloc(1, sizeof(*source));
	struct obs_core *core = calloc(1, sizeof(*core));
	if (!source || !core)
		abort();
	source->info.id = id;
	core->data.private_data = (obs_data_t *)&run.private_data;
	run.source = source;

	struct stc_run *prev_run = current_run;
	struct obs_core *prev_obs = stc_obs;
	current_run = &run;
	stc_obs = core;
	struct obs_scene *scene = fn(NULL, source);
	record(OP_ANSWER, which(scene), 0);
	if (scene)
		record(OP_FIELDS, which(scene->source),
		       scene->is_group | (os_atomic_load_bool(&scene->custom_size) << 1) |
			       (scene->absolute_coordinates << 2));
	stc_obs = prev_obs;
	current_run = prev_run;

	for (unsigned i = 0; i < run.allocs; i++)
		free(run.records[i]);
	free(core);
	free(source);
}

static bool same_log(const struct stc_log *a, const struct stc_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < STC_LOG_MAX ? a->count : STC_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct stc_entry *x = &a->entries[i];
		const struct stc_entry *y = &b->entries[i];
		if (x->op != y->op || x->a != y->a || x->d != y->d)
			return false;
	}
	return true;
}

static unsigned compare(create_fn a_fn, create_fn b_fn, const struct stc_script *script)
{
	struct stc_log a;
	struct stc_log b;
	run_one(a_fn, script, &a);
	run_one(b_fn, script, &b);
	return same_log(&a, &b) ? 0 : 1;
}

unsigned oracle_scene_type_create_probe(create_fn create, const struct stc_script *script);
unsigned oracle_scene_type_names_probe(name_fn scene_name, name_fn group_name);
unsigned oracle_scene_type_create_mutants(void);
unsigned oracle_scene_type_create_mutant_probe(unsigned index, const struct stc_script *script);

/* The original against the export. */
unsigned oracle_scene_type_create_probe(create_fn create, const struct stc_script *script)
{
	return compare(oracle_scene_create, create, script);
}

/* 0 when both names match the original's, whatever the argument; bit 0 the
 * scene name differs, bit 1 the group name. */
unsigned oracle_scene_type_names_probe(name_fn scene_name, name_fn group_name)
{
	unsigned result = 0;
	char arg;
	void *args[] = {NULL, &arg};
	for (size_t i = 0; i < sizeof(args) / sizeof(args[0]); i++) {
		const char *a = scene_name(args[i]);
		const char *b = group_name(args[i]);
		if (!a || strcmp(a, oracle_scene_getname(args[i])) != 0)
			result |= 1;
		if (!b || strcmp(b, oracle_group_getname(args[i])) != 0)
			result |= 2;
	}
	return result;
}

unsigned oracle_scene_type_create_mutants(void)
{
	return STC_MUTANTS;
}

/* The original against planted mutant `index`; nonzero when it differs. */
unsigned oracle_scene_type_create_mutant_probe(unsigned index, const struct stc_script *script)
{
	if (index >= STC_MUTANTS)
		return 0;
	const struct mutant_shape *prev = current_shape;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_scene_create, mutant_create, script);
	current_shape = prev;
	return result;
}
