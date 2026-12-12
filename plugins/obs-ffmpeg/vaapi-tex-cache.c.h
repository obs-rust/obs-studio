// SPDX-License-Identifier: GPL-2.0-or-later

#include "plugins/obs-ffmpeg/build/obs-ffmpeg-vaapi-tex-cache.pch.h"

void vaapi_tex_cache_init(struct vaapi_tex_cache *cache, vaapi_tex_release_fn release, void *param)
{
	memset(cache, 0, sizeof(*cache));
	cache->release = release;
	cache->param = param;
}

static void release_entry(struct vaapi_tex_cache *cache, struct vaapi_tex_cache_entry *entry)
{
	for (uint32_t i = 0; i < entry->num_textures; ++i) {
		if (entry->textures[i] && cache->release)
			cache->release(entry->textures[i], cache->param);
		entry->textures[i] = NULL;
	}
	entry->num_textures = 0;
}

static void remove_at(struct vaapi_tex_cache *cache, size_t idx)
{
	release_entry(cache, &cache->entries[idx]);
	memmove(&cache->entries[idx], &cache->entries[idx + 1], (cache->count - idx - 1) * sizeof(cache->entries[0]));
	cache->count--;
}

static bool key_equal(const struct vaapi_tex_cache_key *a, const struct vaapi_tex_cache_key *b)
{
	return a->surface == b->surface && a->width == b->width && a->height == b->height && a->format == b->format;
}

const struct vaapi_tex_cache_entry *vaapi_tex_cache_get(struct vaapi_tex_cache *cache,
							const struct vaapi_tex_cache_key *key)
{
	for (size_t i = 0; i < cache->count; ++i) {
		if (cache->entries[i].key.surface != key->surface)
			continue;
		if (key_equal(&cache->entries[i].key, key))
			return &cache->entries[i];
		remove_at(cache, i);
		return NULL;
	}
	return NULL;
}

const struct vaapi_tex_cache_entry *vaapi_tex_cache_put(struct vaapi_tex_cache *cache,
							const struct vaapi_tex_cache_key *key, void *const *textures,
							uint32_t num_textures)
{
	if (num_textures > VAAPI_TEX_CACHE_MAX_PLANES)
		num_textures = VAAPI_TEX_CACHE_MAX_PLANES;

	for (size_t i = 0; i < cache->count; ++i) {
		if (cache->entries[i].key.surface == key->surface) {
			remove_at(cache, i);
			break;
		}
	}
	if (cache->count == VAAPI_TEX_CACHE_MAX_ENTRIES)
		remove_at(cache, 0);

	struct vaapi_tex_cache_entry *entry = &cache->entries[cache->count++];
	memset(entry, 0, sizeof(*entry));
	entry->key = *key;
	for (uint32_t i = 0; i < num_textures; ++i)
		entry->textures[i] = textures[i];
	entry->num_textures = num_textures;
	return entry;
}

void vaapi_tex_cache_clear(struct vaapi_tex_cache *cache)
{
	for (size_t i = 0; i < cache->count; ++i)
		release_entry(cache, &cache->entries[i]);
	cache->count = 0;
}
