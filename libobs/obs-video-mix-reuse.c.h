#include "libobs/build/libobs-ported-video-mix-reuse.pch.h"

/* mix_reuse_key() and can_reuse_mix_texture(), moved out of obs-video.c.h
 * byte for byte (#7283). They stay static; obs_video_can_reuse_mix_texture()
 * below is the non-static entry obs-video.c.h calls, declared in
 * obs-video-mix-reuse.h and private to libobs. */

static inline struct obs_video_mix_reuse_key mix_reuse_key(const struct obs_core_video_mix *mix)
{
	struct obs_video_mix_reuse_key key = {
		.view = (uintptr_t)mix->view,
		.render_space = (int)mix->render_space,
		.base_width = mix->ovi.base_width,
		.base_height = mix->ovi.base_height,
		.rendered = os_atomic_load_bool(&mix->texture_rendered),
	};
	return key;
}

static inline bool can_reuse_mix_texture(const struct obs_core_video_mix *mix, size_t *idx)
{
	const struct obs_video_mix_reuse_key key = mix_reuse_key(mix);

	for (size_t i = 0, num = obs->video.mixes.num; i < num; i++) {
		const struct obs_core_video_mix *other = obs->video.mixes.array[i];
		if (other == mix)
			break;

		const struct obs_video_mix_reuse_key other_key = mix_reuse_key(other);
		if (!obs_video_mix_reuse_match(&other_key, &key))
			continue;

		*idx = i;
		return true;
	}

	return false;
}

bool obs_video_can_reuse_mix_texture(const struct obs_core_video_mix *mix, size_t *idx)
{
	return can_reuse_mix_texture(mix, idx);
}
