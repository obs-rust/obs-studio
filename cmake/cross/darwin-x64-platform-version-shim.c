/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Minimal __isPlatformVersionAtLeast compatibility shim for mac-x64 cross-links
 * when soldr does not ship a Darwin x86_64 libclang_rt.osx.a archive.
 *
 * Clang lowers `@available(macOS X.Y, *)` / `__builtin_available(...)` (used by
 * plugins/mac-videotoolbox/encoder.c.h in the 6 test_vt_* tests) to a call to
 * __isPlatformVersionAtLeast(platform, major, minor, subminor).
 */
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/sysctl.h>

int32_t __isPlatformVersionAtLeast(uint32_t platform, uint32_t major, uint32_t minor, uint32_t subminor)
{
	(void)platform;
	char version[64] = {0};
	size_t len = sizeof(version) - 1;
	uint32_t cur_major = 13;
	uint32_t cur_minor = 0;
	uint32_t cur_sub = 0;
	if (sysctlbyname("kern.osproductversion", version, &len, NULL, 0) == 0 && len > 0) {
		(void)sscanf(version, "%" SCNu32 ".%" SCNu32 ".%" SCNu32, &cur_major, &cur_minor, &cur_sub);
	}
	if (cur_major != major)
		return cur_major > major ? 1 : 0;
	if (cur_minor != minor)
		return cur_minor > minor ? 1 : 0;
	return cur_sub >= subminor ? 1 : 0;
}
