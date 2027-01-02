/* Unity group (BUILD.md): the original C of what the media thread asks of
 * FFmpeg when it opens and seeks. The C backend and the reference build it;
 * the hybrid build links rust/obs-media-playback in its place (#7691). */

#include "shared/media-playback/build/media-playback-open-options.pch.h"

#include "shared/media-playback/media-playback/open-options.c.h"
