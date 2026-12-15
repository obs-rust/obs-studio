/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "util/dstr.h"

/* The text of obs-win-crash-handler.c's crash report (obs-win-crash-handler-text.c):
 * - write_header(): the unhandled-exception header, date/time, fault address,
 *   libobs version, Windows version and CPU lines;
 * - write_thread_trace(): the thread banner;
 * - walk_stack(): one frame line, with the symbol or without it;
 * - enum_all_modules(): one module line;
 * - write_module_list(): the module-list header.
 *
 * obs-win-crash-handler.c keeps time()/localtime()/strftime(), OBS_VERSION,
 * is_64_bit_windows(), the win_version fields, the module basename choice,
 * symbol resolution, dstr_cat_dstr() and every Win32/DbgHelp/toolhelp call,
 * each at its point. The functions take no Windows type, so this header and
 * its file build on every OS; they append to the caller's dstr and keep no
 * state.
 *
 * A NULL module name or CPU string is written as "(null)", which is what
 * the C's "%s" writes for it; a NULL thread name is written as an empty
 * string, as the C's caller passes.
 *
 * Hidden in libobs: not EXPORT. */

/* Appends the header. `module_name` and `cpu_info` may be NULL. */
void obs_win_crash_handler_header(struct dstr *str, unsigned int exception_code, const char *date_time,
				  uint64_t fault_address, const char *module_name, const char *obs_version,
				  const char *obs_bitness, int win_major, int win_minor, int win_build,
				  const char *release_id, int win_revision, const char *windows_bitness,
				  const char *cpu_info);

/* Appends the thread banner and the frame table's column headings. A NULL
 * `thread_name` is empty; `is_64_bit` selects the build's table. */
void obs_win_crash_handler_thread_banner(struct dstr *str, uint32_t thread_id, const char *thread_name, bool crashed,
					 bool is_64_bit);

/* Appends one frame line. A non-NULL `symbol` writes the symbol and
 * `symbol_offset`; NULL writes the original no-symbol line, with `pc` as the
 * offset. `is_64_bit` selects the build's widths. */
void obs_win_crash_handler_frame(struct dstr *str, bool is_64_bit, uint64_t stack, uint64_t pc, uint64_t arg0,
				 uint64_t arg1, uint64_t arg2, uint64_t arg3, const char *module, const char *symbol,
				 uint64_t symbol_offset);

/* Appends one module line: the base, the base plus `size` (wrapping in
 * uint64_t), and the name. `is_64_bit` selects the build's widths. */
void obs_win_crash_handler_module_line(struct dstr *str, bool is_64_bit, uint64_t base, uint32_t size,
				       const char *name);

/* Appends the module-list header: the "Loaded modules:" line and the
 * width-specific "Base Address ... Module" line, in two appends as the
 * original does. */
void obs_win_crash_handler_module_list_header(struct dstr *str, bool is_64_bit);
