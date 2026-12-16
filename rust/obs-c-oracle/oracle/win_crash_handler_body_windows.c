/* Test-only oracle: libobs/obs-win-crash-handler.c.h, unmodified, in a
 * translation unit of its own with its Windows calls, output and state
 * renamed to fakes this file drives. Every scenario runs the original body
 * against fixed DbgHelp/toolhelp/registry/thread answers and records the
 * ordered calls it made, the report it built and the arguments it passed to
 * bcrash(), so the differential test compares C with Rust.
 *
 * The body still includes the group's pch; that header is already parsed
 * above the renames, including the adapter's static inline host functions.
 * After it the body's calls are renamed: the report, rule and text oracles
 * (oracle/win_crash_report.c, oracle/win_crash_handler_rules.c,
 * oracle/win_crash_handler_text.c), the C dstr oracle (oracle/dstr.c), and
 * the fakes below. Windows-only. */

#ifndef OBS_VERSION
#define OBS_VERSION "31.0.0"
#endif

/* strlwr() in the body is deprecated by the UCRT (C4996 at /W4 /WX). */
#define _CRT_NONSTDC_NO_DEPRECATE
/* The shipped libobs Windows build uses the wide Windows entry points. */
#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif

#include "libobs/build/libobs-ported-win-crash-handler.pch.h"
#include <setjmp.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

/* The driver functions Rust calls over FFI. */
void oracle_win_crash_handler_body_run(uint32_t scenario);
const char *oracle_win_crash_handler_body_report(void);
size_t oracle_win_crash_handler_body_report_len(void);
const char *oracle_win_crash_handler_body_trace(void);
size_t oracle_win_crash_handler_body_trace_len(void);
int oracle_win_crash_handler_body_return_value(void);
int oracle_win_crash_handler_body_bcrash_called(void);
int oracle_win_crash_handler_body_inside(void);
int oracle_win_crash_handler_body_install_count(void);

/* Scenarios. */
enum oracle_body_scenario {
	SCENARIO_FULL = 0,
	SCENARIO_DEBUGGER,
	SCENARIO_LOAD_DBGHELP_FAIL,
	SCENARIO_LOAD_SYMBOL_FAIL,
	SCENARIO_SYM_REFRESH_NO_SYM_INFO,
	SCENARIO_CPU_READ_FAIL,
	SCENARIO_CPU_OPEN_FAIL,
	SCENARIO_CPU_EMPTY,
	SCENARIO_SNAPSHOT_FAIL,
	SCENARIO_OPEN_THREAD_FAIL,
	SCENARIO_NO_MODULE_MATCH,
	SCENARIO_CPU_LONG,
};

/* Fixed inputs. */
#define ORACLE_FIXED_DATE_TIME "2026-12-14, 23:44:45"
#define ORACLE_FIXED_EXCEPTION_CODE 0xC0000005u
#define ORACLE_FIXED_THREAD_ID 10u
#define ORACLE_FIXED_PROCESS_ID 100u
#define ORACLE_FIXED_CPU_NAME "Fake CPU 64"
#define ORACLE_CPU_LONG_LEN 4000u
#define ORACLE_MAIN_FRAME_PC 0x1500u
#define ORACLE_MAIN_SECOND_PC 0x1800u
#define ORACLE_NO_MODULE_PC 0x9000u
#define ORACLE_LOCAL_FRAME_PC 0x4200u

struct oracle_fake_thread {
	uint32_t thread_id;
	uint32_t owner_process_id;
};

static const struct oracle_fake_thread g_threads[] = {
	{10u, 100u},
	{11u, 100u},
	{12u, 200u},
};

struct oracle_fake_module {
	const char *name;
	uint64_t base;
	uint32_t size;
};

static const struct oracle_fake_module g_modules[] = {
	{"C:\\Program Files\\OBS\\obs64.exe", 0x1000u, 0x2000u},
	{"C:\\Windows\\System32\\KERNEL32.DLL", 0x4000u, 0x1000u},
};

/* State reset before every scenario by the driver. */
static enum oracle_body_scenario g_scenario;
static char g_report[32768];
static size_t g_report_len;
static char g_trace[16384];
static size_t g_trace_len;
static int g_return_value;
static int g_bcrash_called;
static int g_install_count;
static struct exception_handler_data *g_data;
static bool g_has_sym_info;
static uint32_t g_main_index;
static uint32_t g_local_index;
static uint32_t g_snapshot_index;
static jmp_buf g_jmp;

