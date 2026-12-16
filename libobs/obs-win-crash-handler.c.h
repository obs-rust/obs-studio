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

#include "libobs/build/libobs-windows-crash-handler.pch.h"

/* The crash handler's Windows half: the DbgHelp function table, the symbol
 * and CPU buffers, the module and thread walks, and the unhandled exception
 * filter. Its rules - the filter's gate, which threads each pass traces and a
 * 32-bit build's masks - live in obs-win-crash-handler-rules.c and are declared
 * in obs-win-crash-handler-rules.h without EXPORT. */

/* The crash report rules (obs-win-crash-report.c) take no Windows type. */
_Static_assert(SYMFLAG_EXPORT == OBS_WIN_CRASH_REPORT_SYMFLAG_EXPORT, "SYMFLAG_EXPORT");
_Static_assert(sizeof(DWORD) == sizeof(uint32_t), "DWORD");
_Static_assert(sizeof(ULONG) == sizeof(uint32_t), "ULONG");
_Static_assert(sizeof(DWORD64) == sizeof(uint64_t), "DWORD64");
/* The filter's state. File-local rather than function-local so the C oracle
 * can reset both flags between scenarios; at run time it is one flag each,
 * as before. */
static bool inside_handler = false;
static bool initialized = false;

static inline bool get_dbghelp_imports(struct exception_handler_data *data)
{
	if (!obs_win_crash_handler_host_load_dbghelp(data))
		return false;

	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 0, "SymInitialize"))
		return false;
	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 1, "SymCleanup"))
		return false;
	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 2, "SymSetOptions"))
		return false;
	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 3, "SymFunctionTableAccess64"))
		return false;
	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 4, "SymGetModuleBase64"))
		return false;
	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 5, "SymFromAddrW"))
		return false;
	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 6, "SymGetModuleInfo64"))
		return false;
	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 7, "SymRefreshModuleList"))
		return false;
	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 8, "StackWalk64"))
		return false;
	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 9, "EnumerateLoadedModulesW64"))
		return false;
	if (!obs_win_crash_handler_host_load_dbghelp_symbol(data, 10, "MiniDumpWriteDump"))
		return false;

	return true;
}

static inline void init_sym_info(struct exception_handler_data *data)
{
	obs_win_crash_handler_host_sym_set_options(data,
						   SYMOPT_UNDNAME | SYMOPT_FAIL_CRITICAL_ERRORS | SYMOPT_LOAD_ANYTHING);

	if (!obs_win_crash_handler_host_sym_initialize_called())
		obs_win_crash_handler_host_sym_initialize(data, true);
	else
		obs_win_crash_handler_host_sym_refresh_module_list(data);

	obs_win_crash_handler_host_alloc_sym_info(data);
}

static inline void init_version_info(struct exception_handler_data *data)
{
	int32_t major, minor, build, revis;

	obs_win_crash_handler_host_win_version(data, &major, &minor, &build, &revis);
	data->win_version.major = major;
	data->win_version.minor = minor;
	data->win_version.build = build;
	data->win_version.revis = revis;
}

#define CPU_ERROR "<unable to query>"

static inline void init_cpu_info(struct exception_handler_data *data)
{
	const char *name = NULL;
	size_t len = 0;

	if (obs_win_crash_handler_host_open_processor_key(data)) {
		if (!obs_win_crash_handler_host_read_processor_name(data, &name, &len))
			dstr_copy(&data->cpu_info, CPU_ERROR);
		obs_win_crash_handler_host_close_processor_key(data);
	} else {
		dstr_copy(&data->cpu_info, CPU_ERROR);
	}
}

