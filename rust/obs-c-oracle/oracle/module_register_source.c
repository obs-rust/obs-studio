/* Original obs_register_source_s() (#6343) and the real-header adapters of
 * obs-module-register-source-fields.c.h on one recording fixture. Under
 * cargo test these adapters are the only definitions of their real names, so
 * the Rust shim reaches this fixture.
 *
 * The fixture stands in for obs->input_types, obs->filter_types,
 * obs->transition_types and obs->source_types (a real core's darrays),
 * loadingModule (a real struct obs_module), get_source_info2() (the same
 * walk over the fixture's source list, traced with its id and version),
 * blog() (formats into the trace), bstrdup() (traced with its string) and
 * the caller's free_type_data (traced with its argument). Both sides get the
 * same caller structure: every byte not set by the case is a nonzero
 * pattern, so a copy past the whole fields shows in the pushed type.
 * obs_module_register_copy_*() and obs_module_source_rules_*() are the real
 * (Rust) functions on both sides.
 *
 * The pushed types are compared byte for byte with their id pointers
 * cleared, and their ids (each side allocates its own) as strings.
 *
 * Excluded: a NULL info or NULL id, outside the C contract
 * (get_source_info2() compares the id). The fixture is process-wide: the
 * Rust test serializes the probes. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MRSRC_ID_MAX 32
#define MRSRC_TRACE_MAX 4096
#define MRSRC_INFO_SLACK 64

/* Callback bits of a case: the four callbacks the rules read, then some the
 * copy carries but nothing reads. */
#define MRSRC_GET_NAME (1u << 0)
#define MRSRC_GET_WIDTH (1u << 1)
#define MRSRC_GET_HEIGHT (1u << 2)
#define MRSRC_AUDIO_RENDER (1u << 3)
#define MRSRC_CREATE (1u << 4)
#define MRSRC_DESTROY (1u << 5)
#define MRSRC_VIDEO_RENDER (1u << 6)
#define MRSRC_GET_LIGHT_ICON (1u << 7)

struct oracle_mrsrc_case {
	uint8_t preregistered; /* how many types are registered first */
	uint8_t duplicate;     /* the first one has the case's id */
	uint8_t loading;
	uint8_t has_type_data;
	uint8_t has_free;
	uint8_t _pad[3];
	uint32_t type;
	uint32_t flags;
	uint32_t callbacks;
	uint32_t version;
	uint32_t pre_version; /* the version of the preregistered duplicate */
	uint32_t _pad2;
	uint64_t size;
	char id[MRSRC_ID_MAX];
};

struct oracle_mrsrc_outcome {
	char trace[MRSRC_TRACE_MAX];
	uint64_t inputs;
	uint64_t filters;
	uint64_t transitions;
	uint64_t sources;
	uint64_t module_sources;
	uint32_t freed;
	uint32_t pushed_same; /* the pushed types match the other side's */
};

typedef void (*mrsrc_fn)(const struct obs_source_info *info, size_t size);

struct mrsrc_fixture {
	struct obs_core core;
	struct obs_module module;
	const struct oracle_mrsrc_case *c;
	char trace[MRSRC_TRACE_MAX];
	size_t trace_len;
	uint32_t freed;
};

static struct mrsrc_fixture *mrsrc_current;
obs_module_t *mrsrc_loading_module;

static void mrsrc_append(const char *text)
{
	struct mrsrc_fixture *f = mrsrc_current;
	if (!f)
		return;
	size_t n = strlen(text);
	if (f->trace_len + n + 1 > sizeof(f->trace))
		n = sizeof(f->trace) - f->trace_len - 1;
	memcpy(f->trace + f->trace_len, text, n);
	f->trace_len += n;
	f->trace[f->trace_len] = '\0';
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_register_source_blog(int level, const char *format, ...);
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_register_source_blog(int level, const char *format, ...)
{
	char line[512];
	int head = snprintf(line, sizeof(line), "L%d:", level);
	va_list args;
	va_start(args, format);
	if (head > 0 && (size_t)head < sizeof(line))
		vsnprintf(line + head, sizeof(line) - (size_t)head, format, args);
	va_end(args);
	mrsrc_append(line);
	mrsrc_append("\n");
}

static struct obs_source_info *mrsrc_get_source_info2(const char *unversioned_id, uint32_t ver)
{
	struct mrsrc_fixture *f = mrsrc_current;
	char line[96];
	snprintf(line, sizeof(line), "G:%s:%u\n", unversioned_id, ver);
	mrsrc_append(line);
	for (size_t i = 0; i < f->core.source_types.num; i++) {
		struct obs_source_info *info = &f->core.source_types.array[i];
		if (strcmp(info->unversioned_id, unversioned_id) == 0 && info->version == ver)
			return info;
	}
	return NULL;
}

static char *mrsrc_bstrdup(const char *str)
{
	mrsrc_append("D:");
	mrsrc_append(str);
	mrsrc_append("\n");
	return bstrdup(str);
}

static void mrsrc_free_type_data(void *type_data)
{
	struct mrsrc_fixture *f = mrsrc_current;
	f->freed++;
	mrsrc_append(type_data == (const void *)f->c ? "X\n" : "X?\n");
}

static const char *mrsrc_get_name(void *type_data)
{
	(void)type_data;
	return "never called";
}

static uint32_t mrsrc_get_size(void *data)
{
	(void)data;
	return 0;
}

static bool mrsrc_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio_output, uint32_t mixers,
			       size_t channels, size_t sample_rate)
{
	(void)data;
	(void)ts_out;
	(void)audio_output;
	(void)mixers;
	(void)channels;
	(void)sample_rate;
	return false;
}