static void trace_add(const char *text)
{
	size_t len = strlen(text);

	if (len >= sizeof(g_trace) - g_trace_len)
		len = sizeof(g_trace) - g_trace_len - 1u;
	if (len != 0u)
		memcpy(&g_trace[g_trace_len], text, len);
	g_trace_len += len;
	g_trace[g_trace_len] = '\0';
}

static void trace_text(const char *text)
{
	trace_add(text);
}

static void trace_u32(const char *name, uint32_t value)
{
	char line[96];
	int written = snprintf(line, sizeof(line), "%s:%" PRIu32 "\n", name, value);

	if (written > 0 && (size_t)written < sizeof(line))
		trace_add(line);
}

static void trace_hex(const char *name, uint64_t value)
{
	char line[96];
	int written = snprintf(line, sizeof(line), "%s:%" PRIx64 "\n", name, value);

	if (written > 0 && (size_t)written < sizeof(line))
		trace_add(line);
}

static size_t copy_name(char *out, size_t cap, const char *name)
{
	size_t len = strlen(name);

	if (len > cap)
		len = cap;
	if (len != 0u)
		memcpy(out, name, len);
	if (len < cap)
		out[len] = '\0';
	return len;
}

static void set_frame(struct stack_trace *trace, DWORD64 stack, DWORD64 pc, DWORD64 p0, DWORD64 p1, DWORD64 p2,
		      DWORD64 p3)
{
	trace->frame.AddrStack.Offset = stack;
	trace->frame.AddrPC.Offset = pc;
	trace->frame.Params[0] = p0;
	trace->frame.Params[1] = p1;
	trace->frame.Params[2] = p2;
	trace->frame.Params[3] = p3;
}

/* The body's calls, each to the oracle or the fake below. */
#define obs_win_crash_report_contains oracle_obs_win_crash_report_contains
#define obs_win_crash_report_names_symbol oracle_obs_win_crash_report_names_symbol
#define obs_win_crash_report_name_prefix oracle_obs_win_crash_report_name_prefix
#define obs_win_crash_handler_pass_on oracle_obs_win_crash_handler_pass_on
#define obs_win_crash_handler_thread_trace oracle_obs_win_crash_handler_thread_trace
#define obs_win_crash_handler_mask_frame oracle_obs_win_crash_handler_mask_frame
#define obs_win_crash_handler_header oracle_obs_win_crash_handler_header
#define obs_win_crash_handler_thread_banner oracle_obs_win_crash_handler_thread_banner
/* Function-like: the text function shares its name with the rules'
 * `struct obs_win_crash_handler_frame`, whose tag must stay unrenamed. */
#define obs_win_crash_handler_frame(...) oracle_obs_win_crash_handler_frame(__VA_ARGS__)
#define obs_win_crash_handler_module_line oracle_obs_win_crash_handler_module_line
#define obs_win_crash_handler_module_list_header oracle_obs_win_crash_handler_module_list_header
#define dstr_copy oracle_dstr_copy
#define dstr_cat_dstr oracle_dstr_cat_dstr
#define dstr_insert_ch oracle_dstr_insert_ch

