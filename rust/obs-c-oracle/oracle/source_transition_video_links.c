/* Test-only link stand-in: obs_source_get_color_space() under libobs's own
 * name, for the test binaries that link the obs-source-seam shims without
 * libobs.
 *
 * The transition video render shims
 * (rust/obs-source-seam/src/ffi/source_transition_video.rs) export the four
 * obs_transition_video_* functions, whose libobs calls name these. The
 * MSVC, MinGW and macOS linkers want every symbol an object names
 * resolved, used or not, so obs-tests-core needs a definition; libobs has
 * the real ones. The texrender calls, gs_get_color_space(),
 * obs_source_video_render(), obs_source_active()
 * (the obs-source Rust export) and the reference calls already have
 * theirs. Blend-state push/pop, gs_blend_function(), gs_clear(),
 * gs_ortho(), gs_matrix_push(), gs_matrix_mul() and gs_matrix_pop() now come
 * from the real obs-graphics shims.
 *
 * The tests never reach this: they run the shims with Calls of their own. */

#include "obs.h"

enum gs_color_space obs_source_get_color_space(obs_source_t *source, size_t count,
					       const enum gs_color_space *preferred_spaces)
{
	UNUSED_PARAMETER(source);
	UNUSED_PARAMETER(count);
	UNUSED_PARAMETER(preferred_spaces);
	return GS_CS_SRGB;
}
