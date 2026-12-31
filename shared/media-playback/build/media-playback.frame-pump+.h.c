/* Unity group (BUILD.md): the original C frame pump of the media and the
 * preload cache's decode. The C backend and the reference build it; the
 * hybrid build links rust/obs-media-playback in its place (#7691). */

#include "shared/media-playback/build/media-playback-frame-pump.pch.h"

#include "shared/media-playback/media-playback/frame-pump.c.h"
