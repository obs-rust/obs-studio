/* Original obs_register_encoder_s() (#6331) and the real-header adapters of
 * obs-module-register-encoder-fields.c.h on one recording fixture. Under
 * cargo test these adapters are the only definitions of their real names, so
 * the Rust shim reaches this fixture.
 *
 * The fixture stands in for obs->encoder_types (a real core's darray),
 * loadingModule (a real struct obs_module), find_encoder() (the same walk
 * over the fixture's type list), blog() (formats into the trace), bstrdup()
 * (traced) and the caller's free_type_data (traced with its argument). Both
 * sides get the same caller structure: every byte not set by the case is a
 * nonzero pattern, so a copy past the whole fields shows in the pushed type.
 * obs_module_register_copy_*() and obs_module_type_rules_encoder_check() are
 * the real (Rust) functions on both sides.
 *
 * Excluded: a NULL info or NULL id, outside the C contract (find_encoder()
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

#define MRE_ID_MAX 32
#define MRE_TRACE_MAX 2048
#define MRE_INFO_SLACK 64

/* Callback bits of a case: the seven the rules read, then two the copy
 * carries but nothing reads. */
#define MRE_GET_NAME (1u << 0)
#define MRE_CREATE (1u << 1)
#define MRE_DESTROY (1u << 2)
#define MRE_ENCODE (1u << 3)
#define MRE_ENCODE_TEXTURE (1u << 4)
#define MRE_ENCODE_TEXTURE2 (1u << 5)
#define MRE_GET_FRAME_SIZE (1u << 6)
#define MRE_UPDATE (1u << 7)
#define MRE_REQUEST_KEYFRAME (1u << 8)

struct oracle_mre_case {
	uint8_t preregistered; /* how many types are registered first */
	uint8_t duplicate;     /* the first one has the case's id */
	uint8_t loading;
	uint8_t has_type_data;
	uint8_t has_free;
	uint8_t _pad[3];
	uint32_t type;
	uint32_t caps;
	uint32_t callbacks;
	uint32_t _pad2;
	uint64_t size;
	char id[MRE_ID_MAX];
};

struct oracle_mre_outcome {
	char trace[MRE_TRACE_MAX];
	uint64_t types;
	uint64_t module_encoders;
	uint32_t freed;
	uint32_t pushed_same; /* the pushed bytes match the other side's */
};

typedef void (*mre_fn)(const struct obs_encoder_info *info, size_t size);

struct mre_fixture {
	struct obs_core core;
	struct obs_module module;
	const struct oracle_mre_case *c;
	char trace[MRE_TRACE_MAX];
	size_t trace_len;
	uint32_t freed;
};

static struct mre_fixture *mre_current;
obs_module_t *mre_loading_module;

static void mre_append(const char *text)
{
	struct mre_fixture *f = mre_current;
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
void oracle_module_register_encoder_blog(int level, const char *format, ...);
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_register_encoder_blog(int level, const char *format, ...)
{
	char line[512];
	int head = snprintf(line, sizeof(line), "L%d:", level);
	va_list args;
	va_start(args, format);
	if (head > 0 && (size_t)head < sizeof(line))
		vsnprintf(line + head, sizeof(line) - (size_t)head, format, args);
	va_end(args);
	mre_append(line);
	mre_append("\n");
}

static struct obs_encoder_info *mre_find_encoder(const char *id)
{
	struct mre_fixture *f = mre_current;
	mre_append("F\n");
	for (size_t i = 0; i < f->core.encoder_types.num; i++) {
		struct obs_encoder_info *info = f->core.encoder_types.array + i;
		if (strcmp(info->id, id) == 0)
			return info;
	}
	return NULL;
}

static char *mre_bstrdup(const char *str)
{
	mre_append("D\n");
	return bstrdup(str);
}

static void mre_free_type_data(void *type_data)
{
	struct mre_fixture *f = mre_current;
	f->freed++;
	mre_append(type_data == (const void *)f->c ? "X\n" : "X?\n");
}

static const char *mre_get_name(void *type_data)
{
	(void)type_data;
	return "never called";
}

static void *mre_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return NULL;
}

static void mre_destroy(void *data)
{
	(void)data;
}

static bool mre_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)frame;
	(void)packet;
	(void)received;
	return false;
}

static size_t mre_get_frame_size(void *data)
{
	(void)data;
	return 0;
}

static bool mre_update(void *data, obs_data_t *settings)
{
	(void)data;
	(void)settings;
	return false;
}

static bool mre_encode_texture(void *data, uint32_t handle, int64_t pts, uint64_t lock_key, uint64_t *next_key,
			       struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)handle;
	(void)pts;
	(void)lock_key;
	(void)next_key;
	(void)packet;
	(void)received;
	return false;
}

static bool mre_encode_texture2(void *data, struct encoder_texture *texture, int64_t pts, uint64_t lock_key,
				uint64_t *next_key, struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)texture;
	(void)pts;
	(void)lock_key;
	(void)next_key;
	(void)packet;
	(void)received;
	return false;
}

static void mre_request_keyframe(void *data)
{
	(void)data;
}

void oracle_obs_register_encoder_s(const struct obs_encoder_info *info, size_t size);

#define obs (&mre_current->core)
#define loadingModule mre_loading_module
#define find_encoder mre_find_encoder
#define blog oracle_module_register_encoder_blog
#define bstrdup mre_bstrdup
#define obs_register_encoder_s oracle_obs_register_encoder_s
#include "module-register-encoder.inc"
#undef obs_register_encoder_s
#include "module-register-encoder-fields.inc"
#undef bstrdup
#undef blog
#undef find_encoder
#undef loadingModule
#undef obs

