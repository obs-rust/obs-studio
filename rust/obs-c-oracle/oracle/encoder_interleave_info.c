/* Original obs_encoder_interleave_info() and the real-header adapters of
 * obs-encoder-interleave-info-fields.c.h on two recording fixture encoders.
 * Under cargo test these adapters are the only definitions of their real
 * names, so the Rust shim reaches this fixture. Every read of a fixture
 * encoder is recorded, in the original's initializer order (timebase_num,
 * timebase_den, framesize, group), so a read out of order, a second read or
 * a read of the other encoder shows. The probe runs the original and a
 * candidate on the same case and reports any difference in the result, the
 * trace or the encoders left behind, instead of aborting, so mutants are
 * observable.
 *
 * The interleave parity fixture (rust/obs-output/tests/output/
 * interleave_parity.rs) has encoders of its own that the same shim reaches:
 * it installs per-thread handlers, and the adapters forward every encoder
 * that is not one of these two to them. One definition of each name serves
 * both (the scene_enum_items.c shape). */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include "encoder_audio_format.h"
#include "encoder_timebase.h"

#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define EI_TRACE 16
#define EI_SECOND 0x01
/* The reads the candidate must make, in the original's initializer order: the
 * owner of the timebase for each of its two parts (T), the owner of the audio
 * format (F) and the group's adapter (G). The original reads the fields directly,
 * so its own trace is empty. */
#define EI_EXPECTED_READS "TTFG"

typedef struct obs_encoder_interleave_info (*ei_query_fn)(const struct obs_encoder *encoder);
typedef uint32_t (*ei_foreign_u32_fn)(const struct obs_encoder *encoder);
typedef size_t (*ei_foreign_size_fn)(const struct obs_encoder *encoder);
typedef struct obs_encoder_group *(*ei_foreign_group_fn)(const struct obs_encoder *encoder);

static _Thread_local struct obs_encoder ei_encoders[2];
static _Thread_local struct obs_encoder_group ei_groups[2];
static _Thread_local unsigned ei_selected;
static _Thread_local char ei_trace[EI_TRACE];
static _Thread_local size_t ei_trace_len;
static _Thread_local ei_foreign_u32_fn ei_foreign_num;
static _Thread_local ei_foreign_u32_fn ei_foreign_den;
static _Thread_local ei_foreign_size_fn ei_foreign_framesize;
static _Thread_local ei_foreign_group_fn ei_foreign_group;

/* Record one read of a fixture encoder; the trace stays bounded and
 * NUL-terminated. */
static void ei_event(char code)
{
	if (ei_trace_len + 1 < EI_TRACE) {
		ei_trace[ei_trace_len] = code;
		ei_trace_len++;
		ei_trace[ei_trace_len] = '\0';
	}
}

/* The struct shares the function's name, so only the defined function is
 * renamed: a function-like macro expands where the name is followed by its
 * parameter list, and `struct obs_encoder_interleave_info` in the body keeps
 * the real tag. */
struct obs_encoder_interleave_info oracle_obs_encoder_interleave_info(const obs_encoder_t *encoder);
#define obs_encoder_interleave_info(...) oracle_obs_encoder_interleave_info(__VA_ARGS__)
#include "libobs/obs-encoder-interleave-info.c.h"
#undef obs_encoder_interleave_info

/* The real-header adapters, renamed while the fields file is compiled so the
 * wrappers below can record and forward. */
#define obs_encoder_interleave_info_group ei_adapter_group
#include "encoder_interleave_info_fields.inc"
#undef obs_encoder_interleave_info_group

struct ei_case {
	struct obs_encoder_interleave_info first;
	struct obs_encoder_interleave_info second;
	uint8_t flags;
};

struct ei_result {
	struct obs_encoder_interleave_info info;
	char trace[EI_TRACE];
	bool untouched;
};

struct ei_layout {
	size_t framesize_offset;
	size_t framesize_size;
	size_t timebase_num_offset;
	size_t timebase_num_size;
	size_t timebase_den_offset;
	size_t timebase_den_size;
	size_t encoder_group_offset;
	size_t encoder_group_size;
};

static bool ei_own(const struct obs_encoder *encoder)
{
	return encoder == &ei_encoders[0] || encoder == &ei_encoders[1];
}

/* The lookup of the audio format: recorded for an encoder of this fixture, whose
 * real fields are then read; for a foreign one, its frame size alone. */
