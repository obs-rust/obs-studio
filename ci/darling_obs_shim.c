/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Preload shim for running x86_64-apple-darwin OBS tests under headless Linux
 * Darling (darlinghq/darling master d1ecc759fb).
 *
 * Darling's CoreGraphics/HIToolbox frameworks lack TCC permission queries and
 * Carbon TIS keyboard layout services needed by libobs/obs-cocoa.m.h:659-670
 * (`obs_hotkeys_platform_init`). Preloading this dylib with
 * `DYLD_FORCE_FLAT_NAMESPACE=1` and `DYLD_INSERT_LIBRARIES` supplies safe,
 * leak-free stubs that satisfy both the C reference (OFF) and Rust hybrid (ON)
 * test suites without modifying product code.
 */
#include <CoreFoundation/CoreFoundation.h>
#include <dispatch/dispatch.h>
#include <stdbool.h>
#include <stdint.h>

bool CGPreflightListenEventAccess(void)
{
	return false;
}

bool CGRequestListenEventAccess(void)
{
	return false;
}

bool CGPreflightScreenCaptureAccess(void)
{
	return false;
}

bool CGRequestScreenCaptureAccess(void)
{
	return false;
}

/* CoreFoundation Copy rule: return a retained CF object so hotkeys_release()'s
 * CFRelease(platform->tis) is balanced and leak-free. */
void *TISCopyCurrentKeyboardLayoutInputSource(void)
{
	CFStringRef sentinel = CFSTR("com.apple.keylayout.US");
	CFRetain(sentinel);
	return (void *)sentinel;
}

/* CoreFoundation Get rule: return a singleton unretained value; callers retain
 * if they keep it (obs_hotkeys_platform_init retains layout_data and releases
 * it in hotkeys_release). */
void *TISGetInputSourceProperty(void *inputSource, CFStringRef propertyKey)
{
	(void)inputSource;
	if (propertyKey && CFGetTypeID(propertyKey) == CFStringGetTypeID() &&
	    CFEqual(propertyKey, CFSTR("TISPropertyInputSourceID"))) {
		return (void *)CFSTR("com.apple.keylayout.US");
	}

	/* Minimal zeroed UCKeyboardLayout buffer (valid header with 0 tables). */
	static uint8_t layout_buf[256] = {0};
	static CFDataRef layout_data = NULL;
	static dispatch_once_t once;
	dispatch_once(&once, ^{
		layout_data = CFDataCreateWithBytesNoCopy(kCFAllocatorDefault, layout_buf, sizeof(layout_buf),
							  kCFAllocatorNull);
	});
	return (void *)layout_data;
}
