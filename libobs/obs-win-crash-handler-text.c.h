#include "libobs/build/libobs-ported-win-crash-handler-text.pch.h"

#define SUCCESS_FORMAT_64                                                                    \
	"%016" PRIX64 " %016" PRIX64 " %016" PRIX64 " %016" PRIX64 " "                    \
	"%016" PRIX64 " %016" PRIX64 " %s!%s+0x%" PRIx64 "\r\n"
#define FAIL_FORMAT_64                                                                       \
	"%016" PRIX64 " %016" PRIX64 " %016" PRIX64 " %016" PRIX64 " "                    \
	"%016" PRIX64 " %016" PRIX64 " %s!0x%" PRIx64 "\r\n"
#define SUCCESS_FORMAT_32                                                                    \
	"%8.8" PRIX64 " %8.8" PRIX64 " %8.8" PRIX64 " %8.8" PRIX64 " "                   \
	"%8.8" PRIX64 " %8.8" PRIX64 " %s!%s+0x%" PRIx64 "\r\n"
#define FAIL_FORMAT_32                                                                       \
	"%8.8" PRIX64 " %8.8" PRIX64 " %8.8" PRIX64 " %8.8" PRIX64 " "                   \
	"%8.8" PRIX64 " %8.8" PRIX64 " %s!0x%" PRIx64 "\r\n"

#define TRACE_TOP_64                                                                         \
	"Stack            EIP              Arg0             "                                \
	"Arg1             Arg2             Arg3             Address\r\n"
#define TRACE_TOP_32                                                                         \
	"Stack    EIP      Arg0     "                                                        \
	"Arg1     Arg2     Arg3     Address\r\n"

void obs_win_crash_handler_header(struct dstr *str, unsigned int exception_code, const char *date_time,
				  uint64_t fault_address, const char *module_name, const char *obs_version,
				  const char *obs_bitness, int win_major, int win_minor, int win_build,
				  const char *release_id, int win_revision, const char *windows_bitness,
				  const char *cpu_info)
{
	dstr_catf(str,
		  "Unhandled exception: %x\r\n"
		  "Date/Time: %s\r\n"
		  "Fault address: %" PRIX64 " (%s)\r\n"
		  "libobs version: %s (%s-bit)\r\n"
		  "Windows version: %d.%d build %d (release: %s; revision: %d; "
		  "%s-bit)\r\n"
		  "CPU: %s\r\n\r\n",
		  exception_code, date_time, fault_address, module_name ? module_name : "(null)", obs_version,
		  obs_bitness, win_major, win_minor, win_build, release_id ? release_id : "(null)", win_revision,
		  windows_bitness, cpu_info ? cpu_info : "(null)");
}

void obs_win_crash_handler_thread_banner(struct dstr *str, uint32_t thread_id, const char *thread_name, bool crashed,
					 bool is_64_bit)
{
	dstr_catf(str, "\r\nThread %lX:%s%s\r\n%s", (unsigned long)thread_id, thread_name ? thread_name : "",
		  crashed ? " (Crashed)" : "", is_64_bit ? TRACE_TOP_64 : TRACE_TOP_32);
}

void obs_win_crash_handler_frame(struct dstr *str, bool is_64_bit, uint64_t stack, uint64_t pc, uint64_t arg0,
				 uint64_t arg1, uint64_t arg2, uint64_t arg3, const char *module, const char *symbol,
				 uint64_t symbol_offset)
{
	if (symbol) {
		if (is_64_bit) {
			dstr_catf(str, SUCCESS_FORMAT_64, stack, pc, arg0, arg1, arg2, arg3, module, symbol,
				  symbol_offset);
		} else {
			dstr_catf(str, SUCCESS_FORMAT_32, stack, pc, arg0, arg1, arg2, arg3, module, symbol,
				  symbol_offset);
		}
	} else {
		if (is_64_bit) {
			dstr_catf(str, FAIL_FORMAT_64, stack, pc, arg0, arg1, arg2, arg3, module, pc);
		} else {
			dstr_catf(str, FAIL_FORMAT_32, stack, pc, arg0, arg1, arg2, arg3, module, pc);
		}
	}
}

void obs_win_crash_handler_module_line(struct dstr *str, bool is_64_bit, uint64_t base, uint32_t size, const char *name)
{
	if (is_64_bit) {
		dstr_catf(str, "%016" PRIX64 "-%016" PRIX64 " %s\r\n", base, base + (uint64_t)size, name);
	} else {
		dstr_catf(str, "%08" PRIX64 "-%08" PRIX64 " %s\r\n", base, base + (uint64_t)size, name);
	}
}

void obs_win_crash_handler_module_list_header(struct dstr *str, bool is_64_bit)
{
	dstr_cat(str, "\r\nLoaded modules:\r\n");
	dstr_cat(str, is_64_bit ? "Base Address                      Module\r\n" : "Base Address      Module\r\n");
}

#undef SUCCESS_FORMAT_64
#undef FAIL_FORMAT_64
#undef SUCCESS_FORMAT_32
#undef FAIL_FORMAT_32
#undef TRACE_TOP_64
#undef TRACE_TOP_32
