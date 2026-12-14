/* Hybrid C adapter for the metadata port: the obfuscated `kernel32` /
 * `open_process` pair copied from window-helpers-metadata.c, behind one
 * function the Rust host calls. The C reference keeps its own static copy in
 * window-helpers-metadata.c.h; this translation unit is separate so the two
 * static names do not collide. */

#include "libobs/build/libobs-ported-window-helpers-metadata-windows.pch.h"

/* The Rust host's entry point, declared before its definition for
 * -Wmissing-prototypes: the oracle compiles this file on its own. */
HANDLE ms_window_helpers_metadata_open_process(DWORD process_id);

static HMODULE kernel32(void)
{
	static HMODULE kernel32_handle = NULL;
	if (!kernel32_handle)
		kernel32_handle = GetModuleHandleA("kernel32");
	return kernel32_handle;
}

static inline HANDLE open_process(DWORD desired_access, bool inherit_handle, DWORD process_id)
{
	typedef HANDLE(WINAPI * PFN_OpenProcess)(DWORD, BOOL, DWORD);
	static PFN_OpenProcess open_process_proc = NULL;
	if (!open_process_proc) {
		/* ms_get_obfuscated_func() yields a `void *` and the target is a
		 * function pointer; ISO C forbids the direct conversion, so copy
		 * the address through memory the way GET_DBGHELP_IMPORT
		 * (obs-win-crash-handler.c.h) does. */
		void *address = ms_get_obfuscated_func(kernel32(), "B}caZyah`~q", 0x2D5BEBAF6DDULL);
		memcpy(&open_process_proc, &address, sizeof(open_process_proc));
	}

	return open_process_proc(desired_access, inherit_handle, process_id);
}

HANDLE ms_window_helpers_metadata_open_process(DWORD process_id)
{
	return open_process(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id);
}
