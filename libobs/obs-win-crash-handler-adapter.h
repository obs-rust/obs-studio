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

#include <windows.h>
#include <dbghelp.h>
#include <tlhelp32.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "util/base.h"
#include "util/dstr.h"
#include "util/platform.h"
#include "util/windows/win-version.h"
#include "libobs/obs-win-crash-report.h"
#include "libobs/obs-win-crash-handler-rules.h"

/* The C half of libobs/obs-win-crash-handler.c.h (#6802): every Windows type
 * of the crash-time handler - DbgHelp's function table, CONTEXT, STACKFRAME64,
 * SYMBOL_INFOW, the DbgHelp handle, the toolhelp snapshot and entry, the
 * registry key and the C-owned exception_handler_data - behind plain
 * primitives on the exception_handler_data pointer.
 *
 * The C reference includes this header through its precompiled header, where
 * the functions below are static inline. The hybrid's C half, the filter
 * trampoline in obs-win-crash-handler-trampoline.c.h, includes it with
 * OBS_WIN_CRASH_HANDLER_ADAPTER_EXTERNAL defined, so rust/obs-core/src/ffi/
 * win_crash_handler.rs can call them by name. No Windows struct layout and no
 * Windows handle crosses to Rust: Rust only names the opaque data pointer and
 * passes plain integers and byte buffers.
 *
 * These bodies are the original libobs/obs-win-crash-handler.c.h calls moved
 * unchanged and in the same order, so the C reference and the Rust core make
 * the same DbgHelp, toolhelp, registry, thread and dstr calls. */

#ifdef OBS_WIN_CRASH_HANDLER_ADAPTER_EXTERNAL
#define OBS_WIN_CRASH_HANDLER_ADAPTER_API
#else
#define OBS_WIN_CRASH_HANDLER_ADAPTER_API static inline
#endif

typedef BOOL(WINAPI *ENUMERATELOADEDMODULES64)(HANDLE process,
					       PENUMLOADED_MODULES_CALLBACK64 enum_loaded_modules_callback,
					       PVOID user_context);
typedef DWORD(WINAPI *SYMSETOPTIONS)(DWORD sym_options);
typedef BOOL(WINAPI *SYMINITIALIZE)(HANDLE process, PCTSTR user_search_path, BOOL invade_process);
typedef BOOL(WINAPI *SYMCLEANUP)(HANDLE process);
typedef BOOL(WINAPI *STACKWALK64)(DWORD machine_type, HANDLE process, HANDLE thread, LPSTACKFRAME64 stack_frame,
				  PVOID context_record, PREAD_PROCESS_MEMORY_ROUTINE64 read_memory_routine,
				  PFUNCTION_TABLE_ACCESS_ROUTINE64 function_table_access_routine,
				  PGET_MODULE_BASE_ROUTINE64 get_module_base_routine,
				  PTRANSLATE_ADDRESS_ROUTINE64 translate_address);
typedef BOOL(WINAPI *SYMREFRESHMODULELIST)(HANDLE process);

typedef PVOID(WINAPI *SYMFUNCTIONTABLEACCESS64)(HANDLE process, DWORD64 addr_base);
typedef DWORD64(WINAPI *SYMGETMODULEBASE64)(HANDLE process, DWORD64 addr);
typedef BOOL(WINAPI *SYMFROMADDR)(HANDLE process, DWORD64 address, PDWORD64 displacement, PSYMBOL_INFOW symbol);
typedef BOOL(WINAPI *SYMGETMODULEINFO64)(HANDLE process, DWORD64 addr, PIMAGEHLP_MODULE64 module_info);

typedef DWORD64(WINAPI *SYMLOADMODULE64)(HANDLE process, HANDLE file, PSTR image_name, PSTR module_name,
					 DWORD64 base_of_dll, DWORD size_of_dll);

typedef BOOL(WINAPI *MINIDUMPWRITEDUMP)(HANDLE process, DWORD process_id, HANDLE file, MINIDUMP_TYPE dump_type,
					PMINIDUMP_EXCEPTION_INFORMATION exception_param,
					PMINIDUMP_USER_STREAM_INFORMATION user_stream_param,
					PMINIDUMP_CALLBACK_INFORMATION callback_param);

typedef HINSTANCE(WINAPI *SHELLEXECUTEA)(HWND hwnd, LPCTSTR operation, LPCTSTR file, LPCTSTR parameters,
					 LPCTSTR directory, INT show_flags);

