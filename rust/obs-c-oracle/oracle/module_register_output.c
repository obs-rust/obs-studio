/* Original obs_register_output_s() (#6339) and the real-header adapters of
 * obs-module-register-output-fields.c.h on one recording fixture. Under
 * cargo test these adapters are the only definitions of their real names, so
 * the Rust shim reaches this fixture.
 *
 * The fixture stands in for obs->output_types and obs->data.protocols (a real
 * core's darrays), loadingModule (a real struct obs_module), find_output()
 * (the same walk over the fixture's type list), blog() (formats into the
 * trace), bstrdup() (traced with its string), the protocol list match (traced
 * with its protocol, then the real one) and the caller's free_type_data
 * (traced with its argument). Both sides get the same caller structure:
 * every byte not set by the case is a nonzero pattern, so a copy past the
 * whole fields shows in the pushed type. obs_module_register_copy_*(),
 * obs_module_type_rules_output_check(), obs_module_type_rules_protocol_listed()
 * and strlist_split() are the real (Rust) functions on both sides.
 *
 * Excluded: a NULL info or NULL id, outside the C contract (find_output()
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

#define MRO_ID_MAX 32
#define MRO_PROTOCOLS_MAX 64
#define MRO_TRACE_MAX 4096
#define MRO_INFO_SLACK 64

/* Callback bits of a case: the nine callbacks the rules read, the protocols
 * pointer, then two callbacks the copy carries but nothing reads. */
#define MRO_GET_NAME (1u << 0)
#define MRO_CREATE (1u << 1)
#define MRO_DESTROY (1u << 2)
#define MRO_START (1u << 3)
#define MRO_STOP (1u << 4)
#define MRO_PROTOCOLS (1u << 5)
#define MRO_ENCODED_PACKET (1u << 6)
#define MRO_RAW_VIDEO (1u << 7)
#define MRO_RAW_AUDIO (1u << 8)
#define MRO_RAW_AUDIO2 (1u << 9)
#define MRO_UPDATE (1u << 10)
#define MRO_GET_CONGESTION (1u << 11)
#define MRO_RAW_AUDIO_MONITORING (1u << 12)

struct oracle_mro_case {
	uint8_t preregistered; /* how many types are registered first */
	uint8_t duplicate;     /* the first one has the case's id */
	uint8_t loading;
	uint8_t has_type_data;
	uint8_t has_free;
	uint8_t preprotocols; /* how many protocols are registered first */
	uint8_t _pad[2];
	uint32_t flags;
	uint32_t callbacks;
	uint64_t size;
	char id[MRO_ID_MAX];
	char protocols[MRO_PROTOCOLS_MAX];
};

struct oracle_mro_outcome {
	char trace[MRO_TRACE_MAX];
	uint64_t types;
	uint64_t module_outputs;
	uint64_t protocols;
	uint32_t freed;
	uint32_t pushed_same; /* the pushed bytes match the other side's */
};

typedef void (*mro_fn)(const struct obs_output_info *info, size_t size);

struct mro_fixture {
	struct obs_core core;
	struct obs_module module;
	const struct oracle_mro_case *c;
	char trace[MRO_TRACE_MAX];
	size_t trace_len;
	uint32_t freed;
};

static struct mro_fixture *mro_current;
obs_module_t *mro_loading_module;

static void mro_append(const char *text)
{
	struct mro_fixture *f = mro_current;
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
void oracle_module_register_output_blog(int level, const char *format, ...);
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_register_output_blog(int level, const char *format, ...)
{
	char line[512];
	int head = snprintf(line, sizeof(line), "L%d:", level);
	va_list args;
	va_start(args, format);
	if (head > 0 && (size_t)head < sizeof(line))
		vsnprintf(line + head, sizeof(line) - (size_t)head, format, args);
	va_end(args);
	mro_append(line);
	mro_append("\n");
}

static const struct obs_output_info *mro_find_output(const char *id)
{
	struct mro_fixture *f = mro_current;
	mro_append("F\n");
	for (size_t i = 0; i < f->core.output_types.num; i++) {
		struct obs_output_info *info = f->core.output_types.array + i;
		if (strcmp(info->id, id) == 0)
			return info;
	}
	return NULL;
}

static char *mro_bstrdup(const char *str)
{
	mro_append("D:");
	mro_append(str);
	mro_append("\n");
	return bstrdup(str);
}

static bool mro_protocol_listed(const char *protocol, char *const *protocols, size_t num)
{
	mro_append("Q:");
	mro_append(protocol);
	mro_append("\n");
	return obs_module_type_rules_protocol_listed(protocol, protocols, num);
}

static void mro_free_type_data(void *type_data)
{
	struct mro_fixture *f = mro_current;
	f->freed++;
	mro_append(type_data == (const void *)f->c ? "X\n" : "X?\n");
}

static const char *mro_get_name(void *type_data)
{
	(void)type_data;
	return "never called";
}

static void *mro_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	(void)output;
	return NULL;
}

