#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <string.h>

#include "libobs/obs-win-crash-handler-text.h"

/*
 * Characterization of the crash-report text of
 * libobs/obs-win-crash-handler.c, moved to
 * libobs/obs-win-crash-handler-text.c before its Rust port:
 * - obs_win_crash_handler_header(): the header;
 * - obs_win_crash_handler_thread_banner(): the thread banner;
 * - obs_win_crash_handler_frame(): one frame line;
 * - obs_win_crash_handler_module_line(): one module line;
 * - obs_win_crash_handler_module_list_header(): the module-list header.
 * Cases marked "characterized, not endorsed" are odd but real.
 *
 * The functions take no Windows type, so this test links the C source built
 * beside it, calls only them, and runs on every OS. dstr comes from libobs.
 */

static void header_x64(void **state)
{
	(void)state;
	struct dstr out = {0};

	obs_win_crash_handler_header(&out, 0xC0000005, "2026-12-14, 23:44:45", 0x7FF612340000, "c:\\obs\\obs64.exe",
				     "31.0.0", "64", 10, 0, 26100, "24H2", 1742, "64", "Intel(R) Core(TM) i9-13900K");
	assert_string_equal(out.array, "Unhandled exception: c0000005\r\n"
				       "Date/Time: 2026-12-14, 23:44:45\r\n"
				       "Fault address: 7FF612340000 (c:\\obs\\obs64.exe)\r\n"
				       "libobs version: 31.0.0 (64-bit)\r\n"
				       "Windows version: 10.0 build 26100 (release: 24H2; revision: 1742; 64-bit)\r\n"
				       "CPU: Intel(R) Core(TM) i9-13900K\r\n\r\n");
	dstr_free(&out);
}

static void header_x86_unknown_module_and_cpu(void **state)
{
	(void)state;
	struct dstr out = {0};

	obs_win_crash_handler_header(&out, 0x80000003, "2026-12-14, 23:44:45", 0x00401000, NULL, "31.0.0", "32", 6, 1,
				     7601, "", 0, "32", NULL);
	assert_string_equal(out.array, "Unhandled exception: 80000003\r\n"
				       "Date/Time: 2026-12-14, 23:44:45\r\n"
				       "Fault address: 401000 ((null))\r\n"
				       "libobs version: 31.0.0 (32-bit)\r\n"
				       "Windows version: 6.1 build 7601 (release: ; revision: 0; 32-bit)\r\n"
				       "CPU: (null)\r\n\r\n");
	dstr_free(&out);
}

static void thread_banner_x64(void **state)
{
	(void)state;
	struct dstr out = {0};

	obs_win_crash_handler_thread_banner(&out, 0x1A2C, " render thread", true, true);
	assert_string_equal(out.array, "\r\nThread 1A2C: render thread (Crashed)\r\n"
				       "Stack            EIP              Arg0             "
				       "Arg1             Arg2             Arg3             Address\r\n");
	dstr_free(&out);
}

static void thread_banner_x86_unnamed(void **state)
{
	(void)state;
	struct dstr out = {0};

	obs_win_crash_handler_thread_banner(&out, 0xFFFFFFFF, NULL, false, false);
	assert_string_equal(out.array, "\r\nThread FFFFFFFF:\r\n"
				       "Stack    EIP      Arg0     "
				       "Arg1     Arg2     Arg3     Address\r\n");
	dstr_free(&out);
}

static void frame_x64(void **state)
{
	(void)state;
	struct dstr out = {0};

	obs_win_crash_handler_frame(&out, true, 0x401000, 0x7FF612340000, 1, 2, 3, UINT64_MAX, "obs64.exe", "main",
				    0x1A);
	assert_string_equal(out.array, "0000000000401000 00007FF612340000 0000000000000001 0000000000000002 "
				       "0000000000000003 FFFFFFFFFFFFFFFF obs64.exe!main+0x1a\r\n");
	dstr_free(&out);
}

