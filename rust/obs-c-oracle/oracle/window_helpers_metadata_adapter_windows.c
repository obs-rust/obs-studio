/* Test-only oracle: the hybrid adapter, in its own translation unit. The
 * oracle's window_helpers_metadata_windows.c includes the unchanged C unit,
 * whose static kernel32/open_process pair must not collide with this copy. */

#include "util/windows/window-helpers-metadata-adapter.c.h"
