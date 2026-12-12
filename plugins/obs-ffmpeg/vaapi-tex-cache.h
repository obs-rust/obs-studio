// SPDX-License-Identifier: GPL-2.0-or-later

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* The textures the VAAPI texture encoder imports from each VA surface's
 * DMA-BUF export, kept so a frame does not export and import (EGLImage) the
 * same pool surface again (#6572). The policy is kept free of libva and of
 * the graphics API so it can be tested on its own: a texture is an opaque
 * handle and release is the caller's callback.
 *
 * An entry is keyed by the surface and its geometry and format; a lookup
 * whose surface is cached under another key releases the stale textures.
 * Not thread-safe: the caller holds the graphics lock. */

#define VAAPI_TEX_CACHE_MAX_PLANES 4
#define VAAPI_TEX_CACHE_MAX_ENTRIES 64

struct vaapi_tex_cache_key {
	uint32_t surface;
	uint32_t width;
	uint32_t height;
	uint32_t format;
};

struct vaapi_tex_cache_entry {
	struct vaapi_tex_cache_key key;
	void *textures[VAAPI_TEX_CACHE_MAX_PLANES];
	uint32_t num_textures;
};

typedef void (*vaapi_tex_release_fn)(void *texture, void *param);

struct vaapi_tex_cache {
	struct vaapi_tex_cache_entry entries[VAAPI_TEX_CACHE_MAX_ENTRIES];
	size_t count;
	vaapi_tex_release_fn release;
	void *param;
};

void vaapi_tex_cache_init(struct vaapi_tex_cache *cache, vaapi_tex_release_fn release, void *param);
/* The entry for key, or NULL. A stale entry for key's surface is released. */
const struct vaapi_tex_cache_entry *vaapi_tex_cache_get(struct vaapi_tex_cache *cache,
							 const struct vaapi_tex_cache_key *key);
/* Keep textures for key (taking ownership); a full cache releases its oldest
 * entry first. Returns the kept entry. */
const struct vaapi_tex_cache_entry *vaapi_tex_cache_put(struct vaapi_tex_cache *cache,
							 const struct vaapi_tex_cache_key *key, void *const *textures,
							 uint32_t num_textures);
/* Release every entry (teardown). */
void vaapi_tex_cache_clear(struct vaapi_tex_cache *cache);
