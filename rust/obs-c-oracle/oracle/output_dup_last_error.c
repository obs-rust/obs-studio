/* Tier 3 (#6725): the unchanged dup_last_error() of
 * libobs/obs-output-dup-last-error.c.h, renamed oracle_dup_last_error(),
 * against the Rust export obs_output_dup_last_error().
 *
 * Both run over the same real-layout struct obs_output and encoders, with
 * each field's error in its own storage. The export reads the output's
 * error and its slots through the production adapters of their own oracles
 * (output_last_error.c, output_video_encoder_getter.c,
 * output_encoder_getters.c) and copies an encoder's error through the
 * production adapter of libobs/obs-output-dup-last-error-fields.c.h,
 * compiled here under its real name (its one definition in the oracle
 * library). A recording stand-in takes the place of
 * obs_encoder_dup_last_error() for both sides: it notes which slot was
 * asked and returns a bstrdup() of that encoder's error. Planted mutants of
 * the original run through the same probe.
 *
 * _NO_CRT_STDIO_INLINE: nothing here formats, so the MSVC UCRT's inline
 * stdio stays declarations only and a COFF link never pulls this member
 * into an unrelated test. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ODLE_TLS __declspec(thread)
#else
#define ODLE_TLS _Thread_local
#endif

#define ODLE_VIDEO MAX_OUTPUT_VIDEO_ENCODERS
#define ODLE_AUDIO MAX_OUTPUT_AUDIO_ENCODERS
/* The output's own error, then each video, then each audio encoder's. */
#define ODLE_FIELDS (1 + ODLE_VIDEO + ODLE_AUDIO)
#define ODLE_ASKS 32

/* Defined by the production adapters of the oracles named above. */
obs_encoder_t *obs_output_video_encoder_getter_at(const obs_output_t *output, size_t idx);
obs_encoder_t *obs_output_encoder_getters_audio_at(const obs_output_t *output, size_t idx);

struct odle_fixture {
	struct obs_output output;
	struct obs_encoder video[ODLE_VIDEO];
	struct obs_encoder audio[ODLE_AUDIO];
	/* Independent storage: equal bytes never share an address. */
	char messages[ODLE_FIELDS][24];
	/* The fields asked for a copy, in order (1 + slot, video then audio). */
	unsigned asks;
	uint8_t asked[ODLE_ASKS];
};

static ODLE_TLS struct odle_fixture *current;

/* obs_encoder_dup_last_error(), recorded: which slot's encoder was asked. */
static char *odle_encoder_dup(obs_encoder_t *encoder)
{
	struct odle_fixture *f = current;
	uint8_t field = 0;
	for (size_t i = 0; i < ODLE_VIDEO; i++)
		if (encoder == &f->video[i])
			field = (uint8_t)(1 + i);
	for (size_t i = 0; i < ODLE_AUDIO; i++)
		if (encoder == &f->audio[i])
			field = (uint8_t)(1 + ODLE_VIDEO + i);
	if (f->asks < ODLE_ASKS)
		f->asked[f->asks] = field;
	f->asks++;
	return bstrdup(encoder->last_error_message);
}

#undef obs_encoder_dup_last_error
#define obs_encoder_dup_last_error(encoder) odle_encoder_dup(encoder)

/* The production adapter the Rust export calls, under its real name. Its
 * inline forwarder names the export and is never used here. */
#include "libobs/obs-output-dup-last-error-fields.c.h"

/* The original. */
#define dup_last_error oracle_dup_last_error
#include "libobs/obs-output-dup-last-error.c.h"
#undef dup_last_error

/* Planted mutants of the original, each one change. */
struct odle_shape {
	bool own_last;
	bool audio_first;
	bool slots_descending;
	bool no_early_stop;
	bool borrow_own;
	bool skip_first_video;
};

static ODLE_TLS const struct odle_shape *current_shape;

static char *odle_mutant_walk(struct obs_output *output, bool audio)
{
	const struct odle_shape *m = current_shape;
	size_t n = audio ? MAX_OUTPUT_AUDIO_ENCODERS : MAX_OUTPUT_VIDEO_ENCODERS;
	char *found = NULL;
	for (size_t k = 0; k < n; k++) {
		size_t i = m->slots_descending ? n - 1 - k : k;
		if (!audio && m->skip_first_video && i == 0)
			continue;
		obs_encoder_t *encoder = audio ? output->audio_encoders[i] : output->video_encoders[i];
		char *message = encoder ? obs_encoder_dup_last_error(encoder) : NULL;
		if (!message)
			continue;
		if (!m->no_early_stop)
			return message;
		if (found)
			bfree(message);
		else
			found = message;
	}
	return found;
}

static char *odle_mutant(struct obs_output *output)
{
	const struct odle_shape *m = current_shape;
	if (!m->own_last && output->last_error_message)
		return m->borrow_own ? output->last_error_message : bstrdup(output->last_error_message);
	char *message = odle_mutant_walk(output, m->audio_first);
	if (!message)
		message = odle_mutant_walk(output, !m->audio_first);
	if (message && m->own_last && output->last_error_message) {
		bfree(message);
		message = NULL;
	}
	if (!message && m->own_last && output->last_error_message)
		message = bstrdup(output->last_error_message);
	return message;
}

static const struct odle_shape shapes[] = {
	{.own_last = true},      {.audio_first = true}, {.slots_descending = true},
	{.no_early_stop = true}, {.borrow_own = true},  {.skip_first_video = true},
};

#define ODLE_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef char *(*odle_fn)(obs_output_t *output);

/* One input: bit i of `present` gives field i an error ("err <i>", or "" for
 * bit i of `empty`); bit i of `video`/`audio` attaches that slot. */
