#include "libobs/build/libobs.pch.h"

/* scene_video_tick(), moved verbatim out of obs-scene.c.h, kept for the C
 * reference (group libobs.ported-scene-video-tick), where
 * obs_scene_video_tick() in obs-scene-video-tick-entry.c.h calls it. The
 * hybrid runs the Rust port (obs-scene::scene_video_tick, #7164) over
 * obs-scene-video-tick-fields.c.h. It defines the scene lock macros of
 * obs-scene.c.h it uses (the same definitions) and drops them after.
 * apply_scene_item_audio_actions() is declared in obs-internal.h. */
#define audio_lock(scene) pthread_mutex_lock(&scene->audio_mutex)
#define video_lock(scene) pthread_mutex_lock(&scene->video_mutex)
#define audio_unlock(scene) pthread_mutex_unlock(&scene->audio_mutex)
#define video_unlock(scene) pthread_mutex_unlock(&scene->video_mutex)

static void scene_video_tick(void *data, float seconds)
{
	struct obs_scene *scene = data;
	struct obs_scene_item *item;

	video_lock(scene);
	item = scene->first_item;
	while (item) {
		if (item->item_render)
			gs_texrender_reset(item->item_render);
		item = item->next;
	}
	video_unlock(scene);

	/* Showing or hiding an item whose source has audio is queued as an
	 * audio action, which the audio thread applies on a sample boundary.
	 * The audio thread only renders the active tree of the output
	 * channels, so a scene that is only showing (the Studio Mode preview,
	 * a projector, the multiview) would keep its items visible forever.
	 * It mixes no audio, so apply its actions now. */
	if (!obs_source_active(scene->source)) {
		audio_lock(scene);
		for (item = scene->first_item; item; item = item->next)
			apply_scene_item_audio_actions(item, NULL, 0, 0);
		audio_unlock(scene);
	}

	UNUSED_PARAMETER(seconds);
}

#undef video_unlock
#undef audio_unlock
#undef video_lock
#undef audio_lock