typedef HRESULT(WINAPI *GETTHREADDESCRIPTION)(HANDLE thread, PWSTR *desc);

extern bool sym_initialize_called;
extern const char *get_win_release_id(void);

struct stack_trace {
	CONTEXT context;
	DWORD64 instruction_ptr;
	STACKFRAME64 frame;
	DWORD image_type;
};

struct exception_handler_data {
	SYMINITIALIZE sym_initialize;
	SYMCLEANUP sym_cleanup;
	SYMSETOPTIONS sym_set_options;
	SYMFUNCTIONTABLEACCESS64 sym_function_table_access64;
	SYMGETMODULEBASE64 sym_get_module_base64;
	SYMFROMADDR sym_from_addr;
	SYMGETMODULEINFO64 sym_get_module_info64;
	SYMREFRESHMODULELIST sym_refresh_module_list;
	STACKWALK64 stack_walk64;
	ENUMERATELOADEDMODULES64 enumerate_loaded_modules64;
	MINIDUMPWRITEDUMP minidump_write_dump;

	HMODULE dbghelp;
	SYMBOL_INFOW *sym_info;
	PEXCEPTION_POINTERS exception;
	struct win_version_info win_version;
	SYSTEMTIME time_info;
	HANDLE process;

	struct stack_trace main_trace;
	struct stack_trace local_trace;

	struct dstr str;
	struct dstr cpu_info;
	struct dstr module_name;
	struct dstr module_list;
	struct dstr thread_name;

	HKEY processor_key;
	THREADENTRY32 thread_entry;
};

/* A visitor of enumerate_loaded_modules(): receives each module's UTF-8 name
 * (converted as os_wcs_to_utf8() did), base and size; returns whether to
 * continue enumeration. */
typedef bool (*obs_win_crash_handler_visit_fn)(const char *name, size_t len, uint64_t base, uint32_t size, void *ctx);

struct obs_win_crash_handler_visit {
	obs_win_crash_handler_visit_fn visit;
	void *ctx;
};

#ifdef OBS_WIN_CRASH_HANDLER_ADAPTER_EXTERNAL
/* Called only from Rust, so no other header declares them. */
struct obs_win_crash_handler_frame;
struct obs_win_crash_handler_module_lookup;
BOOL CALLBACK obs_win_crash_handler_host_visit_module(PCTSTR module_name, DWORD64 module_base, ULONG module_size,
						      PVOID context);
bool obs_win_crash_handler_host_load_dbghelp(struct exception_handler_data *data);
bool obs_win_crash_handler_host_load_dbghelp_symbol(struct exception_handler_data *data, uint32_t symbol,
						    const char *name);
void obs_win_crash_handler_host_begin_exception(struct exception_handler_data *data, PEXCEPTION_POINTERS exception);
void obs_win_crash_handler_host_get_system_time(struct exception_handler_data *data);
uint32_t obs_win_crash_handler_host_exception_code(struct exception_handler_data *data);
void obs_win_crash_handler_host_sym_set_options(struct exception_handler_data *data);
bool obs_win_crash_handler_host_sym_initialize_called(void);
void obs_win_crash_handler_host_sym_initialize(struct exception_handler_data *data, bool invade);
void obs_win_crash_handler_host_sym_refresh_module_list(struct exception_handler_data *data);
void obs_win_crash_handler_host_alloc_sym_info(struct exception_handler_data *data);
bool obs_win_crash_handler_host_has_sym_info(struct exception_handler_data *data);
void obs_win_crash_handler_host_win_version(struct exception_handler_data *data, int32_t *major, int32_t *minor,
					    int32_t *build, int32_t *revis);
bool obs_win_crash_handler_host_open_processor_key(struct exception_handler_data *data);
bool obs_win_crash_handler_host_read_processor_name(struct exception_handler_data *data, const char **out, size_t *len);
void obs_win_crash_handler_host_close_processor_key(struct exception_handler_data *data);
void obs_win_crash_handler_host_init_instruction_data(struct stack_trace *trace);
struct stack_trace *obs_win_crash_handler_host_main_trace(struct exception_handler_data *data);
struct stack_trace *obs_win_crash_handler_host_local_trace(struct exception_handler_data *data);
uint64_t obs_win_crash_handler_host_instruction_ptr(struct stack_trace *trace);
void obs_win_crash_handler_host_read_thread_context(HANDLE thread, struct stack_trace *trace);
bool obs_win_crash_handler_host_stack_walk(struct exception_handler_data *data, HANDLE thread,
					   struct stack_trace *trace);
