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
#include <stdint.h>

/* The decisions of obs-win-crash-handler.c's unhandled exception filter, on
 * plain values (obs-win-crash-handler-rules.c):
 * - pass_on(): when the filter lets the exception through untouched;
 * - thread_trace(): which pass of write_thread_traces() traces a thread,
 *   whether it is the crashed one, and whether it is skipped as another
 *   process's;
 * - mask_frame(): the masks a 32-bit build applies to a frame's values.
 *
 * The report's text is elsewhere: obs-win-crash-handler-text.c.
 *
 * obs-win-crash-handler.c keeps every DbgHelp, toolhelp, registry, thread
 * and time call, the Windows types, the conversions, dstr, bcrash(),
 * SetUnhandledExceptionFilter() and the static flags, each at its point,
 * and passes their values in. The functions take no Windows type, so this
 * header and its file build on every OS.
 *
 * Ported to rust/obs-core (win_crash_handler): the hybrid libobs drops the
 * file.
 *
 * Hidden in libobs: not EXPORT. */

/* A frame of walk_stack()'s STACKFRAME64, on plain values: the stack and
 * PC addresses, and the four parameters. */
struct obs_win_crash_handler_frame {
	uint64_t stack;
	uint64_t pc;
	uint64_t params[4];
};

/* A thread of a toolhelp snapshot, and what the report does with it. */
struct obs_win_crash_handler_thread {
	/* Traced by this pass. */
	bool traced;
	/* The crashed thread: its trace is the report's main one. */
	bool crashed;
};

/* Whether the filter passes the exception on untouched: a debugger is
 * present, or the filter is already running. */
bool obs_win_crash_handler_pass_on(bool debugger, bool inside);

/* What write_thread_trace() does with a snapshot entry: the crashed thread
 * in the first pass, every other one in the second, and never a thread of
 * another process. */
struct obs_win_crash_handler_thread obs_win_crash_handler_thread_trace(bool first_pass, uint32_t thread_id,
								       uint32_t owner_process_id,
								       uint32_t current_thread_id,
								       uint32_t current_process_id);

/* The masks a 32-bit build applies to the frame: the low 36 bits of the
 * stack and PC addresses, the low 32 of each parameter. The caller writes
 * the result back into its STACKFRAME64, as before. */
struct obs_win_crash_handler_frame obs_win_crash_handler_mask_frame(struct obs_win_crash_handler_frame frame);
