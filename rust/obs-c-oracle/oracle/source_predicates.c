/* Tier 3 (#7326): the unchanged scene_transition_active() and
 * source_has_audio() of libobs/obs-scenes-source-predicates.c.h, renamed
 * oracle_scene_transition_active() and oracle_source_has_audio(), against the
 * Rust exports obs_scene_transition_active_run() and
 * obs_scene_source_has_audio_run(), called directly and through the static
 * wrappers of the production adapter
 * (libobs/obs-scenes-source-predicates-fields.c.h, compiled here under its
 * own names).
 *
 * Every side reads the same real-layout source (or NULL) through the same
 * recording stand-in for os_atomic_load_bool(), which logs which flag of
 * which source it read and answers the script's value, so the NULL check and
 * the audio-before-video order show; the answer goes last in the log. Planted
 * mutants of the originals run through the same probe. No intentional
 * differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SPRED_TLS __declspec(thread)
#else
#define SPRED_TLS _Thread_local
#endif

#define SPRED_LOG_MAX 8

enum spred_op {
	OP_AUDIO = 1,
	OP_VIDEO,
	OP_OTHER,
	OP_ANSWER,
};

/* `struct Script` of source_predicates_parity.rs. */
struct spred_script {
	/* The source passed: NULL or the script's. */
	bool present;
	bool audio;
	bool video;
	uint32_t flags;
};

struct spred_log {
	unsigned count;
	unsigned ops[SPRED_LOG_MAX];
	unsigned answer;
};

struct spred_run {
	struct spred_log *log;
	struct obs_source *source;
};

static SPRED_TLS struct spred_run *current_run;

static void record(unsigned op)
{
	struct spred_log *log = current_run->log;
	if (log->count < SPRED_LOG_MAX)
		log->ops[log->count] = op;
	log->count++;
}

/* The stand-in every side loads the transition's flags through. */
static bool spred_rec_load(const volatile bool *ptr)
{
	struct obs_source *source = current_run->source;
	if (source && ptr == &source->transitioning_audio) {
		record(OP_AUDIO);
	} else if (source && ptr == &source->transitioning_video) {
		record(OP_VIDEO);
	} else {
		record(OP_OTHER);
	}
	return *ptr;
}

#define os_atomic_load_bool spred_rec_load

/* The production adapter the Rust exports call, under its real names; its
 * static wrappers are a third side of each probe. */
#include "libobs/obs-scenes-source-predicates-fields.c.h"

/* The originals. */
#define scene_transition_active oracle_scene_transition_active
#define source_has_audio oracle_source_has_audio
#include "libobs/obs-scenes-source-predicates.c.h"
#undef source_has_audio
#undef scene_transition_active

typedef bool (*pred_fn)(obs_source_t *source);

/* Planted mutants of the originals, each one change. */
enum mutant {
	/* Reads the video side first. */
	MUT_VIDEO_FIRST,
	/* Both sides must run. */
	MUT_AND,
	/* Reads both sides every time. */
	MUT_READ_BOTH,
	/* Ignores the video side. */
	MUT_AUDIO_ONLY,
	/* Has audio only for OBS_SOURCE_AUDIO. */
	MUT_NO_COMPOSITE,
	/* Has audio only for OBS_SOURCE_COMPOSITE. */
	MUT_NO_AUDIO_FLAG,
	/* Counts OBS_SOURCE_VIDEO too. */
	MUT_VIDEO_FLAG,
	/* Needs both flags. */
	MUT_BOTH_FLAGS,
	SPRED_MUTANTS,
};

static SPRED_TLS unsigned current_mutant;

static bool mutant_transition_active(obs_source_t *t)
{
	if (!t)
		return false;
	switch (current_mutant) {
	case MUT_VIDEO_FIRST:
		return spred_rec_load(&t->transitioning_video) || spred_rec_load(&t->transitioning_audio);
	case MUT_AND:
		return spred_rec_load(&t->transitioning_audio) && spred_rec_load(&t->transitioning_video);
	case MUT_READ_BOTH: {
		bool a = spred_rec_load(&t->transitioning_audio);
		bool v = spred_rec_load(&t->transitioning_video);
		return a || v;
	}
	case MUT_AUDIO_ONLY:
		return spred_rec_load(&t->transitioning_audio);
	default:
		return oracle_scene_transition_active(t);
	}
}

