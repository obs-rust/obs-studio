/* Unity group (BUILD.md): obs_init_graphics() and its two profile names,
 * extracted byte for byte into obs-video-init-graphics.c.h (#7183). The core's
 * video state is reached through the core group's field adapters; this group is
 * the C reference and the Tier 2 rollback, production links the Rust port. */
#include "libobs/build/libobs.pch.h"

#include "libobs/obs-video-init-graphics.c.h"
