/* Original encoder strong release and weak promotion over the real private
 * layout, with traced destroy and weak-release seams. The two dependencies are
 * external to this unit: the original body calls them exactly as production
 * does, so C and Rust are compared on the calls they make and their order.
 * Signed count overflow is C undefined behaviour and excluded, as is a release
 * without strong ownership. */
#include <stddef.h>
#include <string.h>
#include "obs-internal.h"

void oracle_obs_encoder_release(obs_encoder_t *encoder);
obs_encoder_t *oracle_obs_encoder_get_ref(obs_encoder_t *encoder);
obs_encoder_t *oracle_obs_weak_encoder_get_encoder(obs_weak_encoder_t *weak);
static void encoder_refcounts_weak_release(obs_weak_encoder_t *weak);
static void encoder_refcounts_destroy(obs_encoder_t *encoder);

/* obs_encoder_destroy() is a Rust export (#6271): the seam is this file's own. */
#define obs_encoder_destroy encoder_refcounts_destroy

#define obs_weak_encoder_release encoder_refcounts_weak_release
#define obs_encoder_release oracle_obs_encoder_release
#define obs_encoder_get_ref oracle_obs_encoder_get_ref
#define obs_weak_encoder_get_encoder oracle_obs_weak_encoder_get_encoder
#include "obs-encoder-refcounts.c.h"
#undef obs_weak_encoder_get_encoder
#undef obs_encoder_get_ref
#undef obs_encoder_release

#include "encoder-refcounts-fields.inc"
#undef obs_weak_encoder_release

typedef void (*release_fn)(obs_encoder_t *);
typedef obs_encoder_t *(*get_ref_fn)(obs_encoder_t *);
typedef obs_encoder_t *(*get_encoder_fn)(obs_weak_encoder_t *);

struct encoder_refcounts_seams {
	void (*destroy)(obs_encoder_t *encoder, void *param);
	void (*weak_release)(obs_weak_encoder_t *weak, void *param);
	void *param;
};

#ifdef _MSC_VER
static __declspec(thread) struct encoder_refcounts_seams *encoder_refcounts_current;
static __declspec(thread) struct encoder_refcounts_seams encoder_refcounts_storage;
#else
static _Thread_local struct encoder_refcounts_seams *encoder_refcounts_current;
static _Thread_local struct encoder_refcounts_seams encoder_refcounts_storage;
#endif

/* Test-only seams, never linked into libobs. Both production operations are
 * external to this unit: the original body calls the real names, and the Rust
 * shim reaches the same names, so both sides are observed identically. */
static void encoder_refcounts_destroy(obs_encoder_t *encoder)
{
	struct encoder_refcounts_seams *seams = encoder_refcounts_current;
	if (seams)
		seams->destroy(encoder, seams->param);
}

static void encoder_refcounts_weak_release(obs_weak_encoder_t *weak)
{
	struct encoder_refcounts_seams *seams = encoder_refcounts_current;
	if (seams)
		seams->weak_release(weak, seams->param);
}

void oracle_encoder_refcounts_install(void (*destroy)(obs_encoder_t *, void *),
				      void (*weak_release)(obs_weak_encoder_t *, void *), void *param);
void oracle_encoder_refcounts_install(void (*destroy)(obs_encoder_t *, void *),
				      void (*weak_release)(obs_weak_encoder_t *, void *), void *param)
{
	encoder_refcounts_storage.destroy = destroy;
	encoder_refcounts_storage.weak_release = weak_release;
	encoder_refcounts_storage.param = param;
	encoder_refcounts_current = &encoder_refcounts_storage;
}

void oracle_encoder_refcounts_clear(void);
void oracle_encoder_refcounts_clear(void)
{
	encoder_refcounts_current = NULL;
}

struct encoder_refcounts_observation {
	long returned; /* 0 NULL, 1 this fixture's encoder, 2 something else */
	long refs;
	long weak_refs;
	long destroys;
	long weak_releases;
	long order; /* base 3: 1 destroy, 2 weak release, in call order */
	bool destroy_identity;
	bool weak_identity;
	bool encoder_unchanged;
};