struct odle_input {
	uint32_t present;
	uint32_t empty;
	uint32_t video;
	uint32_t audio;
};

static void odle_message(struct odle_fixture *f, size_t field, const struct odle_input *in, char **slot)
{
	char *storage = f->messages[field];
	storage[0] = 0;
	if (!(in->empty >> field & 1)) {
		static const char digits[] = "0123456789";
		memcpy(storage, "error ", 6);
		storage[6] = digits[field / 10 % 10];
		storage[7] = digits[field % 10];
		storage[8] = 0;
	}
	*slot = (in->present >> field & 1) ? storage : NULL;
}

static struct odle_fixture *odle_new(const struct odle_input *in)
{
	struct odle_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	f->output.context.name = "dup-last-error output";
	odle_message(f, 0, in, &f->output.last_error_message);
	for (size_t i = 0; i < ODLE_VIDEO; i++) {
		f->video[i].context.name = "video";
		odle_message(f, 1 + i, in, &f->video[i].last_error_message);
		f->output.video_encoders[i] = (in->video >> i) & 1 ? &f->video[i] : NULL;
	}
	for (size_t i = 0; i < ODLE_AUDIO; i++) {
		f->audio[i].context.name = "audio";
		odle_message(f, 1 + ODLE_VIDEO + i, in, &f->audio[i].last_error_message);
		f->output.audio_encoders[i] = (in->audio >> i) & 1 ? &f->audio[i] : NULL;
	}
	return f;
}

/* One run: the result's text (or NULL), whether it is a fresh copy (not
 * any field's storage) and the slots asked. A copy made and dropped shows
 * as an ask past the hit; bnum_allocs() is not used, since tests running in
 * parallel allocate too. */
struct odle_run {
	bool null;
	bool fresh;
	char text[24];
	unsigned asks;
	uint8_t asked[ODLE_ASKS];
};

static void odle_run(odle_fn fn, const struct odle_input *in, struct odle_run *run)
{
	struct odle_fixture *f = odle_new(in);
	current = f;
	char *result = fn(&f->output);
	current = NULL;
	memset(run, 0, sizeof(*run));
	run->null = result == NULL;
	run->fresh = true;
	for (size_t i = 0; i < ODLE_FIELDS; i++)
		if (result == f->messages[i])
			run->fresh = false;
	if (result) {
		size_t len = strlen(result);
		if (len >= sizeof(run->text))
			len = sizeof(run->text) - 1;
		memcpy(run->text, result, len);
		if (run->fresh)
			bfree(result);
	}
	run->asks = f->asks;
	memcpy(run->asked, f->asked, sizeof(run->asked));
	free(f);
}

static bool runs_equal(const struct odle_run *a, const struct odle_run *b)
{
	return a->null == b->null && a->fresh == b->fresh && strcmp(a->text, b->text) == 0 && a->asks == b->asks &&
	       memcmp(a->asked, b->asked, sizeof(a->asked)) == 0;
}

static char *original_body(obs_output_t *output)
{
	return oracle_dup_last_error(output);
}

static char *mutant_body(obs_output_t *output)
{
	return odle_mutant(output);
}

void oracle_output_dup_last_error_layout(size_t *out);
unsigned oracle_output_dup_last_error_probe(odle_fn actual, const struct odle_input *in);
unsigned oracle_output_dup_last_error_mutants(void);
unsigned oracle_output_dup_last_error_mutant_probe(unsigned index, const struct odle_input *in);
unsigned oracle_output_dup_last_error_asked(odle_fn fn, const struct odle_input *in, uint8_t *asked, char *text,
					    bool *null);

/* The slot counts the Rust core walks; the input's size. */
void oracle_output_dup_last_error_layout(size_t *out)
{
	out[0] = MAX_OUTPUT_VIDEO_ENCODERS;
	out[1] = MAX_OUTPUT_AUDIO_ENCODERS;
	out[2] = ODLE_FIELDS;
	out[3] = sizeof(struct odle_input);
}

/* Bit 0: the runs differ; bit 1: the original returned a field's own
 * storage instead of a copy; bit 2: so did the candidate. */
static unsigned compare(odle_fn expected, odle_fn actual, const struct odle_input *in)
{
	struct odle_run *runs = calloc(2, sizeof(*runs));
	if (!runs)
		abort();
	odle_run(expected, in, &runs[0]);
	odle_run(actual, in, &runs[1]);
	unsigned result = runs_equal(&runs[0], &runs[1]) ? 0 : 1;
	if (!runs[0].fresh)
		result |= 2;
	if (!runs[1].fresh)
		result |= 4;
	free(runs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_output_dup_last_error_probe(odle_fn actual, const struct odle_input *in)
{
	return compare(original_body, actual, in);
}

/* One run of `fn` (NULL: the original): the slots asked (up to ODLE_ASKS),
 * the result's text and whether it was NULL; the number of asks. */
unsigned oracle_output_dup_last_error_asked(odle_fn fn, const struct odle_input *in, uint8_t *asked, char *text,
					    bool *null)
{
	struct odle_run run;
	odle_run(fn ? fn : original_body, in, &run);
	memcpy(asked, run.asked, sizeof(run.asked));
	memcpy(text, run.text, sizeof(run.text));
	*null = run.null;
	return run.asks;
}

unsigned oracle_output_dup_last_error_mutants(void)
{
	return (unsigned)ODLE_MUTANTS;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_output_dup_last_error_mutant_probe(unsigned index, const struct odle_input *in)
{
	if (index >= ODLE_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(original_body, mutant_body, in);
	current_shape = NULL;
	return result;
}
