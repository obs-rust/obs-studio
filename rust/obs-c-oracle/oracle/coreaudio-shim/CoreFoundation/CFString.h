/* Test-only stand-in for CoreFoundation/CFString.h: the oracle build compiles
 * libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h and its adapter on
 * every host, so this shadows the Apple header with the one type and
 * constant they use. The fake CFString and CFRelease live in
 * oracle/coreaudio_enum_devices.c. */
#pragma once

#include <stdint.h>

typedef const struct __oracle_cfstring *CFStringRef;
typedef uint32_t CFStringEncoding;

enum {
	kCFStringEncodingUTF8 = 0x08000100,
};

void CFRelease(CFStringRef cfstr);
