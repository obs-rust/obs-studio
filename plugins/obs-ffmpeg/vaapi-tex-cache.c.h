// SPDX-License-Identifier: GPL-2.0-or-later

#include "plugins/obs-ffmpeg/build/obs-ffmpeg-vaapi-tex-cache.pch.h"

void vaapi_tex_cache_init(struct vaapi_tex_cache *cache, vaapi_tex_release_fn release, void *param)
{
	memset(cache, 0, sizeof(*cache));
	cache->release = release;
	cache->param = param;
}

const struct vaapi_tex_cache_entry *vaapi_tex_cache_get(struct vaapi_tex_cache *cache,
							 const struct vaapi_tex_cache_key *key)
{
	UNUSED_PARAMETER(cache);
	UNUSED_PARAMETER(key);
	return NULL;
}

const struct vaapi_tex_cache_entry *vaapi_tex_cache_put(struct vaapi_tex_cache *cache,
							 const struct vaapi_tex_cache_key *key, void *const *textures,
							 uint32_t num_textures)
{
	UNUSED_PARAMETER(cache);
	UNUSED_PARAMETER(key);
	UNUSED_PARAMETER(textures);
	UNUSED_PARAMETER(num_textures);
	return NULL;
}

void vaapi_tex_cache_clear(struct vaapi_tex_cache *cache)
{
	UNUSED_PARAMETER(cache);
}
