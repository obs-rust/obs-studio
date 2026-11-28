#include "libobs/build/libobs.pch.h"

/* What obs_source_default_render() reads and draws (the obs-source shim),
 * each one step of the original: the source's data, the core's default
 * effect, its "Draw" technique, the technique and pass begins and ends, and
 * the source's render, which is static in obs-source.c.h and reached
 * through its hidden wrapper. Rust decides which run, and in what order. */

void obs_source_default_render_source_render(obs_source_t *source, gs_effect_t *effect);

bool obs_source_default_render_has_data(const obs_source_t *source);
bool obs_source_default_render_has_data(const obs_source_t *source)
{
	return source->context.data != NULL;
}

gs_effect_t *obs_source_default_render_effect(void);
gs_effect_t *obs_source_default_render_effect(void)
{
	return obs->video.default_effect;
}

gs_technique_t *obs_source_default_render_technique(gs_effect_t *effect);
gs_technique_t *obs_source_default_render_technique(gs_effect_t *effect)
{
	return gs_effect_get_technique(effect, "Draw");
}

size_t obs_source_default_render_begin(gs_technique_t *tech);
size_t obs_source_default_render_begin(gs_technique_t *tech)
{
	return gs_technique_begin(tech);
}

void obs_source_default_render_begin_pass(gs_technique_t *tech, size_t pass);
void obs_source_default_render_begin_pass(gs_technique_t *tech, size_t pass)
{
	gs_technique_begin_pass(tech, pass);
}

void obs_source_default_render_draw(obs_source_t *source, gs_effect_t *effect);
void obs_source_default_render_draw(obs_source_t *source, gs_effect_t *effect)
{
	obs_source_default_render_source_render(source, effect);
}

void obs_source_default_render_end_pass(gs_technique_t *tech);
void obs_source_default_render_end_pass(gs_technique_t *tech)
{
	gs_technique_end_pass(tech);
}

void obs_source_default_render_end(gs_technique_t *tech);
void obs_source_default_render_end(gs_technique_t *tech)
{
	gs_technique_end(tech);
}
