/* Tier 3 (#6216): the unchanged obs_output_release() and obs_output_get_ref()
 * of libobs/obs-output-strong-ref.c.h, renamed oracle_*, against the Rust
 * exports, over the real private layout.
 *
 * The destroy is recorded with the counts it sees, which shows that it runs
 * between the strong and the weak release on both sides. Promotion goes through the real
 * obs_weak_output_get_output() on both sides. Signed count overflow is C
 * undefined behaviour and excluded, as is a release without strong
 * ownership. */
#include <stddef.h>
#include <stdint.h>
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

#undef obs_weak_output_release

typedef void (*release_fn)(obs_output_t *);
typedef obs_output_t *(*get_ref_fn)(obs_output_t *);

struct output_strong_ref_fixture;
#ifdef _MSC_VER
static __declspec(thread) uintptr_t output_strong_ref_address;
#else
static _Thread_local uintptr_t output_strong_ref_address;
#endif

struct output_strong_ref_observation {
	long returned; /* 0 NULL, 1 this fixture's output, 2 something else */
	long refs;
	long weak_refs;
	long destroys;
	long refs_at_destroy;
	long weak_refs_at_destroy;
	bool destroy_identity;
	bool output_unchanged;
};

struct output_strong_ref_fixture {
	struct obs_output output;
	struct obs_output before;
	struct obs_weak_output control;
	struct output_strong_ref_observation observation;
};

/* Test-only, never linked into libobs. The original reaches it as
 * obs_output_destroy(), the Rust export as the context's stored destroy.
 * The probe saves the live fixture's address in thread-local state, so the
 * destroy recovers it and still checks the argument it was actually passed. */
static void output_strong_ref_destroy(obs_output_t *output)
{
	struct output_strong_ref_fixture *fixture = (struct output_strong_ref_fixture *)output_strong_ref_address;
	struct output_strong_ref_observation *o = &fixture->observation;
	o->destroys += 1;
	o->destroy_identity = o->destroy_identity && output == &fixture->output;
	o->refs_at_destroy = fixture->control.ref.refs;
	o->weak_refs_at_destroy = fixture->control.ref.weak_refs;
}

static void output_strong_ref_stored_destroy(void *output)
{
	output_strong_ref_destroy(output);
}

/* The original's weak release: the step on the count. The fixture's extra weak
 * owner keeps it from being the last, so the stack control is never freed. */
static void output_strong_ref_weak_release(obs_weak_output_t *weak)
{
	obs_weak_ref_release(&weak->ref);
}

static bool observation_equal(const struct output_strong_ref_observation *a,
			      const struct output_strong_ref_observation *b)
{
	return a->returned == b->returned && a->refs == b->refs && a->weak_refs == b->weak_refs &&
	       a->destroys == b->destroys && a->refs_at_destroy == b->refs_at_destroy &&
	       a->weak_refs_at_destroy == b->weak_refs_at_destroy && a->destroy_identity == b->destroy_identity &&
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
 * returned pointer's identity, both counts, the destroys and the counts they
 * saw, and the untouched output.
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
		/* One more than the case's: an owner that outlives the release. */
		fixture.control.ref.weak_refs = weak_refs + 1;
		fixture.control.output = &fixture.output;
		fixture.output.context.control = (struct obs_weak_object *)&fixture.control;
		fixture.output.context.destroy = output_strong_ref_stored_destroy;
		memcpy(&fixture.before, &fixture.output, sizeof(fixture.before));
		fixture.observation.destroy_identity = true;
		/* Destroy callbacks run synchronously below, while fixture is live. */
		output_strong_ref_address = (uintptr_t)&fixture;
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
		output_strong_ref_address = 0;
		struct output_strong_ref_observation *o = &fixture.observation;
		o->returned = result == NULL ? 0 : (result == &fixture.output ? 1 : 2);
		o->refs = fixture.control.ref.refs;
		o->weak_refs = fixture.control.ref.weak_refs;
		o->output_unchanged = memcmp(&fixture.before, &fixture.output, sizeof(fixture.before)) == 0;
		observations[side] = *o;
	}
	return valid && observation_equal(&observations[0], &observations[1]);
}