static void *mrsrc_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return NULL;
}

static void mrsrc_destroy(void *data)
{
	(void)data;
}

static void mrsrc_video_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static const char *mrsrc_get_icon(void *type_data)
{
	(void)type_data;
	return NULL;
}

void oracle_obs_register_source_s(const struct obs_source_info *info, size_t size);

#define obs (&mrsrc_current->core)
#define loadingModule mrsrc_loading_module
#define get_source_info2 mrsrc_get_source_info2
#define blog oracle_module_register_source_blog
#define bstrdup mrsrc_bstrdup
#define obs_register_source_s oracle_obs_register_source_s
#include "module-register-source.inc"
#undef obs_register_source_s
#include "module-register-source-fields.inc"
#undef bstrdup
#undef blog
#undef get_source_info2
#undef loadingModule
#undef obs

/* The caller's structure: a pattern everywhere, then the case's fields. */
static void mrsrc_fill(struct obs_source_info *info, const struct oracle_mrsrc_case *c)
{
	memset(info, 0x5a, sizeof(*info) + MRSRC_INFO_SLACK);
	info->id = c->id;
	info->type = (enum obs_source_type)c->type;
	info->output_flags = c->flags;
	info->get_name = (c->callbacks & MRSRC_GET_NAME) ? mrsrc_get_name : NULL;
	info->get_width = (c->callbacks & MRSRC_GET_WIDTH) ? mrsrc_get_size : NULL;
	info->get_height = (c->callbacks & MRSRC_GET_HEIGHT) ? mrsrc_get_size : NULL;
	info->audio_render = (c->callbacks & MRSRC_AUDIO_RENDER) ? mrsrc_audio_render : NULL;
	info->create = (c->callbacks & MRSRC_CREATE) ? mrsrc_create : NULL;
	info->destroy = (c->callbacks & MRSRC_DESTROY) ? mrsrc_destroy : NULL;
	info->video_render = (c->callbacks & MRSRC_VIDEO_RENDER) ? mrsrc_video_render : NULL;
	info->get_light_icon = (c->callbacks & MRSRC_GET_LIGHT_ICON) ? mrsrc_get_icon : NULL;
	info->type_data = c->has_type_data ? (void *)(uintptr_t)c : NULL;
	info->free_type_data = c->has_free ? mrsrc_free_type_data : NULL;
	info->version = c->version;
	info->unversioned_id = "set by the caller";
}

static const char *const mrsrc_other_ids[] = {"other_a", "other_b", "other_c"};

static void mrsrc_trace_list(const char *tag, const struct obs_source_info *array, size_t num)
{
	for (size_t i = 0; i < num; i++) {
		mrsrc_append(tag);
		mrsrc_append(array[i].id ? array[i].id : "(null)");
		mrsrc_append("|");
		mrsrc_append(array[i].unversioned_id ? array[i].unversioned_id : "(null)");
		mrsrc_append("\n");
	}
}

/* Runs one side and leaves its lists for the comparison; the caller frees
 * them with mrsrc_clear(). */
static void mrsrc_run(mrsrc_fn fn, const struct oracle_mrsrc_case *c, struct mrsrc_fixture *f,
		      struct oracle_mrsrc_outcome *out)
{
	memset(f, 0, sizeof(*f));
	f->c = c;
	mrsrc_loading_module = c->loading ? &f->module : NULL;

	for (uint8_t i = 0; i < c->preregistered && i < 3; i++) {
		struct obs_source_info pre = {0};
		bool dup = i == 0 && c->duplicate;
		pre.unversioned_id = dup ? c->id : mrsrc_other_ids[i];
		pre.version = dup ? c->pre_version : 0;
		da_push_back(f->core.source_types, &pre);
	}
	size_t preregistered = f->core.source_types.num;
	mrsrc_current = f;

	struct obs_source_info *info = malloc(sizeof(*info) + MRSRC_INFO_SLACK);
	if (!info)
		abort();
	mrsrc_fill(info, c);
	fn(info, (size_t)c->size);
	free(info);