static void mro_destroy(void *data)
{
	(void)data;
}

static bool mro_start(void *data)
{
	(void)data;
	return false;
}

static void mro_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void mro_raw_video(void *data, struct video_data *frame)
{
	(void)data;
	(void)frame;
}

static void mro_raw_audio(void *data, struct audio_data *frames)
{
	(void)data;
	(void)frames;
}

static void mro_encoded_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static void mro_update(void *data, obs_data_t *settings)
{
	(void)data;
	(void)settings;
}

static float mro_get_congestion(void *data)
{
	(void)data;
	return 0.0f;
}

static void mro_raw_audio2(void *data, size_t idx, struct audio_data *frames)
{
	(void)data;
	(void)idx;
	(void)frames;
}
static void mro_raw_audio_monitoring(void *data, struct audio_data *frames)
{
	(void)data;
	(void)frames;
}

void oracle_obs_register_output_s(const struct obs_output_info *info, size_t size);

#define obs (&mro_current->core)
#define loadingModule mro_loading_module
#define find_output mro_find_output
#define blog oracle_module_register_output_blog
#define bstrdup mro_bstrdup
#define obs_module_type_rules_protocol_listed mro_protocol_listed
#define obs_register_output_s oracle_obs_register_output_s
#include "module-register-output.inc"
#undef obs_register_output_s
#include "module-register-output-fields.inc"
#undef obs_module_type_rules_protocol_listed
#undef bstrdup
#undef blog
#undef find_output
#undef loadingModule
#undef obs

/* The caller's structure: a pattern everywhere, then the case's fields. */
static void mro_fill(struct obs_output_info *info, const struct oracle_mro_case *c)
{
	memset(info, 0x5a, sizeof(*info) + MRO_INFO_SLACK);
	info->id = c->id;
	info->flags = c->flags;
	info->get_name = (c->callbacks & MRO_GET_NAME) ? mro_get_name : NULL;
	info->create = (c->callbacks & MRO_CREATE) ? mro_create : NULL;
	info->destroy = (c->callbacks & MRO_DESTROY) ? mro_destroy : NULL;
	info->start = (c->callbacks & MRO_START) ? mro_start : NULL;
	info->stop = (c->callbacks & MRO_STOP) ? mro_stop : NULL;
	info->protocols = (c->callbacks & MRO_PROTOCOLS) ? c->protocols : NULL;
	info->encoded_packet = (c->callbacks & MRO_ENCODED_PACKET) ? mro_encoded_packet : NULL;
	info->raw_video = (c->callbacks & MRO_RAW_VIDEO) ? mro_raw_video : NULL;
	info->raw_audio = (c->callbacks & MRO_RAW_AUDIO) ? mro_raw_audio : NULL;
	info->raw_audio2 = (c->callbacks & MRO_RAW_AUDIO2) ? mro_raw_audio2 : NULL;
	info->raw_audio_monitoring = (c->callbacks & MRO_RAW_AUDIO_MONITORING) ? mro_raw_audio_monitoring : NULL;
	info->update = (c->callbacks & MRO_UPDATE) ? mro_update : NULL;
	info->get_congestion = (c->callbacks & MRO_GET_CONGESTION) ? mro_get_congestion : NULL;
	info->type_data = c->has_type_data ? (void *)(uintptr_t)c : NULL;
	info->free_type_data = c->has_free ? mro_free_type_data : NULL;
}

static const char *const mro_other_ids[] = {"other_a", "other_b", "other_c"};
static const char *const mro_known_protocols[] = {"RTMP", "SRT", "WHIP"};

/* Runs one side and leaves its lists for the comparison; the caller frees
 * them with mro_clear(). */
