/* Tier 3 (#6216): the unchanged obs_output_release() and obs_output_get_ref()
 * of libobs/obs-output-strong-ref.c.h, renamed oracle_*, against the Rust
 * exports, over the real private layout.
 *
 * obs_output_destroy() and obs_weak_output_release() are external to this
 * unit: both the original body and the production adapter
 * (libobs/obs-output-strong-ref-fields.c.h, compiled here under its own
 * names) call them through traced seams, so C and Rust are compared on the
 * calls they make and their order. Promotion goes through the real
 * obs_weak_output_get_output() on both sides. Signed count overflow is C
 * undefined behaviour and excluded, as is a release without strong
 * ownership. */
#include <stddef.h>
#include <string.h>
#include "obs-internal.h"

void oracle_obs_output_release(obs_output_t *output);
obs_output_t *oracle_obs_output_get_ref(obs_output_t *output);
static void output_strong_ref_weak_release(obs_weak_output_t *weak);
static void output_strong_ref_destroy(obs_output_t *output);

/* obs_output_destroy() is a Rust export (#6265): the seam is this file's own. */
#define obs_output_destroy output_strong_ref_destroy
#define obs_weak_output_release output_strong_ref_weak_release
#define obs_output_release oracle_obs_output_release
#define obs_output_get_ref oracle_obs_output_get_ref
#include "obs-output-strong-ref.c.h"
#undef obs_output_get_ref
#undef obs_output_release

#include "output-strong-ref-fields.inc"
#undef obs_weak_output_release

typedef void (*release_fn)(obs_output_t *);
typedef obs_output_t *(*get_ref_fn)(obs_output_t *);

struct output_strong_ref_seams {
	void (*destroy)(obs_output_t *output, void *param);
	void (*weak_release)(obs_weak_output_t *weak, void *param);
	void *param;
};

#ifdef _MSC_VER
static __declspec(thread) struct output_strong_ref_seams *output_strong_ref_current;
static __declspec(thread) struct output_strong_ref_seams output_strong_ref_storage;
#else
static _Thread_local struct output_strong_ref_seams *output_strong_ref_current;
static _Thread_local struct output_strong_ref_seams output_strong_ref_storage;
#endif

/* Test-only seams, never linked into libobs. */
static void output_strong_ref_destroy(obs_output_t *output)
{
	struct output_strong_ref_seams *seams = output_strong_ref_current;
	if (seams)
		seams->destroy(output, seams->param);
}

static void output_strong_ref_weak_release(obs_weak_output_t *weak)
{
	struct output_strong_ref_seams *seams = output_strong_ref_current;
	if (seams)
		seams->weak_release(weak, seams->param);
}

struct output_strong_ref_observation {
	long returned; /* 0 NULL, 1 this fixture's output, 2 something else */
	long refs;
	long weak_refs;
	long destroys;
	long weak_releases;
	long order; /* base 3: 1 destroy, 2 weak release, in call order */
	long refs_at_destroy;
	long weak_refs_at_destroy;
	bool destroy_identity;
	bool weak_identity;
	bool output_unchanged;
};

struct output_strong_ref_fixture {
	struct obs_output output;
	struct obs_output before;
	struct obs_weak_output control;
	struct output_strong_ref_observation observation;
};

static void observation_destroy(obs_output_t *output, void *param)
{
	struct output_strong_ref_fixture *fixture = param;
	struct output_strong_ref_observation *o = &fixture->observation;
	o->destroys += 1;
	o->order = o->order * 3 + 1;
	o->destroy_identity = o->destroy_identity && output == &fixture->output;
	o->refs_at_destroy = fixture->control.ref.refs;
	o->weak_refs_at_destroy = fixture->control.ref.weak_refs;
}

static void observation_weak_release(obs_weak_output_t *weak, void *param)
{
	struct output_strong_ref_fixture *fixture = param;
	struct output_strong_ref_observation *o = &fixture->observation;
	o->weak_releases += 1;
	o->order = o->order * 3 + 2;
	o->weak_identity = o->weak_identity && weak == &fixture->control;
}