static bool mutant_source_has_audio(obs_source_t *source)
{
	uint32_t flags = source->info.output_flags;
	switch (current_mutant) {
	case MUT_NO_COMPOSITE:
		return (flags & OBS_SOURCE_AUDIO) != 0;
	case MUT_NO_AUDIO_FLAG:
		return (flags & OBS_SOURCE_COMPOSITE) != 0;
	case MUT_VIDEO_FLAG:
		return (flags & (OBS_SOURCE_AUDIO | OBS_SOURCE_COMPOSITE | OBS_SOURCE_VIDEO)) != 0;
	case MUT_BOTH_FLAGS:
		return (flags & (OBS_SOURCE_AUDIO | OBS_SOURCE_COMPOSITE)) == (OBS_SOURCE_AUDIO | OBS_SOURCE_COMPOSITE);
	default:
		return oracle_source_has_audio(source);
	}
}

#undef os_atomic_load_bool

/* One call of `fn` on a fresh source built from the script (NULL when it is
 * not present); the answer goes last. */
static void run_one(pred_fn fn, const struct spred_script *script, struct spred_log *log)
{
	struct spred_run run;
	memset(&run, 0, sizeof(run));
	memset(log, 0, sizeof(*log));
	run.log = log;

	struct obs_source *source = NULL;
	if (script->present) {
		source = calloc(1, sizeof(*source));
		if (!source)
			abort();
		source->transitioning_audio = script->audio;
		source->transitioning_video = script->video;
		source->info.output_flags = script->flags;
	}
	run.source = source;

	struct spred_run *prev_run = current_run;
	current_run = &run;
	log->answer = fn(source) ? 1u : 0u;
	current_run = prev_run;
	free(source);
}

static bool same_log(const struct spred_log *a, const struct spred_log *b)
{
	if (a->count != b->count || a->answer != b->answer)
		return false;
	unsigned count = a->count < SPRED_LOG_MAX ? a->count : SPRED_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		if (a->ops[i] != b->ops[i])
			return false;
	}
	return true;
}

/* 0 when both agree. */
static unsigned compare(pred_fn a, pred_fn b, const struct spred_script *script)
{
	struct spred_log log_a;
	struct spred_log log_b;
	run_one(a, script, &log_a);
	run_one(b, script, &log_b);
	return same_log(&log_a, &log_b) ? 0 : 1;
}

unsigned oracle_source_predicates_probe(pred_fn active_fn, pred_fn has_audio, const struct spred_script *script);
unsigned oracle_source_predicates_mutants(void);
unsigned oracle_source_predicates_mutant_probe(unsigned index, const struct spred_script *script);
uint32_t oracle_source_predicates_flag_audio(void);
uint32_t oracle_source_predicates_flag_composite(void);

/* The originals against the exports and the adapter's wrappers: bit 0 the
 * transition export, bit 1 the audio export, bit 2 the transition wrapper,
 * bit 3 the audio wrapper. source_has_audio() is only asked of a present
 * source, as its callers do (the original reads the flags without a NULL
 * check). */
unsigned oracle_source_predicates_probe(pred_fn active_fn, pred_fn has_audio, const struct spred_script *script)
{
	unsigned result = 0;
	result |= compare(oracle_scene_transition_active, active_fn, script) << 0;
	result |= compare(oracle_scene_transition_active, scene_transition_active, script) << 2;
	if (script->present) {
		result |= compare(oracle_source_has_audio, has_audio, script) << 1;
		result |= compare(oracle_source_has_audio, source_has_audio, script) << 3;
	}
	return result;
}

unsigned oracle_source_predicates_mutants(void)
{
	return SPRED_MUTANTS;
}

/* The originals against planted mutant `index`; nonzero when it differs. */
unsigned oracle_source_predicates_mutant_probe(unsigned index, const struct spred_script *script)
{
	if (index >= SPRED_MUTANTS)
		return 0;
	unsigned prev = current_mutant;
	current_mutant = index;
	unsigned result = compare(oracle_scene_transition_active, mutant_transition_active, script);
	if (script->present)
		result |= compare(oracle_source_has_audio, mutant_source_has_audio, script);
	current_mutant = prev;
	return result;
}

uint32_t oracle_source_predicates_flag_audio(void)
{
	return OBS_SOURCE_AUDIO;
}

uint32_t oracle_source_predicates_flag_composite(void)
{
	return OBS_SOURCE_COMPOSITE;
}