#define obs_win_crash_handler_host_alloc_sym_info oracle_win_crash_handler_host_alloc_sym_info
#define obs_win_crash_handler_host_append_module_list_to_report oracle_win_crash_handler_host_append_module_list_to_report
#define obs_win_crash_handler_host_begin_exception oracle_win_crash_handler_host_begin_exception
#define obs_win_crash_handler_host_close_processor_key oracle_win_crash_handler_host_close_processor_key
#define obs_win_crash_handler_host_close_snapshot oracle_win_crash_handler_host_close_snapshot
#define obs_win_crash_handler_host_close_thread oracle_win_crash_handler_host_close_thread
#define obs_win_crash_handler_host_create_thread_snapshot oracle_win_crash_handler_host_create_thread_snapshot
#define obs_win_crash_handler_host_current_process_id oracle_win_crash_handler_host_current_process_id
#define obs_win_crash_handler_host_current_thread_id oracle_win_crash_handler_host_current_thread_id
#define obs_win_crash_handler_host_date_time oracle_win_crash_handler_host_date_time
#define obs_win_crash_handler_host_enumerate_modules oracle_win_crash_handler_host_enumerate_modules
#define obs_win_crash_handler_host_exception_code oracle_win_crash_handler_host_exception_code
#define obs_win_crash_handler_host_frame_values oracle_win_crash_handler_host_frame_values
#define obs_win_crash_handler_host_get_system_time oracle_win_crash_handler_host_get_system_time
#define obs_win_crash_handler_host_has_sym_info oracle_win_crash_handler_host_has_sym_info
#define init_instruction_data oracle_win_crash_handler_host_init_instruction_data
#define obs_win_crash_handler_host_instruction_ptr oracle_win_crash_handler_host_instruction_ptr
#define obs_win_crash_handler_host_is_64_bit oracle_win_crash_handler_host_is_64_bit
#define obs_win_crash_handler_host_is_debugger_present oracle_win_crash_handler_host_is_debugger_present
#define obs_win_crash_handler_host_load_dbghelp oracle_win_crash_handler_host_load_dbghelp
#define obs_win_crash_handler_host_load_dbghelp_symbol oracle_win_crash_handler_host_load_dbghelp_symbol
#define obs_win_crash_handler_host_local_trace oracle_win_crash_handler_host_local_trace
#define obs_win_crash_handler_host_main_trace oracle_win_crash_handler_host_main_trace
#define obs_win_crash_handler_host_module_name_for_address oracle_win_crash_handler_host_module_name_for_address
#define obs_win_crash_handler_host_obs_version oracle_win_crash_handler_host_obs_version
#define obs_win_crash_handler_host_open_processor_key oracle_win_crash_handler_host_open_processor_key
#define obs_win_crash_handler_host_open_thread oracle_win_crash_handler_host_open_thread
#define obs_win_crash_handler_host_prefix_thread_name oracle_win_crash_handler_host_prefix_thread_name
#define obs_win_crash_handler_host_read_processor_name oracle_win_crash_handler_host_read_processor_name
#define obs_win_crash_handler_host_read_thread_context oracle_win_crash_handler_host_read_thread_context
#define obs_win_crash_handler_host_release_id oracle_win_crash_handler_host_release_id
#define obs_win_crash_handler_host_release_thread_name oracle_win_crash_handler_host_release_thread_name
#define obs_win_crash_handler_host_set_frame_values oracle_win_crash_handler_host_set_frame_values
#define obs_win_crash_handler_host_snapshot_first oracle_win_crash_handler_host_snapshot_first
#define obs_win_crash_handler_host_snapshot_next oracle_win_crash_handler_host_snapshot_next
#define obs_win_crash_handler_host_stack_walk oracle_win_crash_handler_host_stack_walk
#define obs_win_crash_handler_host_sym_initialize oracle_win_crash_handler_host_sym_initialize
#define obs_win_crash_handler_host_sym_initialize_called oracle_win_crash_handler_host_sym_initialize_called
#define obs_win_crash_handler_host_sym_refresh_module_list \
	oracle_win_crash_handler_host_sym_refresh_module_list
#define obs_win_crash_handler_host_sym_set_options oracle_win_crash_handler_host_sym_set_options
#define obs_win_crash_handler_host_symbol_name oracle_win_crash_handler_host_symbol_name
#define obs_win_crash_handler_host_thread_name oracle_win_crash_handler_host_thread_name
#define obs_win_crash_handler_host_win_version oracle_win_crash_handler_host_win_version
#define obs_win_crash_handler_host_windows_is_64_bit oracle_win_crash_handler_host_windows_is_64_bit

#define inside_handler oracle_obs_win_crash_handler_inside_handler
#define initialized oracle_obs_win_crash_handler_initialized
#define exception_handler oracle_obs_win_crash_handler_exception_handler
#define initialize_crash_handler oracle_obs_win_crash_handler_initialize_crash_handler
#define SetUnhandledExceptionFilter oracle_win_crash_handler_body_SetUnhandledExceptionFilter
#define bcrash oracle_win_crash_handler_body_bcrash

/* The oracle functions the renames reach; the headers saw the original
 * names, so declare the renamed ones here. */
bool oracle_obs_win_crash_report_contains(uint64_t addr, uint64_t base, uint32_t size);
bool oracle_obs_win_crash_report_names_symbol(uint32_t flags);
bool oracle_obs_win_crash_report_name_prefix(size_t len);

bool oracle_obs_win_crash_handler_pass_on(bool debugger, bool inside);
struct obs_win_crash_handler_thread oracle_obs_win_crash_handler_thread_trace(bool first_pass, uint32_t thread_id,
									      uint32_t owner_process_id,
									      uint32_t current_thread_id,
									      uint32_t current_process_id);
struct obs_win_crash_handler_frame oracle_obs_win_crash_handler_mask_frame(struct obs_win_crash_handler_frame frame);

