#include "libobs/build/libobs.pch.h"

/* obs-source.c.h's source_render() is static there; this extraction reaches
 * it through its hidden wrapper (no EXPORT), under the original name, scoped
 * to this file. */
void obs_source_default_render_source_render(obs_source_t *source, gs_effect_t *effect);
#define source_render obs_source_default_render_source_render

void obs_source_default_render(obs_source_t *source)
{
	if (source->context.data) {
		gs_effect_t *effect = obs->video.default_effect;
		gs_technique_t *tech = gs_effect_get_technique(effect, "Draw");
		size_t passes, i;

		passes = gs_technique_begin(tech);
		for (i = 0; i < passes; i++) {
			gs_technique_begin_pass(tech, i);
			source_render(source, effect);
			gs_technique_end_pass(tech);
		}
		gs_technique_end(tech);
	}
}

#undef source_render
