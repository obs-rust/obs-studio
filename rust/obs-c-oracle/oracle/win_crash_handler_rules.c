/* Test-only oracle: the original libobs/obs-win-crash-handler-rules.c.h with
 * its three functions renamed oracle_*, so they can link next to the Rust
 * shims. The rules take no Windows type, so every host builds them.
 *
 * The crash report rules they call are renamed too, so the differential test
 * compares C with C: the report oracle (oracle/win_crash_report.c) holds
 * them. Both sets are renamed before any header is included, so the
 * declarations in obs-win-crash-handler-rules.h and obs-win-crash-report.h
 * follow. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define obs_win_crash_report_is_crashed oracle_obs_win_crash_report_is_crashed
#define obs_win_crash_report_in_pass oracle_obs_win_crash_report_in_pass
#define obs_win_crash_report_other_process oracle_obs_win_crash_report_other_process
#define obs_win_crash_report_mask_address oracle_obs_win_crash_report_mask_address
#define obs_win_crash_report_mask_param oracle_obs_win_crash_report_mask_param
#define obs_win_crash_report_pass_on oracle_obs_win_crash_report_pass_on

#define obs_win_crash_handler_pass_on oracle_obs_win_crash_handler_pass_on
#define obs_win_crash_handler_thread_trace oracle_obs_win_crash_handler_thread_trace
#define obs_win_crash_handler_mask_frame oracle_obs_win_crash_handler_mask_frame

#include "obs-win-crash-handler-rules.c.h"

#undef obs_win_crash_handler_mask_frame
#undef obs_win_crash_handler_thread_trace
#undef obs_win_crash_handler_pass_on

#undef obs_win_crash_report_pass_on
#undef obs_win_crash_report_mask_param
#undef obs_win_crash_report_mask_address
#undef obs_win_crash_report_other_process
#undef obs_win_crash_report_in_pass
#undef obs_win_crash_report_is_crashed