void oracle_obs_win_crash_handler_header(struct dstr *str, unsigned int exception_code, const char *date_time,
					 uint64_t fault_address, const char *module_name, const char *obs_version,
					 const char *obs_bitness, int win_major, int win_minor, int win_build,
					 const char *release_id, int win_revision, const char *windows_bitness,
					 const char *cpu_info);
void oracle_obs_win_crash_handler_thread_banner(struct dstr *str, uint32_t thread_id, const char *thread_name,
						bool crashed, bool is_64_bit);
void oracle_obs_win_crash_handler_frame(struct dstr *str, bool is_64_bit, uint64_t stack, uint64_t pc, uint64_t arg0,
					uint64_t arg1, uint64_t arg2, uint64_t arg3, const char *module,
					const char *symbol, uint64_t symbol_offset);
void oracle_obs_win_crash_handler_module_line(struct dstr *str, bool is_64_bit, uint64_t base, uint32_t size,
					      const char *name);
void oracle_obs_win_crash_handler_module_list_header(struct dstr *str, bool is_64_bit);

void oracle_dstr_copy(struct dstr *dst, const char *array);
void oracle_dstr_cat_dstr(struct dstr *dst, const struct dstr *str);
void oracle_dstr_insert_ch(struct dstr *dst, size_t idx, char ch);

void oracle_obs_win_crash_handler_initialize_crash_handler(void);

/* The host fakes. Signatures are the adapter's. */
static LPTOP_LEVEL_EXCEPTION_FILTER WINAPI
oracle_win_crash_handler_body_SetUnhandledExceptionFilter(LPTOP_LEVEL_EXCEPTION_FILTER filter)
{
	(void)filter;
	trace_text("install_filter\n");
	g_install_count++;
	return NULL;
}

static bool obs_win_crash_handler_host_load_dbghelp(struct exception_handler_data *data)
{
	trace_text("load_dbghelp\n");
	if (g_scenario == SCENARIO_LOAD_DBGHELP_FAIL)
		return false;
	data->dbghelp = (HMODULE)(uintptr_t)0x1001u;
	return true;
}

static bool obs_win_crash_handler_host_load_dbghelp_symbol(struct exception_handler_data *data, uint32_t symbol,
							   const char *name)
{
	(void)data;
	(void)name;
	trace_u32("load_symbol", symbol);
	if (g_scenario == SCENARIO_LOAD_SYMBOL_FAIL && symbol == 4u)
		return false;
	return true;
}

static void obs_win_crash_handler_host_begin_exception(struct exception_handler_data *data,
						       PEXCEPTION_POINTERS exception)
{
	trace_text("begin_exception\n");
	data->exception = exception;
	data->process = (HANDLE)(uintptr_t)ORACLE_FIXED_PROCESS_ID;
	data->main_trace.context = *exception->ContextRecord;
	g_data = data;
	g_main_index = 0u;
}

static void obs_win_crash_handler_host_get_system_time(struct exception_handler_data *data)
{
	(void)data;
	trace_text("get_system_time\n");
}

static uint32_t obs_win_crash_handler_host_exception_code(struct exception_handler_data *data)
{
	(void)data;
	return ORACLE_FIXED_EXCEPTION_CODE;
}

/* The adapter sets SYMOPT_UNDNAME | SYMOPT_FAIL_CRITICAL_ERRORS |
 * SYMOPT_LOAD_ANYTHING itself; the fake only records the call. */
static void obs_win_crash_handler_host_sym_set_options(struct exception_handler_data *data)
{
	(void)data;
	trace_text("sym_set_options\n");
}

static bool obs_win_crash_handler_host_sym_initialize_called(void)
{
	trace_text("sym_initialize_called\n");
	return g_scenario == SCENARIO_SYM_REFRESH_NO_SYM_INFO;
}

static void obs_win_crash_handler_host_sym_initialize(struct exception_handler_data *data, bool invade)
{
	(void)data;
	trace_u32("sym_initialize", invade ? 1u : 0u);
}

static void obs_win_crash_handler_host_sym_refresh_module_list(struct exception_handler_data *data)
{
	(void)data;
	trace_text("sym_refresh_module_list\n");
}

static void obs_win_crash_handler_host_alloc_sym_info(struct exception_handler_data *data)
{
	(void)data;
	trace_text("alloc_sym_info\n");
	g_has_sym_info = g_scenario != SCENARIO_SYM_REFRESH_NO_SYM_INFO;
}

static bool obs_win_crash_handler_host_has_sym_info(struct exception_handler_data *data)
{
	(void)data;
	trace_text(g_has_sym_info ? "has_sym_info:1\n" : "has_sym_info:0\n");
	return g_has_sym_info;
}