/* The caller's structure: a pattern everywhere, then the case's fields. */
static void mre_fill(struct obs_encoder_info *info, const struct oracle_mre_case *c)
{
	memset(info, 0x5a, sizeof(*info) + MRE_INFO_SLACK);
	info->id = c->id;
	info->type = (enum obs_encoder_type)c->type;
	info->caps = c->caps;
	info->get_name = (c->callbacks & MRE_GET_NAME) ? mre_get_name : NULL;
	info->create = (c->callbacks & MRE_CREATE) ? mre_create : NULL;
	info->destroy = (c->callbacks & MRE_DESTROY) ? mre_destroy : NULL;
	info->encode = (c->callbacks & MRE_ENCODE) ? mre_encode : NULL;
	info->encode_texture = (c->callbacks & MRE_ENCODE_TEXTURE) ? mre_encode_texture : NULL;
	info->encode_texture2 = (c->callbacks & MRE_ENCODE_TEXTURE2) ? mre_encode_texture2 : NULL;
	info->get_frame_size = (c->callbacks & MRE_GET_FRAME_SIZE) ? mre_get_frame_size : NULL;
	info->update = (c->callbacks & MRE_UPDATE) ? mre_update : NULL;
	info->request_keyframe = (c->callbacks & MRE_REQUEST_KEYFRAME) ? mre_request_keyframe : NULL;
	info->type_data = c->has_type_data ? (void *)(uintptr_t)c : NULL;
	info->free_type_data = c->has_free ? mre_free_type_data : NULL;
}

static const char *const mre_other_ids[] = {"other_a", "other_b", "other_c"};

/* Runs one side and leaves its type list for the comparison; the caller
 * frees it with mre_clear(). */
static void mre_run(mre_fn fn, const struct oracle_mre_case *c, struct mre_fixture *f,
		    struct oracle_mre_outcome *out)
{
	memset(f, 0, sizeof(*f));
	f->c = c;
	mre_current = f;
	mre_loading_module = c->loading ? &f->module : NULL;

	for (uint8_t i = 0; i < c->preregistered && i < 3; i++) {
		struct obs_encoder_info pre = {0};
		pre.id = (i == 0 && c->duplicate) ? c->id : mre_other_ids[i];
		da_push_back(f->core.encoder_types, &pre);
	}

	struct obs_encoder_info *info = malloc(sizeof(*info) + MRE_INFO_SLACK);
	if (!info)
		abort();
	mre_fill(info, c);
	fn(info, (size_t)c->size);
	free(info);

	memset(out, 0, sizeof(*out));
	memcpy(out->trace, f->trace, sizeof(out->trace));
	out->types = f->core.encoder_types.num;
	out->module_encoders = f->module.encoders.num;
	out->freed = f->freed;
	for (size_t i = 0; i < f->module.encoders.num; i++) {
		mre_current = f;
		mre_append(f->module.encoders.array[i] && strcmp(f->module.encoders.array[i], c->id) == 0 ? "M=id\n"
													   : "M!=id\n");
	}
	memcpy(out->trace, f->trace, sizeof(out->trace));
	mre_current = NULL;
	mre_loading_module = NULL;
}

static void mre_clear(struct mre_fixture *f)
{
	for (size_t i = 0; i < f->module.encoders.num; i++)
		bfree(f->module.encoders.array[i]);
	da_free(f->module.encoders);
	da_free(f->core.encoder_types);
}

/* Fills `original` and `candidate` with each side's outcome; returns 0 when
 * they match, 1 when they differ, 0x100 for an invalid case. */
unsigned oracle_module_register_encoder_probe(mre_fn candidate, const struct oracle_mre_case *c,
					      struct oracle_mre_outcome *original,
					      struct oracle_mre_outcome *candidate_out);
unsigned oracle_module_register_encoder_probe(mre_fn candidate, const struct oracle_mre_case *c,
					      struct oracle_mre_outcome *original,
					      struct oracle_mre_outcome *candidate_out)
{
	if (!c || !candidate || !original || !candidate_out || !memchr(c->id, '\0', sizeof(c->id)) ||
	    c->size > sizeof(struct obs_encoder_info) + MRE_INFO_SLACK)
		return 0x100;

	struct mre_fixture *a = calloc(1, sizeof(*a));
	struct mre_fixture *b = calloc(1, sizeof(*b));
	if (!a || !b)
		abort();

	mre_run(oracle_obs_register_encoder_s, c, a, original);
	mre_run(candidate, c, b, candidate_out);

	bool same_types = a->core.encoder_types.num == b->core.encoder_types.num &&
			  (a->core.encoder_types.num == 0 ||
			   memcmp(a->core.encoder_types.array, b->core.encoder_types.array,
				  a->core.encoder_types.num * sizeof(struct obs_encoder_info)) == 0);
	original->pushed_same = same_types;
	candidate_out->pushed_same = same_types;

	bool same = same_types && strcmp(original->trace, candidate_out->trace) == 0 &&
		    original->types == candidate_out->types &&
		    original->module_encoders == candidate_out->module_encoders &&
		    original->freed == candidate_out->freed;

	mre_clear(a);
	mre_clear(b);
	free(a);
	free(b);
	return same ? 0 : 1;
}

/* The size the C knows, for the Rust test's size range. */
size_t oracle_module_register_encoder_info_size(void);
size_t oracle_module_register_encoder_info_size(void)
{
	return sizeof(struct obs_encoder_info);
}