static bool ei_audio_format(obs_encoder_t *encoder, struct obs_encoder_audio_format *format)
{
	static _Thread_local size_t framesize;
	if (ei_own(encoder)) {
		ei_event('F');
		return false;
	}
	if (!ei_foreign_framesize)
		return false;
	framesize = ei_foreign_framesize(encoder);
	format->framesize = &framesize;
	return true;
}

/* The same for the timebase, which the shim looks up for each of its two parts. */
static bool ei_timebase(obs_encoder_t *encoder, struct obs_encoder_timebase *timebase)
{
	static _Thread_local uint32_t num, den;
	if (ei_own(encoder)) {
		ei_event('T');
		return false;
	}
	if (!ei_foreign_num || !ei_foreign_den)
		return false;
	num = ei_foreign_num(encoder);
	den = ei_foreign_den(encoder);
	timebase->timebase_num = &num;
	timebase->timebase_den = &den;
	return true;
}

/* Arm both fixture encoders: the four fields from the case, unrelated state
 * set, so a read through the wrong member or a write shows; the trace
 * cleared and the queried encoder selected. */
static void ei_reset(const struct ei_case *c)
{
	memset(ei_encoders, 0, sizeof(ei_encoders));
	ei_encoders[0].samplerate = 48000u;
	ei_encoders[0].framesize_bytes = c->first.framesize ^ (size_t)1;
	ei_encoders[0].timebase_num = c->first.timebase_num;
	ei_encoders[0].timebase_den = c->first.timebase_den;
	ei_encoders[0].framesize = c->first.framesize;
	ei_encoders[0].encoder_group = c->first.group;
	ei_encoders[1].samplerate = 44100u;
	ei_encoders[1].framesize_bytes = c->second.framesize ^ (size_t)1;
	ei_encoders[1].timebase_num = c->second.timebase_num;
	ei_encoders[1].timebase_den = c->second.timebase_den;
	ei_encoders[1].framesize = c->second.framesize;
	ei_encoders[1].encoder_group = c->second.group;
	ei_selected = (c->flags & EI_SECOND) ? 1 : 0;
	ei_trace_len = 0;
	ei_trace[0] = '\0';
	oracle_encoder_audio_format_set_hook(ei_audio_format);
	oracle_encoder_timebase_set_hook(ei_timebase);
}

static void ei_run(ei_query_fn query, const struct ei_case *c, struct ei_result *out)
{
	unsigned char before[sizeof(ei_encoders)];
	ei_reset(c);
	memcpy(before, ei_encoders, sizeof(ei_encoders));
	out->info = query(&ei_encoders[ei_selected]);
	out->untouched = memcmp(before, ei_encoders, sizeof(ei_encoders)) == 0;
	memcpy(out->trace, ei_trace, sizeof(out->trace));
	ei_selected = 0;
}

/* 0: match. 1: the returned structs differ, 2: the candidate's reads are not
 * the four adapters once each in order ("TTFG"), 4: a fixture encoder
 * changed, 0x100: bad arguments. */
unsigned oracle_encoder_interleave_info_probe(ei_query_fn query, const struct ei_case *c);
unsigned oracle_encoder_interleave_info_probe(ei_query_fn query, const struct ei_case *c)
{
	static _Thread_local struct ei_result original;
	static _Thread_local struct ei_result actual;
	unsigned diff = 0;
	if (!query || !c)
		return 0x100u;
	ei_run(oracle_obs_encoder_interleave_info, c, &original);
	ei_run(query, c, &actual);
	if (original.info.timebase_num != actual.info.timebase_num ||
	    original.info.timebase_den != actual.info.timebase_den ||
	    original.info.framesize != actual.info.framesize || original.info.group != actual.info.group)
		diff |= 1u;
	if (strcmp(actual.trace, EI_EXPECTED_READS) != 0)
		diff |= 2u;
	if (!original.untouched || !actual.untouched)
		diff |= 4u;
	return diff;
}

/* The original's result, and whether the encoders came back unchanged. */
struct obs_encoder_interleave_info oracle_encoder_interleave_info_original(const struct ei_case *c, bool *untouched);
struct obs_encoder_interleave_info oracle_encoder_interleave_info_original(const struct ei_case *c, bool *untouched)
{
	static _Thread_local struct ei_result result;
	ei_run(oracle_obs_encoder_interleave_info, c, &result);
	if (untouched)
		*untouched = result.untouched;
	return result.info;
}

/* Where the real struct obs_encoder puts the four fields and how wide each
 * is. */