static bool enum_all_modules(const char *name_utf8, size_t len, uint64_t module_base, uint32_t module_size, void *ctx)
{
	struct exception_handler_data *data = ctx;

	(void)len;

	if (obs_win_crash_report_contains(
		    obs_win_crash_handler_host_instruction_ptr(obs_win_crash_handler_host_main_trace(data)),
		    module_base, module_size)) {
		dstr_copy(&data->module_name, name_utf8);
		strlwr(data->module_name.array);
	}

	obs_win_crash_handler_module_line(&data->module_list, sizeof(void *) == 8, module_base, module_size, name_utf8);
	return true;
}

static inline void init_module_info(struct exception_handler_data *data)
{
	obs_win_crash_handler_host_enumerate_modules(data, enum_all_modules, data);
}

static inline void write_header(struct exception_handler_data *data)
{
	char date_time[80];
	const char *obs_bitness;
	const char *release_id;
	const char *windows_bitness;
	uint32_t exception_code;
	uint64_t fault_address;
	const char *obs_version;

	obs_win_crash_handler_host_date_time(data, date_time, sizeof(date_time));
	exception_code = obs_win_crash_handler_host_exception_code(data);
	fault_address = obs_win_crash_handler_host_instruction_ptr(obs_win_crash_handler_host_main_trace(data));
	obs_version = obs_win_crash_handler_host_obs_version();
	release_id = obs_win_crash_handler_host_release_id();
	windows_bitness = obs_win_crash_handler_host_windows_is_64_bit() ? "64" : "32";
	obs_bitness = obs_win_crash_handler_host_is_64_bit() ? "64" : "32";

	obs_win_crash_handler_header(&data->str, (unsigned int)exception_code, date_time, fault_address,
				     data->module_name.array, obs_version, obs_bitness, data->win_version.major,
				     data->win_version.minor, data->win_version.build, release_id,
				     data->win_version.revis, windows_bitness, data->cpu_info.array);
}

static inline bool walk_stack(struct exception_handler_data *data, HANDLE thread, struct stack_trace *trace)
{
	char module_name[MAX_PATH] = {0};
	char sym_name[256];
	uint64_t func_offset = 0;
	uint32_t flags = 0;
	size_t sym_name_len = 0;
	const char *p;
	struct obs_win_crash_handler_frame frame;
	bool success;

	success = obs_win_crash_handler_host_stack_walk(data, thread, trace);
	if (!success)
		return false;

	obs_win_crash_handler_host_module_name_for_address(data, (uint64_t)trace->frame.AddrPC.Offset, module_name,
							   sizeof(module_name));

	if (module_name[0]) {
		const char *slash = strrchr(module_name, '\\');
		p = slash ? (slash + 1) : module_name;
	} else {
		strcpy(module_name, "<unknown>");
		p = module_name;
	}

	if (obs_win_crash_handler_host_has_sym_info(data)) {
		success = obs_win_crash_handler_host_symbol_name(data, (uint64_t)trace->frame.AddrPC.Offset, sym_name,
								 sizeof(sym_name), &func_offset, &flags, &sym_name_len);
	} else {
		success = false;
	}

	frame = obs_win_crash_handler_host_frame_values(trace);

#ifndef _WIN64
	/* The frame's high bits are garbage on a 32-bit build, so the masks
	 * are written back: StackWalk64 reads the frame again next time
	 * round. */
	frame = obs_win_crash_handler_mask_frame(frame);
	obs_win_crash_handler_host_set_frame_values(trace, frame);
#endif

	obs_win_crash_handler_frame(&data->str, sizeof(void *) == 8, frame.stack, frame.pc, frame.params[0],
				    frame.params[1], frame.params[2], frame.params[3], p,
				    success && obs_win_crash_report_names_symbol(flags) ? sym_name : NULL, func_offset);

	return true;
}