static void frame_x64_without_symbol(void **state)
{
	(void)state;
	struct dstr out = {0};

	/* characterized, not endorsed: without a symbol the line repeats the
	 * PC as the offset and ignores the passed one. */
	obs_win_crash_handler_frame(&out, true, 0x401000, 0x7FF612340ABC, 1, 2, 3, 4, "<unknown>", NULL, 0x99);
	assert_string_equal(out.array, "0000000000401000 00007FF612340ABC 0000000000000001 0000000000000002 "
				       "0000000000000003 0000000000000004 <unknown>!0x7ff612340abc\r\n");
	dstr_free(&out);
}

static void frame_x86(void **state)
{
	(void)state;
	struct dstr out = {0};

	obs_win_crash_handler_frame(&out, false, 0x401000, 0x7FF61234, 1, 2, 3, UINT32_MAX, "obs.exe", "frame", 0x10);
	assert_string_equal(out.array, "00401000 7FF61234 00000001 00000002 00000003 FFFFFFFF "
				       "obs.exe!frame+0x10\r\n");
	dstr_free(&out);
}

static void frame_x86_without_symbol(void **state)
{
	(void)state;
	struct dstr out = {0};

	obs_win_crash_handler_frame(&out, false, 0x401000, 0x401234, 1, 2, 3, 4, "obs.exe", NULL, 0x99);
	assert_string_equal(out.array, "00401000 00401234 00000001 00000002 00000003 00000004 "
				       "obs.exe!0x401234\r\n");
	dstr_free(&out);
}

static void module_line_x64(void **state)
{
	(void)state;
	struct dstr out = {0};

	obs_win_crash_handler_module_line(&out, true, 0x7FF612340000, 0x2000, "c:\\obs\\obs64.exe");
	assert_string_equal(out.array, "00007FF612340000-00007FF612342000 c:\\obs\\obs64.exe\r\n");
	dstr_free(&out);
}

static void module_line_x86(void **state)
{
	(void)state;
	struct dstr out = {0};

	obs_win_crash_handler_module_line(&out, false, 0x00400000, 0x10000, "obs.exe");
	assert_string_equal(out.array, "00400000-00410000 obs.exe\r\n");
	dstr_free(&out);
}

static void module_line_x64_wraps(void **state)
{
	(void)state;
	struct dstr out = {0};

	/* characterized, not endorsed: the end is base + size in uint64_t, so
	 * a module that ends past 2^64 wraps. */
	obs_win_crash_handler_module_line(&out, true, UINT64_MAX - 0xFFF, 0x2000, "wrap.dll");
	assert_string_equal(out.array, "FFFFFFFFFFFFF000-0000000000001000 wrap.dll\r\n");
	dstr_free(&out);
}

static void module_list_header_x64(void **state)
{
	(void)state;
	struct dstr out = {0};

	dstr_copy(&out, "prefix");
	obs_win_crash_handler_module_list_header(&out, true);
	assert_string_equal(out.array, "prefix\r\nLoaded modules:\r\n"
				       "Base Address                      Module\r\n");
	dstr_free(&out);
}

static void module_list_header_x86(void **state)
{
	(void)state;
	struct dstr out = {0};

	obs_win_crash_handler_module_list_header(&out, false);
	assert_string_equal(out.array, "\r\nLoaded modules:\r\n"
				       "Base Address      Module\r\n");
	dstr_free(&out);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(header_x64),
		cmocka_unit_test(header_x86_unknown_module_and_cpu),
		cmocka_unit_test(thread_banner_x64),
		cmocka_unit_test(thread_banner_x86_unnamed),
		cmocka_unit_test(frame_x64),
		cmocka_unit_test(frame_x64_without_symbol),
		cmocka_unit_test(frame_x86),
		cmocka_unit_test(frame_x86_without_symbol),
		cmocka_unit_test(module_line_x64),
		cmocka_unit_test(module_line_x86),
		cmocka_unit_test(module_line_x64_wraps),
		cmocka_unit_test(module_list_header_x64),
		cmocka_unit_test(module_list_header_x86),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
