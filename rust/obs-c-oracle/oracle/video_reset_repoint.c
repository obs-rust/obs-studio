/* Tier 3 for libobs/obs-video-reset-repoint.c.h (#6468): the original C and
 * the Rust shims of obs-core::video_reset_repoint on one recording core.
 *
 * The field adapters are the real ones, included from libobs, so both sides
 * read and write the same `struct obs_core`: the mix list, the canvas hash,
 * the output and encoder lists, the two record arrays. The calls that leave
 * the module — canvas references and videos, the encoder references, unbind,
 * rebind and release, the output starting query — are recording doubles here,
 * reached by the C through macros that rename its libobs calls and by the
 * Rust through the `Videos` methods the test implements, so the log of
 * effects compares exactly.
 *
 * A case arms the fixture: which mixes exist (and which are NULL or carry no
 * video), which mix each canvas owns, which mix each output's video_t is (or
 * a foreign one, or NULL), which mix each encoder is bound to, whether its
 * reference is refused, whether unbind answers nothing, and which outputs
 * are starting. Every probe runs the C original and the Rust shim on
 * identically armed fixtures and compares the effect log with the final
 * state, then runs mutants over the doubles to prove the probes catch a
 * broken step. Mutexes are real; nothing here allocates a graphics device or
 * a video mix. */
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "libobs/build/libobs.pch.h"

#define RP_SLOTS 4
#define RP_LOG 4096

struct obs_core *obs;

/* The live walks go through the registry (#7702). Here they walk the fixture's
 * list, as the C reference does. */
struct obs_context_data *rp_registry_first(int type);
struct obs_context_data *rp_registry_next(struct obs_context_data *context);
struct obs_context_data *rp_source_registry_walk(bool public_only, uint64_t *place);
struct obs_context_data *rp_canvas_list_walk(bool named_only, uint64_t *place);
#define obs_context_registry_first rp_registry_first
#define obs_context_registry_next rp_registry_next
#define obs_source_registry_walk rp_source_registry_walk
#define obs_canvas_list_walk rp_canvas_list_walk
#include "libobs/obs-context-registry-reference.c.h"
#include "libobs/obs-video-reset-repoint-fields.c.h"
#undef obs_canvas_list_walk
#undef obs_source_registry_walk
#undef obs_context_registry_next
#undef obs_context_registry_first

struct rp_case {
	uint32_t mixes;
	uint32_t mix_null;
	uint32_t mix_video;
	uint32_t canvases;
	int32_t canvas_mix[RP_SLOTS];
	/* The video each canvas owns once the reset restored it, or -1 for a
	 * canvas whose mix is gone (a view); -3 for a canvas that is absent. */
	int32_t canvas_new[RP_SLOTS];
	int32_t output_video[RP_SLOTS];
	int32_t encoder_mix[RP_SLOTS];
	uint32_t encoder_audio;
	uint32_t encoder_no_ref;
	uint32_t encoder_unbind_none;
	uint32_t starting;
};

/* Stand-in `video_t` storage: the pointers are compared, never dereferenced,
 * so the bytes only have to be stable, distinct and aligned. */
struct rp_video {
	long double align;
	unsigned char bytes[64];
};

struct rp_fixture {
	struct obs_core core;
	struct obs_core_video_mix mix[RP_SLOTS];
	struct obs_core_video_mix *mix_list[RP_SLOTS];
	/* Stand-in `video_t` addresses: compared, never dereferenced, so their
	 * storage only has to be stable and distinct. */
	struct rp_video video[RP_SLOTS];
	struct rp_video foreign;
	struct obs_core_video_mix new_mix[RP_SLOTS];
	struct rp_video new_video[RP_SLOTS];
	struct obs_canvas canvas[RP_SLOTS];
	struct obs_output output[RP_SLOTS];
	struct obs_encoder encoder[RP_SLOTS];
	video_t *encoder_bound[RP_SLOTS];
	bool output_starting[RP_SLOTS];
	int canvas_refs[RP_SLOTS];
	int encoder_refs[RP_SLOTS];
	struct rp_case c;
	char log[RP_LOG];
	size_t log_len;
	bool overflow;
};

static _Thread_local struct rp_fixture *rp_current;

static struct rp_fixture *rp_f(void)
{
	return rp_current;
}

/* Which double a mutant breaks, for the probe self-check: a probe that still
 * passes with the step broken was not looking at it. */
