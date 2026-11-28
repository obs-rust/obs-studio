/* Tier 3: the unchanged extracted obs_source_default_render()
 * (libobs/obs-source-default-render.c.h), renamed oracle_*, and the
 * production adapters the Rust shim calls
 * (obs-source-default-render-fields.c.h, under their real names, the one
 * definition of each in the test binaries), over the real private layout of
 * a noise-filled source and core.
 *
 * Both compile against the same recording stand-ins for every call they
 * make (the technique lookup, the technique and pass begins and ends, and
 * the source's render): each records what it is given as an index and
 * answers from the case. The source's data and the core's default effect
 * are real fields, the core a private one per thread so this fixture never
 * shares another oracle's global. */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define SDR_EVENTS 24
/* An index for NULL, and for a pointer that is none of the fixture's. */
#define SDR_NULL 0xfe
#define SDR_OTHER 0xff

/* One call on the fixture's source (with data or not) in a core whose
 * default effect is the fixture's or NULL. The technique lookup answers the
 * fixture's technique or NULL; the begin answers `passes`. */
struct sdr_case {
	bool data;
	bool effect;
	bool technique;
	uint8_t noise;
	uint64_t passes;
};

/* What one side did: each call in order as {kind, a, b, c}, and whether
 * every byte of the source and the core is as before. */
struct sdr_result {
	uint32_t events;
	int64_t trace[SDR_EVENTS][4];
	bool untouched;
};

struct sdr_fixture {
	struct obs_source source;
	struct obs_core core;
	char data;
	char effect;
	char technique;
	const struct sdr_case *c;
	struct sdr_result *out;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct sdr_fixture *sdr_current;
static _Thread_local struct obs_core *sdr_core;

static int64_t sdr_index(const void *ptr, const void *mine)
{
	if (!ptr)
		return SDR_NULL;
	return ptr == mine ? 1 : SDR_OTHER;
}

static void sdr_event(int64_t kind, int64_t a, int64_t b, int64_t c)
{
	struct sdr_result *out = sdr_current->out;
	if (out->events < SDR_EVENTS) {
		out->trace[out->events][0] = kind;
		out->trace[out->events][1] = a;
		out->trace[out->events][2] = b;
		out->trace[out->events][3] = c;
	}
	out->events++;
}

/* ------------------------------------------------------------------------- */
/* the stand-ins */

gs_technique_t *sdr_get_technique(const gs_effect_t *effect, const char *name);
gs_technique_t *sdr_get_technique(const gs_effect_t *effect, const char *name)
{
	struct sdr_fixture *f = sdr_current;
	sdr_event('G', sdr_index(effect, &f->effect), name && strcmp(name, "Draw") == 0, 0);
	return f->c->technique ? (gs_technique_t *)&f->technique : NULL;
}

size_t sdr_technique_begin(gs_technique_t *technique);
size_t sdr_technique_begin(gs_technique_t *technique)
{
	struct sdr_fixture *f = sdr_current;
	sdr_event('B', sdr_index(technique, &f->technique), 0, 0);
	return (size_t)f->c->passes;
}

bool sdr_technique_begin_pass(gs_technique_t *technique, size_t pass);
bool sdr_technique_begin_pass(gs_technique_t *technique, size_t pass)
{
	struct sdr_fixture *f = sdr_current;
	sdr_event('b', sdr_index(technique, &f->technique), (int64_t)pass, 0);
	return true;
}

void sdr_source_render(obs_source_t *source, gs_effect_t *effect);
void sdr_source_render(obs_source_t *source, gs_effect_t *effect)
{
	struct sdr_fixture *f = sdr_current;
	sdr_event('R', sdr_index(source, &f->source), sdr_index(effect, &f->effect), 0);
}

void sdr_technique_end_pass(gs_technique_t *technique);
void sdr_technique_end_pass(gs_technique_t *technique)
{
	struct sdr_fixture *f = sdr_current;
	sdr_event('e', sdr_index(technique, &f->technique), 0, 0);
}

void sdr_technique_end(gs_technique_t *technique);
void sdr_technique_end(gs_technique_t *technique)
{
	struct sdr_fixture *f = sdr_current;
	sdr_event('E', sdr_index(technique, &f->technique), 0, 0);
}

/* ------------------------------------------------------------------------- */
/* the original and the production adapters, over the stand-ins */

#define obs sdr_core
#define gs_effect_get_technique sdr_get_technique
#define gs_technique_begin sdr_technique_begin
#define gs_technique_begin_pass sdr_technique_begin_pass
#define gs_technique_end_pass sdr_technique_end_pass
#define gs_technique_end sdr_technique_end
#define obs_source_default_render_source_render sdr_source_render
#define obs_source_default_render oracle_obs_source_default_render
void oracle_obs_source_default_render(obs_source_t *source);
#include "source-default-render.inc"
#undef obs_source_default_render
#include "source_default_render_fields.inc"
#undef obs_source_default_render_source_render
#undef gs_technique_end
#undef gs_technique_end_pass
#undef gs_technique_begin_pass
#undef gs_technique_begin
#undef gs_effect_get_technique
#undef obs

/* ------------------------------------------------------------------------- */
/* the parity run */

typedef void (*sdr_render)(obs_source_t *);

/* The original, for the parity test's other side. */
sdr_render oracle_source_default_render_original(void);
sdr_render oracle_source_default_render_original(void)
{
	return oracle_obs_source_default_render;
}

/* Runs one case through `render` on a fresh noise-filled source and core.
 * False when the fixture could not be built or an adapter does not reach
 * its field. */
bool oracle_source_default_render_run(sdr_render render, const struct sdr_case *c, struct sdr_result *out);
bool oracle_source_default_render_run(sdr_render render, const struct sdr_case *c, struct sdr_result *out)
{
	struct sdr_fixture *f = malloc(sizeof(*f));
	struct obs_source *source_before = malloc(sizeof(f->source));
	struct obs_core *core_before = malloc(sizeof(f->core));
	if (!f || !source_before || !core_before) {
		free(f);
		free(source_before);
		free(core_before);
		return false;
	}
	memset(f, c->noise, sizeof(*f));
	memset(out, 0, sizeof(*out));
	f->c = c;
	f->out = out;
	f->source.context.data = c->data ? &f->data : NULL;
	f->core.video.default_effect = c->effect ? (gs_effect_t *)&f->effect : NULL;
	sdr_current = f;
	sdr_core = &f->core;

	/* The real adapters reach the fields they name. */
	bool valid = obs_source_default_render_has_data(&f->source) == c->data &&
		     obs_source_default_render_effect() == f->core.video.default_effect;
	memcpy(source_before, &f->source, sizeof(f->source));
	memcpy(core_before, &f->core, sizeof(f->core));

	render(&f->source);
	sdr_current = NULL;
	sdr_core = NULL;

	out->untouched = memcmp(source_before, &f->source, sizeof(f->source)) == 0 &&
			 memcmp(core_before, &f->core, sizeof(f->core)) == 0;
	free(core_before);
	free(source_before);
	free(f);
	return valid;
}