static void obs_win_crash_handler_host_win_version(struct exception_handler_data *data, int32_t *major, int32_t *minor,
						   int32_t *build, int32_t *revis)
{
	(void)data;
	trace_text("win_version\n");
	*major = 10;
	*minor = 0;
	*build = 26100;
	*revis = 1742;
}

static bool obs_win_crash_handler_host_open_processor_key(struct exception_handler_data *data)
{
	trace_text("open_processor_key\n");
	if (g_scenario == SCENARIO_CPU_OPEN_FAIL)
		return false;
	data->processor_key = (HKEY)(uintptr_t)0x2002u;
	return true;
}

static bool obs_win_crash_handler_host_read_processor_name(struct exception_handler_data *data, const char **out,
							   size_t *len)
{
	trace_text("read_processor_name\n");
	if (g_scenario == SCENARIO_CPU_READ_FAIL)
		return false;
	if (g_scenario == SCENARIO_CPU_EMPTY) {
		dstr_free(&data->cpu_info);
	} else if (g_scenario == SCENARIO_CPU_LONG) {
		char name[ORACLE_CPU_LONG_LEN + 1u];
		uint32_t i;

		for (i = 0; i < ORACLE_CPU_LONG_LEN; i++)
			name[i] = (char)('a' + (int)(i % 26u));
		name[ORACLE_CPU_LONG_LEN] = '\0';
		oracle_dstr_copy(&data->cpu_info, name);
	} else {
		oracle_dstr_copy(&data->cpu_info, ORACLE_FIXED_CPU_NAME);
	}
	*out = data->cpu_info.array;
	*len = data->cpu_info.len;
	return true;
}

static void obs_win_crash_handler_host_close_processor_key(struct exception_handler_data *data)
{
	(void)data;
	trace_text("close_processor_key\n");
}

static void oracle_win_crash_handler_host_init_instruction_data(struct stack_trace *trace)
{
	trace_text("init_instruction_data\n");
	if (g_data != NULL && trace == &g_data->main_trace) {
		g_main_index = 0u;
		trace->instruction_ptr =
			(DWORD64)(g_scenario == SCENARIO_NO_MODULE_MATCH ? ORACLE_NO_MODULE_PC : ORACLE_MAIN_FRAME_PC);
	} else {
		trace->instruction_ptr = (DWORD64)ORACLE_LOCAL_FRAME_PC;
	}
	trace->frame.AddrPC.Offset = trace->instruction_ptr;
}

static struct stack_trace *obs_win_crash_handler_host_main_trace(struct exception_handler_data *data)
{
	return &data->main_trace;
}

static struct stack_trace *obs_win_crash_handler_host_local_trace(struct exception_handler_data *data)
{
	memset(&data->local_trace, 0, sizeof(data->local_trace));
	g_local_index = 0u;
	return &data->local_trace;
}

static uint64_t obs_win_crash_handler_host_instruction_ptr(struct stack_trace *trace)
{
	return (uint64_t)trace->instruction_ptr;
}

static void obs_win_crash_handler_host_read_thread_context(HANDLE thread, struct stack_trace *trace)
{
	(void)trace;
	trace_u32("read_thread_context", (uint32_t)(uintptr_t)thread);
}

static bool obs_win_crash_handler_host_stack_walk(struct exception_handler_data *data, HANDLE thread,
						  struct stack_trace *trace)
{
	(void)thread;
	trace_text("stack_walk\n");
	if (data != NULL && trace == &data->main_trace) {
		uint32_t index = g_main_index;

		g_main_index = index + 1u;
		if (index == 0u) {
			set_frame(trace, (DWORD64)0x100u, (DWORD64)ORACLE_MAIN_FRAME_PC, (DWORD64)0x11u, (DWORD64)0x22u,
				  (DWORD64)0x33u, (DWORD64)0x44u);
			return true;
		}
		if (index == 1u) {
			set_frame(trace, (DWORD64)0x200u, (DWORD64)ORACLE_MAIN_SECOND_PC, (DWORD64)0xAAu,
				  (DWORD64)0xBBu, (DWORD64)0xCCu, (DWORD64)0xDDu);
			return true;
		}
		return false;
	}
	{
		uint32_t index = g_local_index;

		g_local_index = index + 1u;
		if (index == 0u) {
			set_frame(trace, (DWORD64)0x2000u, (DWORD64)ORACLE_LOCAL_FRAME_PC, (DWORD64)0u, (DWORD64)1u,
				  (DWORD64)2u, (DWORD64)3u);
			return true;
		}
		return false;
	}
}

