/* Unity group (BUILD.md): the original C playback cursor of the preload
 * cache. The C backend and the reference build it; the hybrid build links
 * rust/obs-media-playback in its place (#7691). */

#include "shared/media-playback/build/media-playback-cursor.pch.h"

#include "shared/media-playback/media-playback/cursor.c.h"
