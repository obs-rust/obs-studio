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

#include "libobs/build/libobs-ported-win-crash-handler-rules.pch.h"

/* The crash handler's decisions, moved from obs-win-crash-handler.c: the
 * filter's gate, the choice of the threads each pass traces, and a 32-bit
 * build's masks. The report's text is obs-win-crash-handler-text.c.
 * obs-win-crash-handler.c keeps every DbgHelp, toolhelp, registry, thread
 * and time call, the Windows types, the conversions, dstr, bcrash(),
 * SetUnhandledExceptionFilter() and the static flags, each at its point, and
 * passes their values in. Declared in obs-win-crash-handler-rules.h without
 * EXPORT. Ported to rust/obs-core (win_crash_handler): the hybrid libobs
 * drops this file. */

/* exception_handler() */
bool obs_win_crash_handler_pass_on(bool debugger, bool inside)
{
	return obs_win_crash_report_pass_on(debugger, &inside);
}

/* write_thread_trace(): the crash_thread and the two checks of its order. */
struct obs_win_crash_handler_thread obs_win_crash_handler_thread_trace(bool first_pass, uint32_t thread_id,
								       uint32_t owner_process_id,
								       uint32_t current_thread_id,
								       uint32_t current_process_id)
{
	struct obs_win_crash_handler_thread thread = {0};
	bool crash_thread = obs_win_crash_report_is_crashed(thread_id, current_thread_id);

	if (!obs_win_crash_report_in_pass(first_pass, crash_thread))
		return thread;

	if (obs_win_crash_report_other_process(owner_process_id, current_process_id))
		return thread;

	thread.traced = true;
	thread.crashed = crash_thread;
	return thread;
}

/* walk_stack()'s 32-bit build */
struct obs_win_crash_handler_frame obs_win_crash_handler_mask_frame(struct obs_win_crash_handler_frame frame)
{
	frame.stack = obs_win_crash_report_mask_address(frame.stack);
	frame.pc = obs_win_crash_report_mask_address(frame.pc);
	frame.params[0] = obs_win_crash_report_mask_param(frame.params[0]);
	frame.params[1] = obs_win_crash_report_mask_param(frame.params[1]);
	frame.params[2] = obs_win_crash_report_mask_param(frame.params[2]);
	frame.params[3] = obs_win_crash_report_mask_param(frame.params[3]);
	return frame;
}