static struct obs_win_crash_handler_frame obs_win_crash_handler_host_frame_values(struct stack_trace *trace)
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

#if !defined(_WIN64)
static void obs_win_crash_handler_host_set_frame_values(struct stack_trace *trace,
							struct obs_win_crash_handler_frame frame)
{
	trace->frame.AddrStack.Offset = (DWORD64)frame.stack;
	trace->frame.AddrPC.Offset = (DWORD64)frame.pc;
	trace->frame.Params[0] = (DWORD64)frame.params[0];
	trace->frame.Params[1] = (DWORD64)frame.params[1];
	trace->frame.Params[2] = (DWORD64)frame.params[2];
	trace->frame.Params[3] = (DWORD64)frame.params[3];
}
#endif

static size_t obs_win_crash_handler_host_module_name_for_address(struct exception_handler_data *data, uint64_t address,
								 char *out, size_t cap)
{
	const char *name = "";

	(void)data;
	trace_hex("module_name_for_address", address);
	if (address == 0x1500u || address == 0x1800u)
		name = "c:\\program files\\obs\\obs64.exe";
	else if (address == 0x4200u)
		name = "c:\\windows\\system32\\kernel32.dll";
	return copy_name(out, cap, name);
}

static bool obs_win_crash_handler_host_symbol_name(struct exception_handler_data *data, uint64_t pc, char *out,
						   size_t cap, uint64_t *offset, uint32_t *flags, size_t *name_len)
{
	const char *name;
	uint64_t func_offset;
	uint32_t sym_flags;

	(void)data;
	trace_hex("symbol_name", pc);
	if (!g_has_sym_info)
		return false;
	if (pc == (uint64_t)ORACLE_MAIN_FRAME_PC) {
		name = "main";
		func_offset = 0x1au;
		sym_flags = 0u;
	} else if (pc == (uint64_t)ORACLE_MAIN_SECOND_PC) {
		name = "Exported";
		func_offset = 0x123u;
		sym_flags = 0x200u;
	} else {
		*offset = 0u;
		*flags = 0u;
		return false;
	}
	copy_name(out, cap, name);
	*offset = func_offset;
	*flags = sym_flags;
	*name_len = strlen(name);
	return true;
}

static void obs_win_crash_handler_host_enumerate_modules(struct exception_handler_data *data,
							 obs_win_crash_handler_visit_fn visit, void *ctx)
{
	size_t i;

	(void)data;
	trace_text("enumerate_modules\n");
	for (i = 0; i < sizeof(g_modules) / sizeof(g_modules[0]); i++) {
		if (!visit(g_modules[i].name, strlen(g_modules[i].name), g_modules[i].base, g_modules[i].size, ctx))
			break;
	}
}

static void obs_win_crash_handler_host_append_module_list_to_report(struct exception_handler_data *data)
{
	dstr_cat_dstr(&data->str, &data->module_list);
}

static uint32_t obs_win_crash_handler_host_current_thread_id(void)
{
	return ORACLE_FIXED_THREAD_ID;
}

static uint32_t obs_win_crash_handler_host_current_process_id(void)
{
	return ORACLE_FIXED_PROCESS_ID;
}

static HANDLE obs_win_crash_handler_host_create_thread_snapshot(void)
{
	trace_text("create_thread_snapshot\n");
	if (g_scenario == SCENARIO_SNAPSHOT_FAIL)
		return NULL;
	return (HANDLE)(uintptr_t)0x5151u;
}

static bool obs_win_crash_handler_host_snapshot_first(struct exception_handler_data *data, HANDLE snapshot,
						      uint32_t *thread_id, uint32_t *owner_process_id)
{
	(void)data;
	(void)snapshot;
	trace_text("snapshot_first\n");
	g_snapshot_index = 0u;
	if (sizeof(g_threads) / sizeof(g_threads[0]) == 0u)
		return false;
	*thread_id = g_threads[0].thread_id;
	*owner_process_id = g_threads[0].owner_process_id;
	g_snapshot_index = 1u;
	return true;
}

static bool obs_win_crash_handler_host_snapshot_next(struct exception_handler_data *data, HANDLE snapshot,
						     uint32_t *thread_id, uint32_t *owner_process_id)
{
	(void)data;
	(void)snapshot;
	trace_text("snapshot_next\n");
	if (g_snapshot_index >= sizeof(g_threads) / sizeof(g_threads[0]))
		return false;
	*thread_id = g_threads[g_snapshot_index].thread_id;
	*owner_process_id = g_threads[g_snapshot_index].owner_process_id;
	g_snapshot_index++;
	return true;
}