	for (size_t i = 0; i < f->module.sources.num; i++)
		mrsrc_append(f->module.sources.array[i] && strcmp(f->module.sources.array[i], c->id) == 0 ? "M=id\n"
													  : "M!=id\n");
	mrsrc_trace_list("I:", f->core.input_types.array, f->core.input_types.num);
	mrsrc_trace_list("F:", f->core.filter_types.array, f->core.filter_types.num);
	mrsrc_trace_list("T:", f->core.transition_types.array, f->core.transition_types.num);
	mrsrc_trace_list("S:", f->core.source_types.array + preregistered, f->core.source_types.num - preregistered);

	memset(out, 0, sizeof(*out));
	memcpy(out->trace, f->trace, sizeof(out->trace));
	out->inputs = f->core.input_types.num;
	out->filters = f->core.filter_types.num;
	out->transitions = f->core.transition_types.num;
	out->sources = f->core.source_types.num;
	out->module_sources = f->module.sources.num;
	out->freed = f->freed;
	mrsrc_current = NULL;
	mrsrc_loading_module = NULL;
}

static void mrsrc_clear(struct mrsrc_fixture *f)
{
	for (size_t i = 0; i < f->module.sources.num; i++)
		bfree(f->module.sources.array[i]);
	da_free(f->module.sources);
	/* Each pushed type is on obs->source_types, sharing its id with its
	 * own list; the preregistered ones own no id. */
	for (size_t i = 0; i < f->core.source_types.num; i++)
		bfree((void *)(uintptr_t)f->core.source_types.array[i].id);
	da_free(f->core.input_types);
	da_free(f->core.filter_types);
	da_free(f->core.transition_types);
	da_free(f->core.source_types);
}

/* Compares two lists of types in place: the ids (the first field) as
 * strings, every byte after them, padding included, as is. */
_Static_assert(offsetof(struct obs_source_info, id) == 0, "obs_source_info.id first");
static bool mrsrc_same_list(const struct obs_source_info *a, const struct obs_source_info *b, size_t num)
{
	const size_t rest = sizeof(struct obs_source_info) - sizeof(a->id);
	for (size_t i = 0; i < num; i++) {
		const char *x = a[i].id;
		const char *y = b[i].id;
		if ((x == NULL) != (y == NULL) || (x && strcmp(x, y) != 0))
			return false;
		if (memcmp((const char *)&a[i] + sizeof(a->id), (const char *)&b[i] + sizeof(b->id), rest) != 0)
			return false;
	}
	return true;
}

#define MRSRC_SAME(list)                                     \
	(a->core.list.num == b->core.list.num && \
	 mrsrc_same_list(a->core.list.array, b->core.list.array, a->core.list.num))

/* Fills `original` and `candidate` with each side's outcome; returns 0 when
 * they match, 1 when they differ, 0x100 for an invalid case. */
unsigned oracle_module_register_source_probe(mrsrc_fn candidate, const struct oracle_mrsrc_case *c,
					     struct oracle_mrsrc_outcome *original,
					     struct oracle_mrsrc_outcome *candidate_out);
unsigned oracle_module_register_source_probe(mrsrc_fn candidate, const struct oracle_mrsrc_case *c,
					     struct oracle_mrsrc_outcome *original,
					     struct oracle_mrsrc_outcome *candidate_out)
{
	if (!c || !candidate || !original || !candidate_out || !memchr(c->id, '\0', sizeof(c->id)) ||
	    c->size > sizeof(struct obs_source_info) + MRSRC_INFO_SLACK)
		return 0x100;

	struct mrsrc_fixture *a = calloc(1, sizeof(*a));
	struct mrsrc_fixture *b = calloc(1, sizeof(*b));
	if (!a || !b)
		abort();

	mrsrc_run(oracle_obs_register_source_s, c, a, original);
	mrsrc_run(candidate, c, b, candidate_out);

	bool same_types = MRSRC_SAME(input_types) && MRSRC_SAME(filter_types) && MRSRC_SAME(transition_types) &&
			  MRSRC_SAME(source_types);
	original->pushed_same = same_types;
	candidate_out->pushed_same = same_types;

	bool same =
		same_types && strcmp(original->trace, candidate_out->trace) == 0 &&
		original->inputs == candidate_out->inputs && original->filters == candidate_out->filters &&
		original->transitions == candidate_out->transitions && original->sources == candidate_out->sources &&
		original->module_sources == candidate_out->module_sources && original->freed == candidate_out->freed;

	mrsrc_clear(a);
	mrsrc_clear(b);
	free(a);
	free(b);
	return same ? 0 : 1;
}

#undef MRSRC_SAME

/* The size the C knows, for the Rust test's size range. */
size_t oracle_module_register_source_info_size(void);
size_t oracle_module_register_source_info_size(void)
{
	return sizeof(struct obs_source_info);
}