static bool observation_equal(const struct output_strong_ref_observation *a,
			      const struct output_strong_ref_observation *b)
{
	return a->returned == b->returned && a->refs == b->refs && a->weak_refs == b->weak_refs &&
	       a->destroys == b->destroys && a->weak_releases == b->weak_releases && a->order == b->order &&
	       a->refs_at_destroy == b->refs_at_destroy && a->weak_refs_at_destroy == b->weak_refs_at_destroy &&
	       a->destroy_identity == b->destroy_identity && a->weak_identity == b->weak_identity &&
	       a->output_unchanged == b->output_unchanged;
}

/* Mutants of the original, run through the same probe to show it catches
 * them: 1 releases the weak owner before destroy, 2 destroys without
 * releasing the weak owner, 3 returns the output without promoting it. */
static void mutant_release(obs_output_t *output, unsigned mutant)
{
	if (!output)
		return;
	obs_weak_output_t *control = (obs_weak_output_t *)output->context.control;
	if (obs_ref_release(&control->ref)) {
		if (mutant == 1) {
			output_strong_ref_weak_release(control);
			obs_output_destroy(output);
		} else {
			obs_output_destroy(output);
			if (mutant != 2)
				output_strong_ref_weak_release(control);
		}
	}
}

static obs_output_t *mutant_get_ref(obs_output_t *output, unsigned mutant)
{
	if (!output)
		return NULL;
	obs_weak_output_t *control = (obs_weak_output_t *)output->context.control;
	if (mutant == 3)
		return control->output;
	return obs_weak_output_get_output(control);
}

/* Run one operation on both sides over identical fixtures and compare the
 * returned pointer's identity, both counts, the destroy and weak-release
 * calls, their order and the counts destroy saw, and the untouched output.
 * Side 0 is the original (or a mutant of it), side 1 the Rust export. */
bool oracle_output_strong_ref_probe(unsigned operation, unsigned mutant, long refs, long weak_refs, bool null_argument,
				    release_fn release, get_ref_fn get_ref);
bool oracle_output_strong_ref_probe(unsigned operation, unsigned mutant, long refs, long weak_refs, bool null_argument,
				    release_fn release, get_ref_fn get_ref)
{
	struct output_strong_ref_observation observations[2];
	bool valid = operation <= 1 && mutant <= 3;
	memset(observations, 0, sizeof(observations));
	for (unsigned side = 0; valid && side < 2; ++side) {
		struct output_strong_ref_fixture fixture;
		memset(&fixture, 0, sizeof(fixture));
		fixture.control.ref.refs = refs;
		fixture.control.ref.weak_refs = weak_refs;
		fixture.control.output = &fixture.output;
		fixture.output.context.control = (struct obs_weak_object *)&fixture.control;
		memcpy(&fixture.before, &fixture.output, sizeof(fixture.before));
		fixture.observation.destroy_identity = true;
		fixture.observation.weak_identity = true;
		output_strong_ref_storage.destroy = observation_destroy;
		output_strong_ref_storage.weak_release = observation_weak_release;
		output_strong_ref_storage.param = &fixture;
		output_strong_ref_current = &output_strong_ref_storage;
		obs_output_t *argument = null_argument ? NULL : &fixture.output;
		obs_output_t *result = NULL;
		if (operation == 0) {
			if (side)
				release(argument);
			else if (mutant)
				mutant_release(argument, mutant);
			else
				oracle_obs_output_release(argument);
		} else {
			if (side)
				result = get_ref(argument);
			else if (mutant)
				result = mutant_get_ref(argument, mutant);
			else
				result = oracle_obs_output_get_ref(argument);
		}
		output_strong_ref_current = NULL;
		struct output_strong_ref_observation *o = &fixture.observation;
		o->returned = result == NULL ? 0 : (result == &fixture.output ? 1 : 2);
		o->refs = fixture.control.ref.refs;
		o->weak_refs = fixture.control.ref.weak_refs;
		o->output_unchanged = memcmp(&fixture.before, &fixture.output, sizeof(fixture.before)) == 0;
		observations[side] = *o;
	}
	return valid && observation_equal(&observations[0], &observations[1]);
}