static void obs_win_crash_handler_host_close_snapshot(HANDLE snapshot)
{
	(void)snapshot;
	trace_text("close_snapshot\n");
}

static HANDLE obs_win_crash_handler_host_open_thread(uint32_t thread_id)
{
	trace_u32("open_thread", thread_id);
	if (g_scenario == SCENARIO_OPEN_THREAD_FAIL && thread_id == ORACLE_FIXED_THREAD_ID)
		return NULL;
	return (HANDLE)(uintptr_t)thread_id;
}

static void obs_win_crash_handler_host_close_thread(HANDLE thread)
{
	trace_u32("close_thread", (uint32_t)(uintptr_t)thread);
}

static bool obs_win_crash_handler_host_thread_name(struct exception_handler_data *data, HANDLE thread, const char **out,
						   size_t *len)
{
	uint32_t id = (uint32_t)(uintptr_t)thread;

	trace_u32("thread_name", id);
	dstr_free(&data->thread_name);
	if (id == ORACLE_FIXED_THREAD_ID)
		oracle_dstr_copy(&data->thread_name, "Render Thread");
	*out = data->thread_name.array;
	*len = data->thread_name.len;
	return id == ORACLE_FIXED_THREAD_ID;
}

static void obs_win_crash_handler_host_release_thread_name(struct exception_handler_data *data)
{
	trace_text("release_thread_name\n");
	dstr_free(&data->thread_name);
}

static void obs_win_crash_handler_host_prefix_thread_name(struct exception_handler_data *data)
{
	if (obs_win_crash_report_name_prefix(data->thread_name.len))
		dstr_insert_ch(&data->thread_name, 0, ' ');
}

static size_t obs_win_crash_handler_host_date_time(struct exception_handler_data *data, char *out, size_t cap)
{
	size_t len = strlen(ORACLE_FIXED_DATE_TIME);

	(void)data;
	trace_text("date_time\n");
	if (len >= cap)
		len = cap ? cap - 1u : 0u;
	if (len != 0u)
		memcpy(out, ORACLE_FIXED_DATE_TIME, len);
	if (cap != 0u)
		out[len] = '\0';
	return len;
}

static const char *obs_win_crash_handler_host_obs_version(void)
{
	return "31.0.0";
}

static const char *obs_win_crash_handler_host_release_id(void)
{
	return "24H2";
}

static bool obs_win_crash_handler_host_is_64_bit(void)
{
	return sizeof(void *) == 8;
}

static bool obs_win_crash_handler_host_windows_is_64_bit(void)
{
	return true;
}

static bool obs_win_crash_handler_host_is_debugger_present(struct exception_handler_data *data)
{
	(void)data;
	trace_text("is_debugger_present\n");
	return g_scenario == SCENARIO_DEBUGGER;
}

static OBS_NORETURN void bcrash(const char *format, ...)
{
	va_list ap;
	const char *report;
	size_t len;

	(void)format;
	va_start(ap, format);
	report = va_arg(ap, const char *);
	va_end(ap);

	trace_text("bcrash\n");
	if (report == NULL)
		report = "";
	len = strlen(report);
	if (len >= sizeof(g_report))
		len = sizeof(g_report) - 1u;
	if (len != 0u)
		memcpy(g_report, report, len);
	g_report[len] = '\0';
	g_report_len = len;
	g_bcrash_called = 1;

	if (g_data != NULL) {
		dstr_free(&g_data->str);
		dstr_free(&g_data->cpu_info);
		dstr_free(&g_data->module_name);
		dstr_free(&g_data->module_list);
		dstr_free(&g_data->thread_name);
		g_data = NULL;
	}
	longjmp(g_jmp, 1);
}

#include "libobs/obs-win-crash-handler.c.h"

