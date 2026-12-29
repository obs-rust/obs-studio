#include "plugins/win-capture/build/win-capture-inject-helper.pch.h"

enum obs_gc_inject_start_result obs_gc_start_inject_helper(const char *inject_path, const char *hook_dll,
							   bool anti_cheat, DWORD target_id, HANDLE *process,
							   DWORD *error)
{
	wchar_t *command_line_w = NULL;
	wchar_t *inject_path_w = NULL;
	wchar_t *hook_dll_w = NULL;
	PROCESS_INFORMATION pi = {0};
	STARTUPINFOW si = {0};
	enum obs_gc_inject_start_result result = OBS_GC_INJECT_CREATE_FAILED;

	char *abs_inject_path = os_get_abs_path_ptr(inject_path);
	char *abs_hook_dll = os_get_abs_path_ptr(hook_dll);

	os_utf8_to_wcs_ptr(abs_inject_path, 0, &inject_path_w);
	os_utf8_to_wcs_ptr(abs_hook_dll, 0, &hook_dll_w);

	bfree(abs_inject_path);
	bfree(abs_hook_dll);

	if (!inject_path_w || !hook_dll_w) {
		result = OBS_GC_INJECT_PATHS_NOT_CONVERTED;
		goto cleanup;
	}

	command_line_w = obs_gc_build_inject_command_line(inject_path_w, hook_dll_w, anti_cheat, target_id);
	if (!command_line_w) {
		result = OBS_GC_INJECT_NO_COMMAND_LINE;
		goto cleanup;
	}

	si.cb = sizeof(si);

	if (CreateProcessW(inject_path_w, command_line_w, NULL, NULL, false, CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) {
		CloseHandle(pi.hThread);
		*process = pi.hProcess;
		result = OBS_GC_INJECT_STARTED;
	} else {
		*error = GetLastError();
	}

cleanup:
	free(command_line_w);
	bfree(inject_path_w);
	bfree(hook_dll_w);
	return result;
}