struct obs_win_crash_handler_frame obs_win_crash_handler_host_frame_values(struct stack_trace *trace);
void obs_win_crash_handler_host_set_frame_values(struct stack_trace *trace, struct obs_win_crash_handler_frame frame);
uint64_t obs_win_crash_handler_host_frame_pc(struct stack_trace *trace);
BOOL CALLBACK obs_win_crash_handler_host_enum_module(PCTSTR module_name, DWORD64 module_base, ULONG module_size,
						     struct obs_win_crash_handler_module_lookup *info);
size_t obs_win_crash_handler_host_module_name_for_address(struct exception_handler_data *data, uint64_t address,
							  char *out, size_t cap);
bool obs_win_crash_handler_host_symbol_name(struct exception_handler_data *data, uint64_t pc, char *out, size_t cap,
					    uint64_t *offset, uint32_t *flags, size_t *name_len);
void obs_win_crash_handler_host_enumerate_modules(struct exception_handler_data *data,
						  obs_win_crash_handler_visit_fn visit, void *ctx);
void obs_win_crash_handler_host_append_report(struct exception_handler_data *data, const char *bytes, size_t len);
void obs_win_crash_handler_host_append_module_list(struct exception_handler_data *data, const char *bytes, size_t len);
void obs_win_crash_handler_host_append_module_list_to_report(struct exception_handler_data *data);
void obs_win_crash_handler_host_bcrash(struct exception_handler_data *data);
uint32_t obs_win_crash_handler_host_current_thread_id(void);
uint32_t obs_win_crash_handler_host_current_process_id(void);
HANDLE obs_win_crash_handler_host_create_thread_snapshot(void);
bool obs_win_crash_handler_host_snapshot_first(struct exception_handler_data *data, HANDLE snapshot,
					       uint32_t *thread_id, uint32_t *owner_process_id);
bool obs_win_crash_handler_host_snapshot_next(struct exception_handler_data *data, HANDLE snapshot, uint32_t *thread_id,
					      uint32_t *owner_process_id);
void obs_win_crash_handler_host_close_snapshot(HANDLE snapshot);
HANDLE obs_win_crash_handler_host_open_thread(uint32_t thread_id);
void obs_win_crash_handler_host_close_thread(HANDLE thread);
bool obs_win_crash_handler_host_thread_name(struct exception_handler_data *data, HANDLE thread, const char **out,
					    size_t *len);
void obs_win_crash_handler_host_release_thread_name(struct exception_handler_data *data);
void obs_win_crash_handler_host_prefix_thread_name(struct exception_handler_data *data);
void obs_win_crash_handler_host_lowercase_name(struct exception_handler_data *data, char *name);
size_t obs_win_crash_handler_host_date_time(struct exception_handler_data *data, char *out, size_t cap);
const char *obs_win_crash_handler_host_obs_version(void);
const char *obs_win_crash_handler_host_release_id(void);
bool obs_win_crash_handler_host_is_64_bit(void);
bool obs_win_crash_handler_host_windows_is_64_bit(void);
bool obs_win_crash_handler_host_is_debugger_present(struct exception_handler_data *data);
#endif