static void mro_run(mro_fn fn, const struct oracle_mro_case *c, struct mro_fixture *f, struct oracle_mro_outcome *out)
{
	memset(f, 0, sizeof(*f));
	f->c = c;
	mro_loading_module = c->loading ? &f->module : NULL;

	for (uint8_t i = 0; i < c->preregistered && i < 3; i++) {
		struct obs_output_info pre = {0};
		pre.id = (i == 0 && c->duplicate) ? c->id : mro_other_ids[i];
		da_push_back(f->core.output_types, &pre);
	}
	for (uint8_t i = 0; i < c->preprotocols && i < 3; i++) {
		char *protocol = bstrdup(mro_known_protocols[i]);
		da_push_back(f->core.data.protocols, &protocol);
	}
	mro_current = f;

	struct obs_output_info *info = malloc(sizeof(*info) + MRO_INFO_SLACK);
	if (!info)
		abort();
	mro_fill(info, c);
	fn(info, (size_t)c->size);
	free(info);

	for (size_t i = 0; i < f->module.outputs.num; i++)
		mro_append(f->module.outputs.array[i] && strcmp(f->module.outputs.array[i], c->id) == 0 ? "M=id\n"
													: "M!=id\n");
	for (size_t i = 0; i < f->core.data.protocols.num; i++) {
		mro_append("P=");
		mro_append(f->core.data.protocols.array[i]);
		mro_append("\n");
	}

	memset(out, 0, sizeof(*out));
	memcpy(out->trace, f->trace, sizeof(out->trace));
	out->types = f->core.output_types.num;
	out->module_outputs = f->module.outputs.num;
	out->protocols = f->core.data.protocols.num;
	out->freed = f->freed;
	mro_current = NULL;
	mro_loading_module = NULL;
}

static void mro_clear(struct mro_fixture *f)
{
	for (size_t i = 0; i < f->module.outputs.num; i++)
		bfree(f->module.outputs.array[i]);
	da_free(f->module.outputs);
	for (size_t i = 0; i < f->core.data.protocols.num; i++)
		bfree(f->core.data.protocols.array[i]);
	da_free(f->core.data.protocols);
	da_free(f->core.output_types);
}

/* Fills `original` and `candidate` with each side's outcome; returns 0 when
 * they match, 1 when they differ, 0x100 for an invalid case. */
unsigned oracle_module_register_output_probe(mro_fn candidate, const struct oracle_mro_case *c,
					     struct oracle_mro_outcome *original,
					     struct oracle_mro_outcome *candidate_out);
unsigned oracle_module_register_output_probe(mro_fn candidate, const struct oracle_mro_case *c,
					     struct oracle_mro_outcome *original,
					     struct oracle_mro_outcome *candidate_out)
{
	if (!c || !candidate || !original || !candidate_out || !memchr(c->id, '\0', sizeof(c->id)) ||
	    !memchr(c->protocols, '\0', sizeof(c->protocols)) ||
	    c->size > sizeof(struct obs_output_info) + MRO_INFO_SLACK)
		return 0x100;

	struct mro_fixture *a = calloc(1, sizeof(*a));
	struct mro_fixture *b = calloc(1, sizeof(*b));
	if (!a || !b)
		abort();

	mro_run(oracle_obs_register_output_s, c, a, original);
	mro_run(candidate, c, b, candidate_out);

	bool same_types = a->core.output_types.num == b->core.output_types.num &&
			  (a->core.output_types.num == 0 ||
			   memcmp(a->core.output_types.array, b->core.output_types.array,
				  a->core.output_types.num * sizeof(struct obs_output_info)) == 0);
	original->pushed_same = same_types;
	candidate_out->pushed_same = same_types;

	bool same = same_types && strcmp(original->trace, candidate_out->trace) == 0 &&
		    original->types == candidate_out->types &&
		    original->module_outputs == candidate_out->module_outputs &&
		    original->protocols == candidate_out->protocols && original->freed == candidate_out->freed;

	mro_clear(a);
	mro_clear(b);
	free(a);
	free(b);
	return same ? 0 : 1;
}

/* The size the C knows, for the Rust test's size range. */
size_t oracle_module_register_output_info_size(void);
size_t oracle_module_register_output_info_size(void)
{
	return sizeof(struct obs_output_info);
}