void oracle_encoder_interleave_info_layout(struct ei_layout *out);
void oracle_encoder_interleave_info_layout(struct ei_layout *out)
{
	out->framesize_offset = offsetof(struct obs_encoder, framesize);
	out->framesize_size = sizeof(((struct obs_encoder *)0)->framesize);
	out->timebase_num_offset = offsetof(struct obs_encoder, timebase_num);
	out->timebase_num_size = sizeof(((struct obs_encoder *)0)->timebase_num);
	out->timebase_den_offset = offsetof(struct obs_encoder, timebase_den);
	out->timebase_den_size = sizeof(((struct obs_encoder *)0)->timebase_den);
	out->encoder_group_offset = offsetof(struct obs_encoder, encoder_group);
	out->encoder_group_size = sizeof(((struct obs_encoder *)0)->encoder_group);
}

/* The real-named adapters the Rust shim calls: an encoder of this fixture is
 * recorded and read through the real header's adapter; any other encoder on
 * this thread goes to the handlers the interleave parity fixture installs. */
void oracle_encoder_interleave_info_foreign(ei_foreign_u32_fn timebase_num, ei_foreign_u32_fn timebase_den,
					    ei_foreign_size_fn framesize, ei_foreign_group_fn group);
void oracle_encoder_interleave_info_foreign(ei_foreign_u32_fn timebase_num, ei_foreign_u32_fn timebase_den,
					    ei_foreign_size_fn framesize, ei_foreign_group_fn group)
{
	ei_foreign_num = timebase_num;
	ei_foreign_den = timebase_den;
	ei_foreign_framesize = framesize;
	oracle_encoder_audio_format_set_hook(ei_audio_format);
	oracle_encoder_timebase_set_hook(ei_timebase);
	ei_foreign_group = group;
}

uint32_t oracle_encoder_interleave_info_timebase_num(struct obs_encoder *encoder);
uint32_t oracle_encoder_interleave_info_timebase_num(struct obs_encoder *encoder)
{
	return *obs_encoder_timebase_of(encoder).timebase_num;
}

uint32_t oracle_encoder_interleave_info_timebase_den(struct obs_encoder *encoder);
uint32_t oracle_encoder_interleave_info_timebase_den(struct obs_encoder *encoder)
{
	return *obs_encoder_timebase_of(encoder).timebase_den;
}

/* The frame size as the Rust shim reads it, for the mutants. */
size_t oracle_encoder_interleave_info_framesize(struct obs_encoder *encoder);
size_t oracle_encoder_interleave_info_framesize(struct obs_encoder *encoder)
{
	return *obs_encoder_audio_format_of(encoder).framesize;
}

struct obs_encoder_group *obs_encoder_interleave_info_group(const struct obs_encoder *encoder);
struct obs_encoder_group *obs_encoder_interleave_info_group(const struct obs_encoder *encoder)
{
	if (!ei_own(encoder) && ei_foreign_group)
		return ei_foreign_group(encoder);
	if (ei_own(encoder))
		ei_event('G');
	return ei_adapter_group(encoder);
}

/* The adapters against the real fields: each reads its own field of the
 * queried encoder, records its letter, and changes nothing. */
bool oracle_encoder_interleave_info_adapters(void);
bool oracle_encoder_interleave_info_adapters(void)
{
	const struct ei_case c = {
		{0x12345678u, 0x9abcdef0u, (size_t)0x0f0f0f0f, &ei_groups[0]},
		{0xdeadbeefu, 0xfeedfaceu, (size_t)0xf0f0f0f0, &ei_groups[1]},
		EI_SECOND,
	};
	unsigned char before[sizeof(ei_encoders)];
	const struct obs_encoder *encoder;
	bool ok;
	ei_reset(&c);
	memcpy(before, ei_encoders, sizeof(ei_encoders));
	encoder = &ei_encoders[1];
	ok = oracle_encoder_interleave_info_timebase_num(&ei_encoders[1]) == 0xdeadbeefu &&
	     oracle_encoder_interleave_info_timebase_den(&ei_encoders[1]) == 0xfeedfaceu &&
	     oracle_encoder_interleave_info_framesize(&ei_encoders[1]) == (size_t)0xf0f0f0f0u &&
	     obs_encoder_interleave_info_group(encoder) == &ei_groups[1];
	ok = ok && strcmp(ei_trace, EI_EXPECTED_READS) == 0;
	ok = ok && memcmp(before, ei_encoders, sizeof(ei_encoders)) == 0;
	ei_selected = 0;
	return ok;
}
