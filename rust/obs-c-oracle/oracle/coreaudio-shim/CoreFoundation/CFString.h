/* Test-only stand-in for CoreFoundation/CFString.h: the oracle build compiles
 * libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h and its adapter and
 * libobs/audio-monitoring/osx/coreaudio-output.c.h and its adapter on every
 * host, so this shadows the Apple header with the type, encoding, constant
 * and calls they use. The fake CFString and CFRelease live in
 * oracle/coreaudio_enum_devices.c and oracle/coreaudio_output.c. */
#pragma once

#include <stdint.h>

typedef const struct __oracle_cfstring *CFStringRef;
typedef uint32_t CFStringEncoding;
typedef unsigned char UInt8;
typedef unsigned char Boolean;
typedef long CFIndex;

enum {
	kCFStringEncodingUTF8 = 0x08000100,
};

CFStringRef CFStringCreateWithBytes(const void *alloc, const UInt8 *bytes, CFIndex numBytes, CFStringEncoding encoding,
				    Boolean isExternalRepresentation);
void CFRelease(CFStringRef cfstr);