OBS_WIN_CRASH_HANDLER_ADAPTER_API BOOL CALLBACK obs_win_crash_handler_host_visit_module(PCTSTR module_name,
											DWORD64 module_base,
											ULONG module_size,
											PVOID context)
{
	struct obs_win_crash_handler_visit *visit = context;
	char name_utf8[MAX_PATH];

	os_wcs_to_utf8(module_name, 0, name_utf8, MAX_PATH);
	return visit->visit(name_utf8, strlen(name_utf8), (uint64_t)module_base, (uint32_t)module_size, visit->ctx)
		       ? TRUE
		       : FALSE;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool obs_win_crash_handler_host_load_dbghelp(struct exception_handler_data *data)
{
	data->dbghelp = LoadLibraryW(L"DbgHelp");
	return data->dbghelp != NULL;
}

/* GetProcAddress returns a FARPROC and the typed members are function pointers:
 * a cast between the two is C4152 at /W4. Copy the address through a union
 * instead, the way LOAD_MODULE_SYMBOL (libobs/obs-module.c.h) does for
 * os_dlsym. No code is generated for the copy. */
#define GET_DBGHELP_IMPORT(target, str)                           \
	do {                                                      \
		union {                                           \
			FARPROC proc;                             \
			__typeof__(data->target) fn;              \
		} _sym;                                           \
		_sym.proc = GetProcAddress(data->dbghelp, str);   \
		data->target = _sym.fn;                           \
		if (!data->target)                                \
			return false;                             \
	} while (false)

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool
obs_win_crash_handler_host_load_dbghelp_symbol(struct exception_handler_data *data, uint32_t symbol, const char *name)
{
	switch (symbol) {
	case 0:
		GET_DBGHELP_IMPORT(sym_initialize, name);
		break;
	case 1:
		GET_DBGHELP_IMPORT(sym_cleanup, name);
		break;
	case 2:
		GET_DBGHELP_IMPORT(sym_set_options, name);
		break;
	case 3:
		GET_DBGHELP_IMPORT(sym_function_table_access64, name);
		break;
	case 4:
		GET_DBGHELP_IMPORT(sym_get_module_base64, name);
		break;
	case 5:
		GET_DBGHELP_IMPORT(sym_from_addr, name);
		break;
	case 6:
		GET_DBGHELP_IMPORT(sym_get_module_info64, name);
		break;
	case 7:
		GET_DBGHELP_IMPORT(sym_refresh_module_list, name);
		break;
	case 8:
		GET_DBGHELP_IMPORT(stack_walk64, name);
		break;
	case 9:
		GET_DBGHELP_IMPORT(enumerate_loaded_modules64, name);
		break;
	case 10:
		GET_DBGHELP_IMPORT(minidump_write_dump, name);
		break;
	default:
		return false;
	}

	return true;
}

#undef GET_DBGHELP_IMPORT

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_begin_exception(struct exception_handler_data *data,
										  PEXCEPTION_POINTERS exception)
{
	data->exception = exception;
	data->process = GetCurrentProcess();
	data->main_trace.context = *exception->ContextRecord;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_get_system_time(struct exception_handler_data *data)
{
	GetSystemTime(&data->time_info);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API uint32_t obs_win_crash_handler_host_exception_code(struct exception_handler_data *data)
{
	return (uint32_t)data->exception->ExceptionRecord->ExceptionCode;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_sym_set_options(struct exception_handler_data *data)
{
	data->sym_set_options(SYMOPT_UNDNAME | SYMOPT_FAIL_CRITICAL_ERRORS | SYMOPT_LOAD_ANYTHING);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool obs_win_crash_handler_host_sym_initialize_called(void)
{
	return sym_initialize_called;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_sym_initialize(struct exception_handler_data *data,
										 bool invade)
{
	data->sym_initialize(data->process, NULL, invade ? TRUE : FALSE);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void
obs_win_crash_handler_host_sym_refresh_module_list(struct exception_handler_data *data)
{
	data->sym_refresh_module_list(data->process);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_alloc_sym_info(struct exception_handler_data *data)
{
	/* MaxNameLen counts WCHARs, so the name needs 256 of them, not 256
	 * bytes. */
	data->sym_info = LocalAlloc(LPTR, sizeof(*data->sym_info) + 256 * sizeof(WCHAR));
	if (data->sym_info) {
		data->sym_info->SizeOfStruct = sizeof(SYMBOL_INFOW);
		data->sym_info->MaxNameLen = 256;
	}
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool obs_win_crash_handler_host_has_sym_info(struct exception_handler_data *data)
{
	return data->sym_info != NULL;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_win_version(struct exception_handler_data *data,
									      int32_t *major, int32_t *minor,
									      int32_t *build, int32_t *revis)
{
	get_win_ver(&data->win_version);
	*major = (int32_t)data->win_version.major;
	*minor = (int32_t)data->win_version.minor;
	*build = (int32_t)data->win_version.build;
	*revis = (int32_t)data->win_version.revis;
}

#define PROCESSOR_REG_KEY L"HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool
obs_win_crash_handler_host_open_processor_key(struct exception_handler_data *data)
{
	return RegOpenKeyW(HKEY_LOCAL_MACHINE, PROCESSOR_REG_KEY, &data->processor_key) == ERROR_SUCCESS;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool
obs_win_crash_handler_host_read_processor_name(struct exception_handler_data *data, const char **out, size_t *len)
{
	/* The size is in bytes, and the value may be stored without its
	 * terminator: keep the last wchar_t zero. */
	wchar_t str[1024] = {0};
	DWORD size = sizeof(str) - sizeof(wchar_t);
	LSTATUS status;

	status = RegQueryValueExW(data->processor_key, L"ProcessorNameString", NULL, NULL, (LPBYTE)str, &size);
	if (status != ERROR_SUCCESS)
		return false;

	dstr_from_wcs(&data->cpu_info, str);
	*out = data->cpu_info.array;
	*len = data->cpu_info.len;
	return true;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void
obs_win_crash_handler_host_close_processor_key(struct exception_handler_data *data)
{
	RegCloseKey(data->processor_key);
}

#undef PROCESSOR_REG_KEY

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_init_instruction_data(struct stack_trace *trace)
{
#if defined(_M_ARM64)
	trace->instruction_ptr = trace->context.Pc;
	trace->frame.AddrPC.Offset = trace->instruction_ptr;
	trace->frame.AddrFrame.Offset = trace->context.Fp;
	trace->frame.AddrStack.Offset = trace->context.Sp;
	trace->image_type = IMAGE_FILE_MACHINE_ARM64;
#elif defined(_WIN64)
	trace->instruction_ptr = trace->context.Rip;
	trace->frame.AddrPC.Offset = trace->instruction_ptr;
	trace->frame.AddrFrame.Offset = trace->context.Rbp;
	trace->frame.AddrStack.Offset = trace->context.Rsp;
	trace->image_type = IMAGE_FILE_MACHINE_AMD64;
#else
	trace->instruction_ptr = trace->context.Eip;
	trace->frame.AddrPC.Offset = trace->instruction_ptr;
	trace->frame.AddrFrame.Offset = trace->context.Ebp;
	trace->frame.AddrStack.Offset = trace->context.Esp;
	trace->image_type = IMAGE_FILE_MACHINE_I386;
#endif

	trace->frame.AddrFrame.Mode = AddrModeFlat;
	trace->frame.AddrPC.Mode = AddrModeFlat;
	trace->frame.AddrStack.Mode = AddrModeFlat;
}

/* The C reference body and test_win_crash_sym_info reach the original names;
 * the adapter primitives above carry the host half. */
static inline void init_instruction_data(struct stack_trace *trace)
{
	obs_win_crash_handler_host_init_instruction_data(trace);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API struct stack_trace *
obs_win_crash_handler_host_main_trace(struct exception_handler_data *data)
{
	return &data->main_trace;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API struct stack_trace *
obs_win_crash_handler_host_local_trace(struct exception_handler_data *data)
{
	/* The C's write_thread_trace() declared the local trace zeroed per
	 * thread; the host keeps it between calls and clears it here. */
	memset(&data->local_trace, 0, sizeof(data->local_trace));
	return &data->local_trace;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API uint64_t obs_win_crash_handler_host_instruction_ptr(struct stack_trace *trace)
{
	return (uint64_t)trace->instruction_ptr;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_read_thread_context(HANDLE thread,
										      struct stack_trace *trace)
{
	trace->context.ContextFlags = CONTEXT_ALL;
	GetThreadContext(thread, &trace->context);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool obs_win_crash_handler_host_stack_walk(struct exception_handler_data *data,
									     HANDLE thread, struct stack_trace *trace)
{
	return data->stack_walk64(trace->image_type, data->process, thread, &trace->frame, &trace->context, NULL,
				  data->sym_function_table_access64, data->sym_get_module_base64, NULL) != FALSE;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API struct obs_win_crash_handler_frame
obs_win_crash_handler_host_frame_values(struct stack_trace *trace)
{
	struct obs_win_crash_handler_frame frame;

	frame.stack = (uint64_t)trace->frame.AddrStack.Offset;
	frame.pc = (uint64_t)trace->frame.AddrPC.Offset;
	frame.params[0] = (uint64_t)trace->frame.Params[0];
	frame.params[1] = (uint64_t)trace->frame.Params[1];
	frame.params[2] = (uint64_t)trace->frame.Params[2];
	frame.params[3] = (uint64_t)trace->frame.Params[3];
	return frame;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void
obs_win_crash_handler_host_set_frame_values(struct stack_trace *trace, struct obs_win_crash_handler_frame frame)
{
	trace->frame.AddrStack.Offset = (DWORD64)frame.stack;
	trace->frame.AddrPC.Offset = (DWORD64)frame.pc;
	trace->frame.Params[0] = (DWORD64)frame.params[0];
	trace->frame.Params[1] = (DWORD64)frame.params[1];
	trace->frame.Params[2] = (DWORD64)frame.params[2];
	trace->frame.Params[3] = (DWORD64)frame.params[3];
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API uint64_t obs_win_crash_handler_host_frame_pc(struct stack_trace *trace)
{
	return (uint64_t)trace->frame.AddrPC.Offset;
}

struct obs_win_crash_handler_module_lookup {
	DWORD64 addr;
	char name_utf8[MAX_PATH];
};

OBS_WIN_CRASH_HANDLER_ADAPTER_API BOOL CALLBACK obs_win_crash_handler_host_enum_module(
	PCTSTR module_name, DWORD64 module_base, ULONG module_size, struct obs_win_crash_handler_module_lookup *info)
{
	if (obs_win_crash_report_contains(info->addr, (uint64_t)module_base, (uint32_t)module_size)) {
		os_wcs_to_utf8(module_name, 0, info->name_utf8, MAX_PATH);
		strlwr(info->name_utf8);
		return FALSE;
	}
	return TRUE;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API size_t obs_win_crash_handler_host_module_name_for_address(
	struct exception_handler_data *data, uint64_t address, char *out, size_t cap)
{
	struct obs_win_crash_handler_module_lookup info = {0};
	size_t len;

	info.addr = (DWORD64)address;
	data->enumerate_loaded_modules64(data->process,
					 (PENUMLOADED_MODULES_CALLBACK64)obs_win_crash_handler_host_enum_module, &info);
	len = strlen(info.name_utf8);
	if (len > cap)
		len = cap;
	if (len)
		memcpy(out, info.name_utf8, len);
	return len;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool obs_win_crash_handler_host_symbol_name(struct exception_handler_data *data,
									      uint64_t pc, char *out, size_t cap,
									      uint64_t *offset, uint32_t *flags,
									      size_t *name_len)
{
	DWORD64 func_offset = 0;
	BOOL success;

	if (!data->sym_info)
		return false;
	success = data->sym_from_addr(data->process, (DWORD64)pc, &func_offset, data->sym_info);
	if (success) {
		out[0] = '\0';
		os_wcs_to_utf8(data->sym_info->Name, 0, out, cap);
		*name_len = strlen(out);
	}
	*offset = (uint64_t)func_offset;
	*flags = (uint32_t)data->sym_info->Flags;
	return success != FALSE;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void
obs_win_crash_handler_host_enumerate_modules(struct exception_handler_data *data, obs_win_crash_handler_visit_fn visit,
					     void *ctx)
{
	struct obs_win_crash_handler_visit wrapper = {visit, ctx};

	data->enumerate_loaded_modules64(
		data->process, (PENUMLOADED_MODULES_CALLBACK64)obs_win_crash_handler_host_visit_module, &wrapper);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_append_report(struct exception_handler_data *data,
										const char *bytes, size_t len)
{
	dstr_ncat(&data->str, bytes, len);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void
obs_win_crash_handler_host_append_module_list(struct exception_handler_data *data, const char *bytes, size_t len)
{
	dstr_ncat(&data->module_list, bytes, len);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void
obs_win_crash_handler_host_append_module_list_to_report(struct exception_handler_data *data)
{
	dstr_cat_dstr(&data->str, &data->module_list);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_bcrash(struct exception_handler_data *data)
{
	bcrash("%s", data->str.array);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API uint32_t obs_win_crash_handler_host_current_thread_id(void)
{
	return (uint32_t)GetCurrentThreadId();
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API uint32_t obs_win_crash_handler_host_current_process_id(void)
{
	return (uint32_t)GetCurrentProcessId();
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API HANDLE obs_win_crash_handler_host_create_thread_snapshot(void)
{
	HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, GetCurrentProcessId());

	if (snapshot == INVALID_HANDLE_VALUE)
		return NULL;
	return snapshot;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool obs_win_crash_handler_host_snapshot_first(struct exception_handler_data *data,
										 HANDLE snapshot, uint32_t *thread_id,
										 uint32_t *owner_process_id)
{
	data->thread_entry.dwSize = sizeof(data->thread_entry);
	if (!Thread32First(snapshot, &data->thread_entry))
		return false;
	*thread_id = (uint32_t)data->thread_entry.th32ThreadID;
	*owner_process_id = (uint32_t)data->thread_entry.th32OwnerProcessID;
	return true;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool obs_win_crash_handler_host_snapshot_next(struct exception_handler_data *data,
										HANDLE snapshot, uint32_t *thread_id,
										uint32_t *owner_process_id)
{
	if (!Thread32Next(snapshot, &data->thread_entry))
		return false;
	*thread_id = (uint32_t)data->thread_entry.th32ThreadID;
	*owner_process_id = (uint32_t)data->thread_entry.th32OwnerProcessID;
	return true;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_close_snapshot(HANDLE snapshot)
{
	CloseHandle(snapshot);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API HANDLE obs_win_crash_handler_host_open_thread(uint32_t thread_id)
{
	return OpenThread(THREAD_ALL_ACCESS, false, (DWORD)thread_id);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_close_thread(HANDLE thread)
{
	CloseHandle(thread);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool obs_win_crash_handler_host_thread_name(struct exception_handler_data *data,
									      HANDLE thread, const char **out,
									      size_t *len)
{
	static GETTHREADDESCRIPTION get_thread_desc = NULL;
	static bool failed = false;
	wchar_t *w_name;
	HRESULT hr;

	dstr_free(&data->thread_name);

	if (!get_thread_desc) {
		HMODULE k32;
		if (failed)
			return false;

		k32 = LoadLibraryW(L"kernel32.dll");
		get_thread_desc = (GETTHREADDESCRIPTION)GetProcAddress(k32, "GetThreadDescription");
		if (!get_thread_desc) {
			failed = true;
			return false;
		}
	}

	hr = get_thread_desc(thread, &w_name);
	if (FAILED(hr) || !w_name)
		return false;

	dstr_from_wcs(&data->thread_name, w_name);
	LocalFree(w_name);

	*out = data->thread_name.array;
	*len = data->thread_name.len;
	return data->thread_name.array != NULL;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void
obs_win_crash_handler_host_release_thread_name(struct exception_handler_data *data)
{
	dstr_free(&data->thread_name);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void
obs_win_crash_handler_host_prefix_thread_name(struct exception_handler_data *data)
{
	if (obs_win_crash_report_name_prefix(data->thread_name.len))
		dstr_insert_ch(&data->thread_name, 0, ' ');
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API void obs_win_crash_handler_host_lowercase_name(struct exception_handler_data *data,
										 char *name)
{
	(void)data;
	strlwr(name);
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API size_t obs_win_crash_handler_host_date_time(struct exception_handler_data *data,
									      char *out, size_t cap)
{
	char date_time[80];
	time_t now = time(0);
	struct tm ts;
	size_t len;

	(void)data;
	ts = *localtime(&now);
	strftime(date_time, sizeof(date_time), "%Y-%m-%d, %X", &ts);
	len = strlen(date_time);
	if (len >= cap)
		len = cap ? cap - 1 : 0;
	memcpy(out, date_time, len);
	if (cap)
		out[len] = '\0';
	return len;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API const char *obs_win_crash_handler_host_obs_version(void)
{
	return OBS_VERSION;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API const char *obs_win_crash_handler_host_release_id(void)
{
	return get_win_release_id();
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool obs_win_crash_handler_host_is_64_bit(void)
{
	return sizeof(void *) == 8;
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool obs_win_crash_handler_host_windows_is_64_bit(void)
{
	return is_64_bit_windows();
}

OBS_WIN_CRASH_HANDLER_ADAPTER_API bool
obs_win_crash_handler_host_is_debugger_present(struct exception_handler_data *data)
{
	(void)data;
	return IsDebuggerPresent() != 0;
}

/* Frees everything exception_handler_data owns. The unhandled exception path
 * never returns here; test_win_crash_sym_info calls it to check teardown. */
static inline void exception_handler_data_free(struct exception_handler_data *data)
{
	LocalFree(data->sym_info);
	dstr_free(&data->str);
	dstr_free(&data->cpu_info);
	dstr_free(&data->module_name);
	dstr_free(&data->module_list);
	dstr_free(&data->thread_name);
	FreeLibrary(data->dbghelp);
}

/* Defined in obs-win-crash-handler-trampoline.c.h, the hybrid's C half: the
 * filter that registers with Windows and calls the Rust dispatch. */
void obs_win_crash_handler_host_install_filter(void);

#undef OBS_WIN_CRASH_HANDLER_ADAPTER_API
