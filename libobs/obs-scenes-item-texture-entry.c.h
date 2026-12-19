#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_item_texture_run(), which the static
 * render_item_texture() of obs-scenes-item-texture-fields.c.h calls: the
 * original static of obs-scenes-item-texture.c.h, later in this group
 * (#7308), over a plan holding the fields the hybrid passes (the original
 * reads no other). The hybrid's is the Rust one. */
void obs_scene_item_texture_run(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension,
				int technique, float multiplier, int blend_row);

static void render_item_texture(struct obs_scene_item *item, const struct obs_scene_render_item_plan *plan);

void obs_scene_item_texture_run(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension,
				int technique, float multiplier, int blend_row)
{
	const struct obs_scene_render_item_plan plan = {
		.blend_row = blend_row,
		.technique = technique,
		.effect =
			{
				.effect = effect,
				.point_sampler = point_sampler,
				.base_dimension = base_dimension,
			},
		.multiplier = multiplier,
	};
	render_item_texture(item, &plan);
}