static inline void write_thread_trace(struct exception_handler_data *data, uint32_t thread_id,
				      uint32_t owner_process_id, bool first_thread)
{
	struct obs_win_crash_handler_thread thread;
	struct stack_trace *trace;
	struct stack_trace *ptrace;
	HANDLE thread_handle;
	const char *thread_name = NULL;
	size_t thread_name_len = 0;

	thread = obs_win_crash_handler_thread_trace(first_thread, thread_id, owner_process_id,
						    obs_win_crash_handler_host_current_thread_id(),
						    obs_win_crash_handler_host_current_process_id());
	if (!thread.traced)
		return;

	thread_handle = obs_win_crash_handler_host_open_thread(thread_id);
	if (!thread_handle)
		return;

	trace = obs_win_crash_handler_host_local_trace(data);
	obs_win_crash_handler_host_read_thread_context(thread_handle, trace);
	init_instruction_data(trace);

	if (obs_win_crash_handler_host_thread_name(data, thread_handle, &thread_name, &thread_name_len)) {
		obs_win_crash_handler_host_prefix_thread_name(data);
		thread_name = data->thread_name.array;
	}

	obs_win_crash_handler_thread_banner(&data->str, thread_id, thread_name ? thread_name : "", thread.crashed,
					    sizeof(void *) == 8);

	obs_win_crash_handler_host_release_thread_name(data);

	ptrace = thread.crashed ? obs_win_crash_handler_host_main_trace(data) : trace;

	while (walk_stack(data, thread_handle, ptrace))
		;

	obs_win_crash_handler_host_close_thread(thread_handle);
}

static inline void write_thread_traces(struct exception_handler_data *data)
{
	HANDLE snapshot = obs_win_crash_handler_host_create_thread_snapshot();
	uint32_t thread_id = 0;
	uint32_t owner_process_id = 0;
	bool success;

	if (!snapshot)
		return;

	success = obs_win_crash_handler_host_snapshot_first(data, snapshot, &thread_id, &owner_process_id);
	while (success) {
		write_thread_trace(data, thread_id, owner_process_id, true);
		success = obs_win_crash_handler_host_snapshot_next(data, snapshot, &thread_id, &owner_process_id);
	}

	success = obs_win_crash_handler_host_snapshot_first(data, snapshot, &thread_id, &owner_process_id);
	while (success) {
		write_thread_trace(data, thread_id, owner_process_id, false);
		success = obs_win_crash_handler_host_snapshot_next(data, snapshot, &thread_id, &owner_process_id);
	}

	obs_win_crash_handler_host_close_snapshot(snapshot);
}

static inline void write_module_list(struct exception_handler_data *data)
{
	obs_win_crash_handler_module_list_header(&data->str, sizeof(void *) == 8);
	obs_win_crash_handler_host_append_module_list_to_report(data);
}

/* ------------------------------------------------------------------------- */

static inline void handle_exception(struct exception_handler_data *data, PEXCEPTION_POINTERS exception)
{
	if (!get_dbghelp_imports(data))
		return;

	obs_win_crash_handler_host_begin_exception(data, exception);
	obs_win_crash_handler_host_get_system_time(data);

	init_sym_info(data);
	init_version_info(data);
	init_cpu_info(data);
	init_instruction_data(obs_win_crash_handler_host_main_trace(data));
	init_module_info(data);

	write_header(data);
	write_thread_traces(data);
	write_module_list(data);
}

static LONG CALLBACK exception_handler(PEXCEPTION_POINTERS exception)
{
	struct exception_handler_data data = {0};

	/* don't use if a debugger is present, or when re-entered */
	if (obs_win_crash_handler_pass_on(obs_win_crash_handler_host_is_debugger_present(&data), inside_handler))
		return EXCEPTION_CONTINUE_SEARCH;

	inside_handler = true;

	handle_exception(&data, exception);
	/* bcrash is OBS_NORETURN (libobs/util/base.h), so the cleanup, the
	 * inside_handler reset and the return that used to follow it were dead
	 * statements - C4702 at /W4. Nothing is leaked: the process is gone. */
	bcrash("%s", data.str.array);
}

void initialize_crash_handler(void)
{
	if (!initialized) {
		SetUnhandledExceptionFilter(exception_handler);
		initialized = true;
	}
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef CPU_ERROR
