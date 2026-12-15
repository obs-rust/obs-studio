#include "plugins/obs-nvenc/build/obs-nvenc-caps-cache-windows.pch.h"

/* What obs-nvenc-test's answer depends on, on Windows: the NVIDIA driver (its
 * NVENC and CUDA user-mode libraries change with every driver install), the
 * NVIDIA display adapters and the test program itself. Skipping the test when
 * none of them changed saves about a third of a second at every start. */

static bool append(char *key, size_t size, size_t *len, const char *text)
{
	size_t n = strlen(text);
	if (*len + n + 1 > size)
		return false;
	memcpy(key + *len, text, n + 1);
	*len += n;
	return true;
}

/* " name=size:mtime" for path, or false when it is missing. */
static bool append_file(char *key, size_t size, size_t *len, const char *name, const char *path)
{
	struct _stat64 st;
	if (_stat64(path, &st) != 0)
		return false;

	char part[256];
	snprintf(part, sizeof(part), " %s=%lld:%lld", name, (long long)st.st_size, (long long)st.st_mtime);
	return append(key, size, len, part);
}

char *nvenc_caps_cache_key(const char *sys_root, const char *test_exe)
{
	char system_dir[MAX_PATH];
	if (sys_root && *sys_root) {
		snprintf(system_dir, sizeof(system_dir), "%s/Windows/System32", sys_root);
	} else {
		UINT n = GetSystemDirectoryA(system_dir, (UINT)sizeof(system_dir));
		if (n == 0 || n >= sizeof(system_dir))
			return NULL;
	}

	char nvenc_dll[MAX_PATH + 32];
	char cuda_dll[MAX_PATH + 32];
	snprintf(nvenc_dll, sizeof(nvenc_dll), "%s\\nvEncodeAPI64.dll", system_dir);
	snprintf(cuda_dll, sizeof(cuda_dll), "%s\\nvcuda.dll", system_dir);

	char key[4096];
	size_t len = 0;
	key[0] = '\0';
	bool ok = test_exe && append(key, sizeof(key), &len, "win") &&
		  append_file(key, sizeof(key), &len, "nvenc", nvenc_dll) &&
		  append_file(key, sizeof(key), &len, "cuda", cuda_dll) &&
		  append_file(key, sizeof(key), &len, "test", test_exe);
	if (!ok)
		return NULL;

	/* Every NVIDIA display adapter, in enumeration order. */
	bool found = false;
	DISPLAY_DEVICEA dev;
	for (DWORD i = 0;; i++) {
		memset(&dev, 0, sizeof(dev));
		dev.cb = sizeof(dev);
		if (!EnumDisplayDevicesA(NULL, i, &dev, 0))
			break;
		if (strstr(dev.DeviceID, "VEN_10DE") == NULL)
			continue;

		char part[192];
		snprintf(part, sizeof(part), " gpu=%.128s", dev.DeviceID);
		/* One adapter drives several outputs: list each device once. */
		if (strstr(key, part) != NULL)
			continue;
		if (!append(key, sizeof(key), &len, part))
			return NULL;
		found = true;
	}

	return found ? bstrdup(key) : NULL;
}
