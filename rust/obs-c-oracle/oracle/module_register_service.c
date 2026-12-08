/* Original obs_register_service_s() (#6335) and the real-header adapters of
 * obs-module-register-service-fields.c.h on one recording fixture. Under
 * cargo test these adapters are the only definitions of their real names, so
 * the Rust shim reaches this fixture.
 *
 * The fixture stands in for obs->service_types (a real core's darray),
 * loadingModule (a real struct obs_module), find_service() (the same walk
 * over the fixture's type list), blog() (formats into the trace), bstrdup()
 * (traced) and the caller's free_type_data (traced with its argument). Both
 * sides get the same caller structure: every byte not set by the case is a
 * nonzero pattern, so a copy past the whole fields shows in the pushed type.
 * obs_module_register_copy_*() and obs_module_type_rules_service_check() are
 * the real (Rust) functions on both sides.
 *
 * Excluded: a NULL info or NULL id, outside the C contract (find_service()
 * compares the id). The fixture is process-wide: the Rust test serializes
 * the probes. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MRS_ID_MAX 32
#define MRS_TRACE_MAX 2048
#define MRS_INFO_SLACK 64

/* Callback bits of a case: the four the rules read, then two the copy
 * carries but nothing reads. */
#define MRS_GET_NAME (1u << 0)
#define MRS_CREATE (1u << 1)
#define MRS_DESTROY (1u << 2)
#define MRS_GET_PROTOCOL (1u << 3)
#define MRS_UPDATE (1u << 4)
#define MRS_GET_URL (1u << 5)

struct oracle_mrs_case {
	uint8_t preregistered; /* how many types are registered first */
	uint8_t duplicate;     /* the first one has the case's id */
	uint8_t loading;
	uint8_t has_type_data;
	uint8_t has_free;
	uint8_t _pad[3];
	uint32_t callbacks;
	uint64_t size;
	char id[MRS_ID_MAX];
};

struct oracle_mrs_outcome {
	char trace[MRS_TRACE_MAX];
	uint64_t types;
	uint64_t module_services;
	uint32_t freed;
	uint32_t pushed_same; /* the pushed bytes match the other side's */
};

typedef void (*mrs_fn)(const struct obs_service_info *info, size_t size);

struct mrs_fixture {
	struct obs_core core;
	struct obs_module module;
	const struct oracle_mrs_case *c;
	char trace[MRS_TRACE_MAX];
	size_t trace_len;
	uint32_t freed;
};

static struct mrs_fixture *mrs_current;
obs_module_t *mrs_loading_module;

