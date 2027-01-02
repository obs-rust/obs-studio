/* Unity group (BUILD.md): the original C loop of the preload cache's
 * thread. The C backend and the reference build it; the hybrid build links
 * rust/obs-media-playback in its place (#7691). */

#include "shared/media-playback/build/media-playback-cache-thread.pch.h"

#include "shared/media-playback/media-playback/cache-thread.c.h"