static _Thread_local int rp_mutant;

static void rp_put(const char *text)
{
	struct rp_fixture *f = rp_f();
	size_t len = strlen(text);
	if (f->log_len + len + 2 >= RP_LOG) {
		f->overflow = true;
		return;
	}
	if (f->log_len)
		f->log[f->log_len++] = ' ';
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void rp_put_u(unsigned long long value)
{
	char digits[24];
	size_t at = sizeof(digits) - 1;
	digits[at] = '\0';
	do {
		digits[--at] = (char)('0' + value % 10);
		value /= 10;
	} while (value && at);
	rp_put(digits + at);
}

static void rp_put_i(long long value)
{
	if (value < 0) {
		rp_put("-");
		rp_put_u((unsigned long long)(-(value + 1)) + 1);
	} else {
		rp_put_u((unsigned long long)value);
	}
}

/* The address a stand-in slot is known by. */
static video_t *rp_slot(struct rp_video *slot)
{
	return (video_t *)(void *)slot;
}

/* The name a fixture pointer is logged under. `foreign` is a video the reset
 * never collected, so repoint_outputs() must leave it alone. */
static void rp_put_video(const video_t *video)
{
	struct rp_fixture *f = rp_f();
	if (!video) {
		rp_put("null");
		return;
	}
	if (video == rp_slot(&f->foreign)) {
		rp_put("foreign");
		return;
	}
	for (int i = 0; i < RP_SLOTS; i++) {
		if (video == rp_slot(&f->video[i])) {
			rp_put("v");
			rp_put_i(i);
			return;
		}
	}
	for (int i = 0; i < RP_SLOTS; i++) {
		if (video == rp_slot(&f->new_video[i])) {
			rp_put("n");
			rp_put_i(i);
			return;
		}
	}
	rp_put("?");
}

static void rp_put_canvas(const struct obs_canvas *canvas)
{
	struct rp_fixture *f = rp_f();
	if (!canvas) {
		rp_put("null");
		return;
	}
	for (int i = 0; i < RP_SLOTS; i++) {
		if (canvas == &f->canvas[i]) {
			rp_put("c");
			rp_put_i(i);
			return;
		}
	}
	rp_put("?");
}

static void rp_put_encoder(const struct obs_encoder *encoder)
{
	struct rp_fixture *f = rp_f();
	if (!encoder) {
		rp_put("null");
		return;
	}
	for (int i = 0; i < RP_SLOTS; i++) {
		if (encoder == &f->encoder[i]) {
			rp_put("e");
			rp_put_i(i);
			return;
		}
	}
	rp_put("?");
}

static void rp_put_output(const struct obs_output *output)
{
	struct rp_fixture *f = rp_f();
	if (!output) {
		rp_put("null");
		return;
	}
	for (int i = 0; i < RP_SLOTS; i++) {
		if (output == &f->output[i]) {
			rp_put("o");
			rp_put_i(i);
			return;
		}
	}
	rp_put("?");
}

/* The video a fixture object holds, by case index. */
static video_t *rp_video(int32_t index)
{
	struct rp_fixture *f = rp_f();
	if (index == -2)
		return rp_slot(&f->foreign);
	if (index < 0 || index >= RP_SLOTS)
		return NULL;
	return f->c.mix_video & (1u << index) ? rp_slot(&f->video[index]) : NULL;
}

void oracle_rp_arm(const struct rp_case *c);
void oracle_rp_arm(const struct rp_case *c)
{
	struct rp_fixture *f = rp_current;
	if (f) {
		pthread_mutex_destroy(&f->core.video.reset_mutex);
		pthread_mutex_destroy(&f->core.video.mixes_mutex);
		pthread_mutex_destroy(&f->core.data.canvases_mutex);
		pthread_mutex_destroy(&f->core.data.outputs_mutex);
		pthread_mutex_destroy(&f->core.data.encoders_mutex);
		free(f);
	}
	f = calloc(1, sizeof(*f));
	f->c = *c;
	rp_current = f;
	obs = &f->core;
	pthread_mutex_init_recursive(&f->core.video.reset_mutex);
	pthread_mutex_init(&f->core.video.mixes_mutex, NULL);
	pthread_mutex_init(&f->core.data.canvases_mutex, NULL);
	pthread_mutex_init(&f->core.data.outputs_mutex, NULL);
	pthread_mutex_init(&f->core.data.encoders_mutex, NULL);

	uint32_t mixes = c->mixes > RP_SLOTS ? RP_SLOTS : c->mixes;
	for (uint32_t i = 0; i < mixes; i++) {
		f->mix_list[i] = (c->mix_null & (1u << i)) ? NULL : &f->mix[i];
		f->mix[i].video = rp_video((int32_t)i);
	}
	f->core.video.mixes.array = f->mix_list;
	f->core.video.mixes.num = mixes;
	f->core.video.mixes.capacity = RP_SLOTS;

	struct obs_context_data *previous = NULL;
	uint32_t canvases = c->canvases > RP_SLOTS ? RP_SLOTS : c->canvases;
	for (uint32_t i = 0; i < canvases; i++) {
		int32_t mix = c->canvas_mix[i];
		f->canvas[i].mix = mix >= 0 && (uint32_t)mix < mixes ? &f->mix[mix] : NULL;
		f->canvas[i].context.hh_uuid.next = NULL;
		f->canvas_refs[i] = 1;
		if (previous)
			previous->hh_uuid.next = &f->canvas[i];
		previous = &f->canvas[i].context;
	}
	f->core.data.canvases = canvases ? &f->canvas[0] : NULL;

	uint32_t outputs = 0;
	for (int i = 0; i < RP_SLOTS; i++) {
		f->output[i].video = rp_video(c->output_video[i]);
		f->output_starting[i] = (c->starting & (1u << i)) != 0;
		if (c->output_video[i] != -3)
			outputs = (uint32_t)i + 1;
	}
	for (int i = 0; i < RP_SLOTS; i++)
		f->output[i].context.next = i + 1 < (int)outputs ? &f->output[i + 1].context : NULL;
	f->core.data.first_output = outputs ? &f->output[0] : NULL;

	uint32_t encoders = 0;
	for (int i = 0; i < RP_SLOTS; i++) {
		f->encoder[i].info.type = (c->encoder_audio & (1u << i)) ? OBS_ENCODER_AUDIO : OBS_ENCODER_VIDEO;
		f->encoder_bound[i] = rp_video(c->encoder_mix[i]);
		f->encoder_refs[i] = (c->encoder_no_ref & (1u << i)) ? 0 : 1;
		if (c->encoder_mix[i] != -3)
			encoders = (uint32_t)i + 1;
	}
	for (int i = 0; i < RP_SLOTS; i++)
		f->encoder[i].context.next = i + 1 < (int)encoders ? &f->encoder[i + 1].context : NULL;
	f->core.data.first_encoder = encoders ? &f->encoder[0] : NULL;

	rp_mutant = 0;
	rp_put("arm");
}

/* An armed fixture with nothing in it, for the modules that call these
 * helpers from their own sequence (#6469): no mix to collect, no canvas,
 * output or encoder to look at, so a reset over it runs its steps and
 * nothing else. */
void oracle_rp_arm_empty(void);
void oracle_rp_arm_empty(void)
{
	oracle_rp_arm(&(struct rp_case){0});
}

/* The reset's own walkers over the core's lists (#6469): the starting gate
 * asks every listed output whether it is starting, and the unbind step asks
 * every listed encoder what video it holds. This arm leaves both lists empty,
 * so each walk is the lock, the read and the unlock and no object is asked
 * anything — the `obs-output` adapters in this link record their loads
 * through the probe's own trace, which only exists inside
 * `oracle_output_starting_check()`. */
void oracle_rp_arm_no_outputs(void);
void oracle_rp_arm_no_outputs(void)
{
	struct rp_case c = {0};
	for (int i = 0; i < RP_SLOTS; i++) {
		c.output_video[i] = -3;
		c.encoder_mix[i] = -3;
	}
	oracle_rp_arm(&c);
}

void oracle_rp_free(void);
void oracle_rp_free(void)
{
	oracle_rp_arm(&(struct rp_case){0});
	struct rp_fixture *f = rp_current;
	pthread_mutex_destroy(&f->core.video.reset_mutex);
	pthread_mutex_destroy(&f->core.video.mixes_mutex);
	pthread_mutex_destroy(&f->core.data.canvases_mutex);
	pthread_mutex_destroy(&f->core.data.outputs_mutex);
	pthread_mutex_destroy(&f->core.data.encoders_mutex);
	free(f);
	rp_current = NULL;
	obs = NULL;
}

/* What the reset itself does between collecting the mixes and repointing:
 * every canvas gets its new mix (or none, for a view). The shims never do
 * this — the reset caller does — so both runs call it at the same point. */
void oracle_rp_reset_canvases(void);
void oracle_rp_reset_canvases(void)
{
	struct rp_fixture *f = rp_f();
	for (int i = 0; i < RP_SLOTS && (uint32_t)i < f->c.canvases; i++) {
		int32_t mix = f->c.canvas_new[i];
		if (mix >= 0 && mix < RP_SLOTS) {
			f->new_mix[mix].video = rp_slot(&f->new_video[mix]);
			f->canvas[i].mix = &f->new_mix[mix];
		} else {
			f->canvas[i].mix = NULL;
		}
	}
}

const char *oracle_rp_trace(void);
const char *oracle_rp_trace(void)
{
	return rp_f() ? rp_f()->log : "";
}

bool oracle_rp_overflowed(void);
bool oracle_rp_overflowed(void)
{
	return rp_f() && rp_f()->overflow;
}

void oracle_rp_log_starting(bool starting);
void oracle_rp_log_starting(bool starting)
{
	rp_put("|starting=");
	rp_put(starting ? "yes" : "no");
}

/* --- the doubles both sides reach --- */

obs_canvas_t *oracle_rp_canvas_get_ref(obs_canvas_t *canvas);
obs_canvas_t *oracle_rp_canvas_get_ref(obs_canvas_t *canvas)
{
	struct rp_fixture *f = rp_f();
	if (!canvas)
		return NULL;
	rp_put("ref");
	for (int i = 0; i < RP_SLOTS; i++) {
		if (canvas == &f->canvas[i]) {
			rp_put_canvas(canvas);
			if (rp_mutant == 1)
				f->canvas_refs[i]++;
			return canvas;
		}
	}
	return canvas;
}

video_t *oracle_rp_canvas_get_video(const obs_canvas_t *canvas);
video_t *oracle_rp_canvas_get_video(const obs_canvas_t *canvas)
{
	rp_put("video");
	rp_put_canvas(canvas);
	struct rp_fixture *f = rp_f();
	for (int i = 0; i < RP_SLOTS; i++) {
		if (canvas == &f->canvas[i]) {
			if (rp_mutant == 3) {
				rp_put("=null");
				return NULL;
			}
			rp_put("=");
			rp_put_video(f->canvas[i].mix ? f->canvas[i].mix->video : NULL);
			return f->canvas[i].mix ? f->canvas[i].mix->video : NULL;
		}
	}
	return NULL;
}

void oracle_rp_canvas_release(obs_canvas_t *canvas);
void oracle_rp_canvas_release(obs_canvas_t *canvas)
{
	struct rp_fixture *f = rp_f();
	rp_put("unref");
	rp_put_canvas(canvas);
	for (int i = 0; i < RP_SLOTS; i++) {
		if (canvas == &f->canvas[i])
			f->canvas_refs[i]--;
	}
}

obs_encoder_t *oracle_rp_encoder_get_ref(obs_encoder_t *encoder);
obs_encoder_t *oracle_rp_encoder_get_ref(obs_encoder_t *encoder)
{
	struct rp_fixture *f = rp_f();
	rp_put("getref");
	rp_put_encoder(encoder);
	for (int i = 0; i < RP_SLOTS; i++) {
		if (encoder == &f->encoder[i]) {
			if (!f->encoder_refs[i]) {
				rp_put("=null");
				return NULL;
			}
			f->encoder_refs[i]++;
			return encoder;
		}
	}
	return encoder;
}

video_t *oracle_rp_encoder_unbind_video(obs_encoder_t *encoder, video_t *const *videos, size_t num);
video_t *oracle_rp_encoder_unbind_video(obs_encoder_t *encoder, video_t *const *videos, size_t num)
{
	struct rp_fixture *f = rp_f();
	rp_put("unbind");
	rp_put_encoder(encoder);
	video_t *held = NULL;
	int slot = -1;
	for (int i = 0; i < RP_SLOTS; i++) {
		if (encoder == &f->encoder[i]) {
			slot = i;
			held = f->encoder_bound[i];
		}
	}
	for (size_t i = 0; i < num; i++) {
		if (videos[i] == held) {
			rp_put("=");
			rp_put_video(held);
			if (rp_mutant == 2 || (slot >= 0 && (f->c.encoder_unbind_none & (1u << slot))))
				return NULL;
			return held;
		}
	}
	rp_put("=null");
	return NULL;
}

void oracle_rp_encoder_release(obs_encoder_t *encoder);
void oracle_rp_encoder_release(obs_encoder_t *encoder)
{
	struct rp_fixture *f = rp_f();
	rp_put("putref");
	rp_put_encoder(encoder);
	for (int i = 0; i < RP_SLOTS; i++) {
		if (encoder == &f->encoder[i])
			f->encoder_refs[i]--;
	}
}

void oracle_rp_encoder_rebind_video(obs_encoder_t *encoder, video_t *video);
void oracle_rp_encoder_rebind_video(obs_encoder_t *encoder, video_t *video)
{
	struct rp_fixture *f = rp_f();
	rp_put("rebind");
	rp_put_encoder(encoder);
	rp_put("=");
	rp_put_video(video);
	for (int i = 0; i < RP_SLOTS; i++) {
		if (encoder == &f->encoder[i])
			f->encoder_bound[i] = video;
	}
}

bool oracle_rp_output_starting(const struct obs_output *output);
bool oracle_rp_output_starting(const struct obs_output *output)
{
	struct rp_fixture *f = rp_f();
	rp_put("starting");
	rp_put_output(output);
	for (int i = 0; i < RP_SLOTS; i++) {
		if (output == &f->output[i]) {
			rp_put("=");
			rp_put(f->output_starting[i] ? "yes" : "no");
			return f->output_starting[i];
		}
	}
	return false;
}

/* --- the original C, with its libobs calls renamed to the doubles --- */

#define obs_canvas_get_ref oracle_rp_canvas_get_ref
#define obs_canvas_get_video oracle_rp_canvas_get_video
#define obs_canvas_release oracle_rp_canvas_release
#define obs_encoder_get_ref oracle_rp_encoder_get_ref
#define obs_encoder_unbind_video oracle_rp_encoder_unbind_video
#define obs_encoder_release oracle_rp_encoder_release
#define obs_encoder_rebind_video oracle_rp_encoder_rebind_video
#define obs_output_starting oracle_rp_output_starting
/* The entry points are exported by the Rust port too; the oracle keeps its
 * own copies under these names. obs-video-reset-repoint.h is read above,
 * before the names are renamed, so restate its six prototypes under the
 * oracle names: the include below finds the guard set and declares none. */
void oracle_rp_collect_mix_videos(struct freed_video **out, size_t *out_num);
void oracle_rp_repoint_outputs(struct freed_video *freed, size_t num);
void oracle_rp_unbind_encoders(const struct freed_video *freed, size_t num, struct unbound_encoder **out,
			       size_t *out_num);
void oracle_rp_rebind_encoders(struct unbound_encoder *unbound, size_t num);
bool oracle_rp_outputs_starting(void);
void oracle_rp_release_freed_videos(struct freed_video *freed, size_t num);
#define collect_mix_videos oracle_rp_collect_mix_videos
#define repoint_outputs oracle_rp_repoint_outputs
#define unbind_encoders oracle_rp_unbind_encoders
#define rebind_encoders oracle_rp_rebind_encoders
#define outputs_starting oracle_rp_outputs_starting
#define release_freed_videos oracle_rp_release_freed_videos
#include "libobs/obs-video-reset-repoint.c.h"
#undef release_freed_videos
#undef outputs_starting
#undef rebind_encoders
#undef unbind_encoders
#undef repoint_outputs
#undef collect_mix_videos
#undef obs_output_starting
#undef obs_encoder_rebind_video
#undef obs_encoder_release
#undef obs_encoder_unbind_video
#undef obs_encoder_get_ref
#undef obs_canvas_release
#undef obs_canvas_get_video
#undef obs_canvas_get_ref

/* --- the C side of each probe, and the state both sides log --- */

void oracle_rp_log_freed(const void *const *videos, const void *const *canvases, size_t num);
void oracle_rp_log_freed(const void *const *videos, const void *const *canvases, size_t num)
{
	rp_put("|freed");
	for (size_t i = 0; i < num; i++) {
		rp_put(" ");
		rp_put_video(videos[i]);
		rp_put("/");
		rp_put_canvas(canvases[i]);
	}
}

void oracle_rp_log_unbound(const void *const *encoders, const void *const *canvases, size_t num);
void oracle_rp_log_unbound(const void *const *encoders, const void *const *canvases, size_t num)
{
	rp_put("|unbound");
	for (size_t i = 0; i < num; i++) {
		rp_put(" ");
		rp_put_encoder(encoders[i]);
		rp_put("/");
		rp_put_canvas(canvases[i]);
	}
}

/* The fixture after the run: output videos, encoder bindings and the
 * reference counts, which show whether every taken reference came back. */
void oracle_rp_log_state(void);
void oracle_rp_log_state(void)
{
	struct rp_fixture *f = rp_f();
	rp_put("|outputs");
	for (int i = 0; i < RP_SLOTS; i++) {
		if (f->c.output_video[i] == -3)
			continue;
		rp_put(" ");
		rp_put_output(&f->output[i]);
		rp_put("=");
		rp_put_video(f->output[i].video);
	}
	rp_put("|bindings");
	for (int i = 0; i < RP_SLOTS; i++) {
		if (f->c.encoder_mix[i] == -3)
			continue;
		rp_put(" ");
		rp_put_encoder(&f->encoder[i]);
		rp_put("=");
		rp_put_video(f->encoder_bound[i]);
	}
	rp_put("|refs");
	for (int i = 0; i < RP_SLOTS; i++) {
		if ((uint32_t)i >= f->c.canvases)
			continue;
		rp_put(" c");
		rp_put_i(i);
		rp_put("=");
		rp_put_i(f->canvas_refs[i]);
	}
	rp_put("|erefs");
	for (int i = 0; i < RP_SLOTS; i++) {
		if (f->c.encoder_mix[i] == -3)
			continue;
		rp_put(" e");
		rp_put_i(i);
		rp_put("=");
		rp_put_i(f->encoder_refs[i]);
	}
}

/* What one probe produces; the Rust test mirrors it through the shim. */
struct rp_result {
	uint32_t freed_count;
	int32_t freed_video[RP_SLOTS];
	int32_t freed_canvas[RP_SLOTS];
	uint32_t unbound_count;
	int32_t unbound_encoder[RP_SLOTS];
	int32_t unbound_canvas[RP_SLOTS];
	bool starting;
	char trace[RP_LOG];
};

static int32_t rp_index_of_video(const video_t *video)
{
	struct rp_fixture *f = rp_f();
	if (!video)
		return -1;
	if (video == rp_slot(&f->foreign))
		return -2;
	for (int i = 0; i < RP_SLOTS; i++) {
		if (video == rp_slot(&f->video[i]))
			return i;
	}
	for (int i = 0; i < RP_SLOTS; i++) {
		if (video == rp_slot(&f->new_video[i]))
			return 10 + i;
	}
	return -3;
}

static int32_t rp_index_of_canvas(const obs_canvas_t *canvas)
{
	struct rp_fixture *f = rp_f();
	if (!canvas)
		return -1;
	for (int i = 0; i < RP_SLOTS; i++) {
		if (canvas == &f->canvas[i])
			return i;
	}
	return -3;
}

static int32_t rp_index_of_encoder(const obs_encoder_t *encoder)
{
	struct rp_fixture *f = rp_f();
	if (!encoder)
		return -1;
	for (int i = 0; i < RP_SLOTS; i++) {
		if (encoder == &f->encoder[i])
			return i;
	}
	return -3;
}

int32_t oracle_rp_index_of_video(const void *video);
int32_t oracle_rp_index_of_video(const void *video)
{
	return rp_index_of_video(video);
}

int32_t oracle_rp_index_of_canvas(const void *canvas);
int32_t oracle_rp_index_of_canvas(const void *canvas)
{
	return rp_index_of_canvas(canvas);
}

int32_t oracle_rp_index_of_encoder(const void *encoder);
int32_t oracle_rp_index_of_encoder(const void *encoder)
{
	return rp_index_of_encoder(encoder);
}

/* The accessors the Rust `Videos` implementation needs. */
size_t oracle_rp_mix_count(void);
size_t oracle_rp_mix_count(void)
{
	return obs->video.mixes.num;
}

void *oracle_rp_mix_video(size_t index);
void *oracle_rp_mix_video(size_t index)
{
	return obs_video_reset_repoint_mix_video(index);
}

void *oracle_rp_canvas_first(void);
void *oracle_rp_canvas_first(void)
{
	return obs->data.canvases;
}

void *oracle_rp_canvas_next(void *canvas);
void *oracle_rp_canvas_next(void *canvas)
{
	return ((struct obs_context_data *)canvas)->hh_uuid.next;
}

void *oracle_rp_canvas_mix_video(void *canvas);
void *oracle_rp_canvas_mix_video(void *canvas)
{
	return obs_video_reset_repoint_canvas_mix_video(canvas);
}

void *oracle_rp_output_first(void);
void *oracle_rp_output_first(void)
{
	return obs_video_reset_repoint_output_first();
}

void *oracle_rp_output_next(void *output);
void *oracle_rp_output_next(void *output)
{
	return obs_video_reset_repoint_output_next(output);
}

void *oracle_rp_output_video(void *output);
void *oracle_rp_output_video(void *output)
{
	return obs_video_reset_repoint_output_video(output);
}

void oracle_rp_output_set_video(void *output, void *video);
void oracle_rp_output_set_video(void *output, void *video)
{
	obs_video_reset_repoint_output_set_video(output, video);
}

void *oracle_rp_encoder_first(void);
void *oracle_rp_encoder_first(void)
{
	return obs_video_reset_repoint_encoder_first();
}

void *oracle_rp_encoder_next(void *encoder);
void *oracle_rp_encoder_next(void *encoder)
{
	return obs_video_reset_repoint_encoder_next(encoder);
}

bool oracle_rp_encoder_is_video(void *encoder);
bool oracle_rp_encoder_is_video(void *encoder)
{
	return obs_video_reset_repoint_encoder_is_video(encoder);
}

/* Steps, so the Rust shim can run the same chain: 0 collect, 1 repoint,
 * 2 unbind, 3 rebind, 4 outputs_starting, 5 release. The C side runs the
 * whole chain up to the step, as the caller in obs_reset_video() does. */
void oracle_rp_run(const struct rp_case *c, int step, int mutant, struct rp_result *out);
void oracle_rp_run(const struct rp_case *c, int step, int mutant, struct rp_result *out)
{
	memset(out, 0, sizeof(*out));
	oracle_rp_arm(c);
	rp_mutant = mutant;

	struct freed_video *freed = NULL;
	size_t num = 0;
	oracle_rp_collect_mix_videos(&freed, &num);
	for (size_t i = 0; i < num; i++) {
		out->freed_video[i] = rp_index_of_video(freed[i].video);
		out->freed_canvas[i] = rp_index_of_canvas(freed[i].canvas);
	}
	out->freed_count = (uint32_t)num;
	const void *videos[RP_SLOTS];
	const void *canvases[RP_SLOTS];
	for (size_t i = 0; i < num; i++) {
		videos[i] = freed[i].video;
		canvases[i] = freed[i].canvas;
	}
	oracle_rp_log_freed(videos, canvases, num);

	oracle_rp_reset_canvases();
	if (step >= 1)
		oracle_rp_repoint_outputs(freed, num);

	struct unbound_encoder *unbound = NULL;
	size_t unbound_num = 0;
	if (step >= 2) {
		oracle_rp_unbind_encoders(freed, num, &unbound, &unbound_num);
		for (size_t i = 0; i < unbound_num; i++) {
			out->unbound_encoder[i] = rp_index_of_encoder(unbound[i].encoder);
			out->unbound_canvas[i] = rp_index_of_canvas(unbound[i].canvas);
		}
		out->unbound_count = (uint32_t)unbound_num;
		for (size_t i = 0; i < unbound_num; i++) {
			videos[i] = unbound[i].encoder;
			canvases[i] = unbound[i].canvas;
		}
		oracle_rp_log_unbound(videos, canvases, unbound_num);
	}

	if (step >= 3)
		oracle_rp_rebind_encoders(unbound, unbound_num);
	else if (step == 2) {
		/* The caller owns the array until the rebind; free it here so the
		 * Rust side, which drops it, leaks the same nothing. */
		bfree(unbound);
	}

	if (step >= 4) {
		out->starting = oracle_rp_outputs_starting();
		rp_put("|starting=");
		rp_put(out->starting ? "yes" : "no");
	}

	if (step >= 5)
		oracle_rp_release_freed_videos(freed, num);
	else
		bfree(freed);

	oracle_rp_log_state();
	memcpy(out->trace, oracle_rp_trace(), strlen(oracle_rp_trace()) + 1);
}
