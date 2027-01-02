#pragma once

/* Private to libobs. Both startup log implementations use these Windows
 * probes, including the COM product walk tested by test_win_wsc_product_refs. */
const char *get_win_release_id(void);
void obs_windows_log_processor_info(void);
void obs_windows_log_admin_status(void);
void obs_windows_log_security_products(void);
void obs_windows_log_conflicting_software(void);
