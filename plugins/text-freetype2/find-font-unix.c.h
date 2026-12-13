/*
Copyright (C) 2014 by Leonhard Oelke <leonhard@in-verted.de>

This program is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, either version 2 of the License, or
(at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with this program.  If not, see <http://www.gnu.org/licenses/>.
*/
#include "plugins/text-freetype2/build/text-freetype2-nix.pch.h"

void free_os_font_list(void) {}

static pthread_mutex_t prewarm_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_t prewarm_thread;
static bool prewarm_started = false;
static bool prewarm_joined = false;
static bool prewarm_ok = false;

static void *prewarm_thread_main(void *unused)
{
	UNUSED_PARAMETER(unused);
	/* Loads the config and scans the font cache: 100s of ms on a cold cache.
	 * Not FcInit(): when a config is already current it keeps a reference
	 * it never drops, so FcFini() can't free that config (#6649). */
	FcConfig *config = FcConfigReference(NULL);
	if (!config)
		return NULL;
	FcConfigDestroy(config);
	return (void *)1;
}

void font_prewarm_start(void)
{
	pthread_mutex_lock(&prewarm_mutex);
	if (!prewarm_started) {
		prewarm_started = pthread_create(&prewarm_thread, NULL, prewarm_thread_main, NULL) == 0;
		if (!prewarm_started)
			prewarm_joined = true; /* no thread: the first lookup initializes */
	}
	pthread_mutex_unlock(&prewarm_mutex);
}

bool font_prewarm_wait(void)
{
	pthread_mutex_lock(&prewarm_mutex);
	if (prewarm_started && !prewarm_joined) {
		void *ret = NULL;
		pthread_join(prewarm_thread, &ret);
		prewarm_ok = ret != NULL;
		prewarm_joined = true;
	} else if (!prewarm_started) {
		prewarm_ok = true; /* never started: nothing to wait on */
	}
	bool ok = prewarm_ok;
	pthread_mutex_unlock(&prewarm_mutex);
	return ok;
}

void load_bundled_fonts(const char *dir)
{
	if (!dir)
		return;
	if (!FcConfigAppFontAddDir(NULL, (const FcChar8 *)dir))
		blog(LOG_WARNING, "FT2-text: could not add the bundled fonts in '%s'", dir);
}

bool load_cached_os_font_list(void)
{
	return true;
}

void load_os_font_list(void) {}

const char *get_font_path(const char *family, uint16_t size, const char *style, uint32_t flags, FT_Long *idx)
{
	bool bold = !!(flags & OBS_FONT_BOLD);
	bool italic = !!(flags & OBS_FONT_ITALIC);
	FcPattern *pattern = FcPatternCreate();
	FcPattern *match = NULL;
	bool success = false;
	FcResult match_result;

	/* somewhat of a cheap hack */
	static __thread char result[512];

	FcPatternAddString(pattern, FC_FAMILY, (const FcChar8 *)family);
	FcPatternAddString(pattern, FC_STYLE, (const FcChar8 *)style);
	FcPatternAddInteger(pattern, FC_WEIGHT, bold ? FC_WEIGHT_BOLD : FC_WEIGHT_REGULAR);
	FcPatternAddInteger(pattern, FC_SLANT, italic ? FC_SLANT_ITALIC : FC_SLANT_ROMAN);
	FcPatternAddDouble(pattern, FC_SIZE, (double)size);

	FcConfigSubstitute(NULL, pattern, FcMatchPattern);
	FcDefaultSubstitute(pattern);

	match = FcFontMatch(NULL, pattern, &match_result);
	if (match) {
		FcChar8 *path = FcPatternFormat(match, (const FcChar8 *)"%{file}");
		strncpy(result, (char *)path, 511);
		FcStrFree(path);

		int fc_index = 0;
		FcPatternGetInteger(match, FC_INDEX, 0, &fc_index);
		*idx = (FT_Long)fc_index;

		FcPatternDestroy(match);
		success = true;
	} else {
		blog(LOG_WARNING, "no matching font for '%s' found", family);
	}

	FcPatternDestroy(pattern);
	return success ? &result[0] : NULL;
}
