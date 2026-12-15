/* Test-only oracle: the original libobs/obs-win-crash-handler-text.c.h,
 * unmodified, with its five functions renamed to oracle_* so they can link
 * next to the Rust shims. Its dstr calls are renamed to the C dstr oracle
 * (oracle/dstr.c and oracle/dstr_libc.c, the same renames), so the text is
 * formatted by the original util/dstr.c and util/dstr-libc.c, not by their
 * Rust ports; dstr_cat(), an inline of util/dstr.h, reaches
 * oracle_dstr_ncat() through them. It takes no Windows type, so it builds on
 * every host. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define obs_win_crash_handler_header oracle_obs_win_crash_handler_header
#define obs_win_crash_handler_thread_banner oracle_obs_win_crash_handler_thread_banner
#define obs_win_crash_handler_frame oracle_obs_win_crash_handler_frame
#define obs_win_crash_handler_module_line oracle_obs_win_crash_handler_module_line
#define obs_win_crash_handler_module_list_header oracle_obs_win_crash_handler_module_list_header

#define dstr_catf oracle_dstr_catf
#define dstr_ncat oracle_dstr_ncat

#include "obs-win-crash-handler-text.c.h"

#undef dstr_ncat
#undef dstr_catf
#undef obs_win_crash_handler_module_list_header
#undef obs_win_crash_handler_module_line
#undef obs_win_crash_handler_frame
#undef obs_win_crash_handler_thread_banner
#undef obs_win_crash_handler_header
