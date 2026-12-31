/* Unity group (BUILD.md): the original C order of the preload cache's
 * public lifecycle and send glue. The C backend and the reference build it;
 * the hybrid build links rust/obs-media-playback in its place (#7691). */

#include "shared/media-playback/build/media-playback-cache-life.pch.h"

#include "shared/media-playback/media-playback/cache-life.c.h"