static void mrs_append(const char *text)
{
	struct mrs_fixture *f = mrs_current;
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
void oracle_module_register_service_blog(int level, const char *format, ...);
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_register_service_blog(int level, const char *format, ...)
{
	char line[512];
	int head = snprintf(line, sizeof(line), "L%d:", level);
	va_list args;
	va_start(args, format);
	if (head > 0 && (size_t)head < sizeof(line))
		vsnprintf(line + head, sizeof(line) - (size_t)head, format, args);
	va_end(args);
	mrs_append(line);
	mrs_append("\n");
}

static struct obs_service_info *mrs_find_service(const char *id)
{
	struct mrs_fixture *f = mrs_current;
	mrs_append("F\n");
	for (size_t i = 0; i < f->core.service_types.num; i++) {
		struct obs_service_info *info = f->core.service_types.array + i;
		if (strcmp(info->id, id) == 0)
			return info;
	}
	return NULL;
}

static char *mrs_bstrdup(const char *str)
{
	mrs_append("D\n");
	return bstrdup(str);
}

static void mrs_free_type_data(void *type_data)
{
	struct mrs_fixture *f = mrs_current;
	f->freed++;
	mrs_append(type_data == (const void *)f->c ? "X\n" : "X?\n");
}

static const char *mrs_get_name(void *type_data)
{
	(void)type_data;
	return "never called";
}

static void *mrs_create(obs_data_t *settings, obs_service_t *service)
{
	(void)settings;
	(void)service;
	return NULL;
}

static void mrs_destroy(void *data)
{
	(void)data;
}

static const char *mrs_get_protocol(void *data)
{
	(void)data;
	return "RTMP";
}

static void mrs_update(void *data, obs_data_t *settings)
{
	(void)data;
	(void)settings;
}

static const char *mrs_get_url(void *data)
{
	(void)data;
	return "rtmp://never.called";
}

void oracle_obs_register_service_s(const struct obs_service_info *info, size_t size);

#define obs (&mrs_current->core)
#define loadingModule mrs_loading_module
#define find_service mrs_find_service
#define blog oracle_module_register_service_blog
#define bstrdup mrs_bstrdup
#define obs_register_service_s oracle_obs_register_service_s
#include "module-register-service.inc"
#undef obs_register_service_s
#include "module-register-service-fields.inc"
#undef bstrdup
#undef blog
#undef find_service
#undef loadingModule
#undef obs

/* The caller's structure: a pattern everywhere, then the case's fields. */
static void mrs_fill(struct obs_service_info *info, const struct oracle_mrs_case *c)
{
	memset(info, 0x5a, sizeof(*info) + MRS_INFO_SLACK);
	info->id = c->id;
	info->get_name = (c->callbacks & MRS_GET_NAME) ? mrs_get_name : NULL;
	info->create = (c->callbacks & MRS_CREATE) ? mrs_create : NULL;
	info->destroy = (c->callbacks & MRS_DESTROY) ? mrs_destroy : NULL;
	info->get_protocol = (c->callbacks & MRS_GET_PROTOCOL) ? mrs_get_protocol : NULL;
	info->update = (c->callbacks & MRS_UPDATE) ? mrs_update : NULL;
	info->get_url = (c->callbacks & MRS_GET_URL) ? mrs_get_url : NULL;
	info->type_data = c->has_type_data ? (void *)(uintptr_t)c : NULL;
	info->free_type_data = c->has_free ? mrs_free_type_data : NULL;
}

static const char *const mrs_other_ids[] = {"other_a", "other_b", "other_c"};

/* Runs one side and leaves its type list for the comparison; the caller
 * frees it with mrs_clear(). */
static void mrs_run(mrs_fn fn, const struct oracle_mrs_case *c, struct mrs_fixture *f, struct oracle_mrs_outcome *out)
{
	memset(f, 0, sizeof(*f));
	f->c = c;
	mrs_current = f;
	mrs_loading_module = c->loading ? &f->module : NULL;

	for (uint8_t i = 0; i < c->preregistered && i < 3; i++) {
		struct obs_service_info pre = {0};
		pre.id = (i == 0 && c->duplicate) ? c->id : mrs_other_ids[i];
		da_push_back(f->core.service_types, &pre);
	}

	struct obs_service_info *info = malloc(sizeof(*info) + MRS_INFO_SLACK);
	if (!info)
		abort();
	mrs_fill(info, c);
	fn(info, (size_t)c->size);
	free(info);

	memset(out, 0, sizeof(*out));
	memcpy(out->trace, f->trace, sizeof(out->trace));
	out->types = f->core.service_types.num;
	out->module_services = f->module.services.num;
	out->freed = f->freed;
	for (size_t i = 0; i < f->module.services.num; i++) {
		mrs_current = f;
		mrs_append(f->module.services.array[i] && strcmp(f->module.services.array[i], c->id) == 0 ? "M=id\n"
													  : "M!=id\n");
	}
	memcpy(out->trace, f->trace, sizeof(out->trace));
	mrs_current = NULL;
	mrs_loading_module = NULL;
}

static void mrs_clear(struct mrs_fixture *f)
{
	for (size_t i = 0; i < f->module.services.num; i++)
		bfree(f->module.services.array[i]);
	da_free(f->module.services);
	da_free(f->core.service_types);
}

/* Fills `original` and `candidate` with each side's outcome; returns 0 when
 * they match, 1 when they differ, 0x100 for an invalid case. */
unsigned oracle_module_register_service_probe(mrs_fn candidate, const struct oracle_mrs_case *c,
					      struct oracle_mrs_outcome *original,
					      struct oracle_mrs_outcome *candidate_out);
unsigned oracle_module_register_service_probe(mrs_fn candidate, const struct oracle_mrs_case *c,
					      struct oracle_mrs_outcome *original,
					      struct oracle_mrs_outcome *candidate_out)
{
	if (!c || !candidate || !original || !candidate_out || !memchr(c->id, '\0', sizeof(c->id)) ||
	    c->size > sizeof(struct obs_service_info) + MRS_INFO_SLACK)
		return 0x100;

	struct mrs_fixture *a = calloc(1, sizeof(*a));
	struct mrs_fixture *b = calloc(1, sizeof(*b));
	if (!a || !b)
		abort();

	mrs_run(oracle_obs_register_service_s, c, a, original);
	mrs_run(candidate, c, b, candidate_out);

	bool same_types = a->core.service_types.num == b->core.service_types.num &&
			  (a->core.service_types.num == 0 ||
			   memcmp(a->core.service_types.array, b->core.service_types.array,
				  a->core.service_types.num * sizeof(struct obs_service_info)) == 0);
	original->pushed_same = same_types;
	candidate_out->pushed_same = same_types;

	bool same = same_types && strcmp(original->trace, candidate_out->trace) == 0 &&
		    original->types == candidate_out->types &&
		    original->module_services == candidate_out->module_services &&
		    original->freed == candidate_out->freed;

	mrs_clear(a);
	mrs_clear(b);
	free(a);
	free(b);
	return same ? 0 : 1;
}

/* The size the C knows, for the Rust test's size range. */
size_t oracle_module_register_service_info_size(void);
size_t oracle_module_register_service_info_size(void)
{
	return sizeof(struct obs_service_info);
}