struct encoder_refcounts_fixture {
	struct obs_encoder encoder;
	struct obs_encoder before;
	struct obs_weak_encoder control;
	struct encoder_refcounts_observation observation;
};

static void observation_destroy(obs_encoder_t *encoder, void *param)
{
	struct encoder_refcounts_fixture *fixture = param;
	struct encoder_refcounts_observation *o = &fixture->observation;
	o->destroys += 1;
	o->order = o->order * 3 + 1;
	o->destroy_identity = o->destroy_identity && encoder == &fixture->encoder;
}

static void observation_weak_release(obs_weak_encoder_t *weak, void *param)
{
	struct encoder_refcounts_fixture *fixture = param;
	struct encoder_refcounts_observation *o = &fixture->observation;
	o->weak_releases += 1;
	o->order = o->order * 3 + 2;
	o->weak_identity = o->weak_identity && weak == &fixture->control;
}

/* Run one operation on both sides over identical fixtures and compare the
 * returned pointer's identity, the counts, the destroy/weak call order and the
 * untouched encoder. */
static bool observation_equal(const struct encoder_refcounts_observation *a,
			      const struct encoder_refcounts_observation *b)
{
	return a->returned == b->returned && a->refs == b->refs && a->weak_refs == b->weak_refs &&
	       a->destroys == b->destroys && a->weak_releases == b->weak_releases && a->order == b->order &&
	       a->destroy_identity == b->destroy_identity && a->weak_identity == b->weak_identity &&
	       a->encoder_unchanged == b->encoder_unchanged;
}

bool oracle_encoder_refcounts_probe(unsigned operation, long refs, long weak_refs, bool null_argument,
				    bool stored_encoder, release_fn release, get_ref_fn get_ref,
				    get_encoder_fn get_encoder);
bool oracle_encoder_refcounts_probe(unsigned operation, long refs, long weak_refs, bool null_argument,
				    bool stored_encoder, release_fn release, get_ref_fn get_ref,
				    get_encoder_fn get_encoder)
{
	struct encoder_refcounts_observation observations[2];
	bool valid = operation <= 2;
	memset(observations, 0, sizeof(observations));
	for (unsigned side = 0; valid && side < 2; ++side) {
		struct encoder_refcounts_fixture fixture;
		memset(&fixture, 0, sizeof(fixture));
		fixture.control.ref.refs = refs;
		fixture.control.ref.weak_refs = weak_refs;
		fixture.control.encoder = stored_encoder ? &fixture.encoder : NULL;
		fixture.encoder.context.control = (struct obs_weak_object *)&fixture.control;
		memcpy(&fixture.before, &fixture.encoder, sizeof(fixture.before));
		fixture.observation.destroy_identity = true;
		fixture.observation.weak_identity = true;
		oracle_encoder_refcounts_install(observation_destroy, observation_weak_release, &fixture);
		obs_encoder_t *argument = null_argument ? NULL : &fixture.encoder;
		obs_weak_encoder_t *weak = null_argument ? NULL : &fixture.control;
		obs_encoder_t *result = NULL;
		switch (operation) {
		case 0:
			if (side)
				release(argument);
			else
				oracle_obs_encoder_release(argument);
			break;
		case 1:
			result = side ? get_ref(argument) : oracle_obs_encoder_get_ref(argument);
			break;
		case 2:
			result = side ? get_encoder(weak) : oracle_obs_weak_encoder_get_encoder(weak);
			break;
		default:
			valid = false;
			break;
		}
		oracle_encoder_refcounts_clear();
		struct encoder_refcounts_observation *o = &fixture.observation;
		o->returned = result == NULL ? 0 : (result == &fixture.encoder ? 1 : 2);
		o->refs = fixture.control.ref.refs;
		o->weak_refs = fixture.control.ref.weak_refs;
		o->encoder_unchanged = memcmp(&fixture.before, &fixture.encoder, sizeof(fixture.before)) == 0;
		observations[side] = *o;
	}
	return valid && observation_equal(&observations[0], &observations[1]);
}
