/* Test-only stand-in for CoreAudio/CoreAudio.h: the oracle build compiles
 * libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h and its adapter on
 * every host, so this shadows the Apple header with the types, selectors and
 * two calls they use. The fake property store lives in
 * oracle/coreaudio_enum_devices.c. */
#pragma once

#include <stdint.h>

typedef int32_t OSStatus;
typedef uint32_t AudioDeviceID;
typedef uint32_t AudioObjectID;
typedef uint32_t UInt32;

struct AudioObjectPropertyAddress {
	UInt32 mSelector;
	UInt32 mScope;
	UInt32 mElement;
};
typedef struct AudioObjectPropertyAddress AudioObjectPropertyAddress;

enum {
	noErr = 0,
	kAudioObjectUnknown = 0,
	kAudioObjectSystemObject = 1,
	kAudioObjectPropertyScopeGlobal = 0x676c6f62,
	kAudioDevicePropertyScopeOutput = 0x6f757470,
	kAudioObjectPropertyElementMain = 0,
	kAudioHardwarePropertyDevices = 0x64657623,
	kAudioHardwarePropertyDefaultOutputDevice = 0x644f7574,
	kAudioHardwarePropertyDefaultSystemOutputDevice = 0x64537973,
	kAudioDevicePropertyStreams = 0x73746d23,
	kAudioDevicePropertyDeviceUID = 0x75696420,
	kAudioDevicePropertyDeviceNameCFString = 0x6c6e616d,
};

OSStatus AudioObjectGetPropertyDataSize(AudioObjectID inObjectID, const AudioObjectPropertyAddress *inAddress,
					UInt32 inQualifierDataSize, const void *inQualifierData, UInt32 *outDataSize);
OSStatus AudioObjectGetPropertyData(AudioObjectID inObjectID, const AudioObjectPropertyAddress *inAddress,
				    UInt32 inQualifierDataSize, const void *inQualifierData, UInt32 *ioDataSize,
				    void *outData);