#undef bcrash
#undef SetUnhandledExceptionFilter
#undef initialize_crash_handler
#undef exception_handler
#undef initialized
#undef inside_handler
#undef obs_win_crash_handler_host_windows_is_64_bit
#undef obs_win_crash_handler_host_win_version
#undef obs_win_crash_handler_host_thread_name
#undef obs_win_crash_handler_host_symbol_name
#undef obs_win_crash_handler_host_sym_set_options
#undef obs_win_crash_handler_host_sym_refresh_module_list
#undef obs_win_crash_handler_host_sym_initialize_called
#undef obs_win_crash_handler_host_sym_initialize
#undef obs_win_crash_handler_host_stack_walk
#undef obs_win_crash_handler_host_snapshot_next
#undef obs_win_crash_handler_host_snapshot_first
#undef obs_win_crash_handler_host_set_frame_values
#undef obs_win_crash_handler_host_release_thread_name
#undef obs_win_crash_handler_host_release_id
#undef obs_win_crash_handler_host_read_thread_context
#undef obs_win_crash_handler_host_read_processor_name
#undef obs_win_crash_handler_host_prefix_thread_name
#undef obs_win_crash_handler_host_open_thread
#undef obs_win_crash_handler_host_open_processor_key
#undef obs_win_crash_handler_host_obs_version
#undef obs_win_crash_handler_host_module_name_for_address
#undef obs_win_crash_handler_host_main_trace
#undef obs_win_crash_handler_host_local_trace
#undef obs_win_crash_handler_host_load_dbghelp_symbol
#undef obs_win_crash_handler_host_load_dbghelp
#undef obs_win_crash_handler_host_is_debugger_present
#undef obs_win_crash_handler_host_is_64_bit
#undef obs_win_crash_handler_host_instruction_ptr
#undef init_instruction_data
#undef obs_win_crash_handler_host_has_sym_info
#undef obs_win_crash_handler_host_get_system_time
#undef obs_win_crash_handler_host_frame_values
#undef obs_win_crash_handler_host_exception_code
#undef obs_win_crash_handler_host_enumerate_modules
#undef obs_win_crash_handler_host_date_time
#undef obs_win_crash_handler_host_current_thread_id
#undef obs_win_crash_handler_host_current_process_id
#undef obs_win_crash_handler_host_create_thread_snapshot
#undef obs_win_crash_handler_host_close_thread
#undef obs_win_crash_handler_host_close_snapshot
#undef obs_win_crash_handler_host_close_processor_key
#undef obs_win_crash_handler_host_begin_exception
#undef obs_win_crash_handler_host_append_module_list_to_report
#undef obs_win_crash_handler_host_alloc_sym_info
#undef dstr_insert_ch
#undef dstr_cat_dstr
#undef dstr_copy
#undef obs_win_crash_handler_module_list_header
#undef obs_win_crash_handler_module_line
#undef obs_win_crash_handler_frame
#undef obs_win_crash_handler_thread_banner
#undef obs_win_crash_handler_header
#undef obs_win_crash_handler_mask_frame
#undef obs_win_crash_handler_thread_trace
#undef obs_win_crash_handler_pass_on
#undef obs_win_crash_report_name_prefix
#undef obs_win_crash_report_names_symbol
#undef obs_win_crash_report_contains

void oracle_win_crash_handler_body_run(uint32_t scenario)
{
	EXCEPTION_RECORD record = {0};
	CONTEXT context = {0};
	EXCEPTION_POINTERS pointers;

	g_scenario = (enum oracle_body_scenario)scenario;
	g_report[0] = '\0';
	g_report_len = 0u;
	g_trace[0] = '\0';
	g_trace_len = 0u;
	g_return_value = 0;
	g_bcrash_called = 0;
	g_install_count = 0;
	g_data = NULL;
	g_has_sym_info = true;
	g_main_index = 0u;
	g_local_index = 0u;
	g_snapshot_index = 0u;
	oracle_obs_win_crash_handler_inside_handler = false;
	oracle_obs_win_crash_handler_initialized = false;

	oracle_obs_win_crash_handler_initialize_crash_handler();
	oracle_obs_win_crash_handler_initialize_crash_handler();

	record.ExceptionCode = ORACLE_FIXED_EXCEPTION_CODE;
	pointers.ExceptionRecord = &record;
	pointers.ContextRecord = &context;
	if (setjmp(g_jmp) == 0) {
		LONG result = oracle_obs_win_crash_handler_exception_handler(&pointers);
		g_return_value = (int)result;
	} else {
		g_return_value = 0;
	}
}

const char *oracle_win_crash_handler_body_report(void)
{
	return g_report;
}

size_t oracle_win_crash_handler_body_report_len(void)
{
	return g_report_len;
}

const char *oracle_win_crash_handler_body_trace(void)
{
	return g_trace;
}

size_t oracle_win_crash_handler_body_trace_len(void)
{
	return g_trace_len;
}

int oracle_win_crash_handler_body_return_value(void)
{
	return g_return_value;
}

int oracle_win_crash_handler_body_bcrash_called(void)
{
	return g_bcrash_called;
}

int oracle_win_crash_handler_body_inside(void)
{
	return oracle_obs_win_crash_handler_inside_handler ? 1 : 0;
}

int oracle_win_crash_handler_body_install_count(void)
{
	return g_install_count;
}
