/* Real private-layout adapter for standalone Rust archive consumers.
 *
 * The fields adapter calls the flag readers, whose definitions live in the
 * support header (the production core-output unity group defines them later
 * in its own file), so this translation unit supplies both. */
#include "libobs/obs-output-get-video-conversion-support.c.h"
#include "libobs/obs-output-get-video-conversion-fields.c.h"
