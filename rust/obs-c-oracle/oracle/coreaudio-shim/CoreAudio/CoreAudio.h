/* Test-only stand-in for CoreAudio/CoreAudio.h: the oracle build compiles
 * libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h and its adapter and
 * libobs/audio-monitoring/osx/coreaudio-output.c.h and its adapter on every
 * host, so this shadows the Apple header with the types, selectors and calls
 * they use. The fake property stores live in oracle/coreaudio_enum_devices.c
 * and oracle/coreaudio_output.c. */
#pragma once

#include <stdint.h>

typedef int32_t OSStatus;
typedef uint32_t AudioDeviceID;
typedef uint32_t AudioObjectID;
typedef uint32_t UInt32;
typedef uint64_t UInt64;
typedef double Float64;

struct AudioObjectPropertyAddress {
	UInt32 mSelector;
	UInt32 mScope;
	UInt32 mElement;
};
typedef struct AudioObjectPropertyAddress AudioObjectPropertyAddress;

struct AudioBuffer {
	UInt32 mNumberChannels;
	UInt32 mDataByteSize;
	void *mData;
};
typedef struct AudioBuffer AudioBuffer;

struct AudioBufferList {
	UInt32 mNumberBuffers;
	struct AudioBuffer mBuffers[1];
};
typedef struct AudioBufferList AudioBufferList;

struct AudioStreamBasicDescription {
	Float64 mSampleRate;
	UInt32 mFormatID;
	UInt32 mFormatFlags;
	UInt32 mBytesPerPacket;
	UInt32 mFramesPerPacket;
	UInt32 mBytesPerFrame;
	UInt32 mChannelsPerFrame;
	UInt32 mBitsPerChannel;
	UInt32 mReserved;
};
typedef struct AudioStreamBasicDescription AudioStreamBasicDescription;

typedef struct AudioTimeStamp {
	Float64 mSampleTime;
	UInt64 mHostTime;
} AudioTimeStamp;

typedef OSStatus (*AudioDeviceIOProc)(AudioObjectID inDevice, const AudioTimeStamp *inNow,
				      const struct AudioBufferList *inInputData, const AudioTimeStamp *inInputTime,
				      struct AudioBufferList *outOutputData, const AudioTimeStamp *inOutputTime,
				      void *inClientData);
typedef AudioDeviceIOProc AudioDeviceIOProcID;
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
	kAudioHardwarePropertyTranslateUIDToDevice = 0x75696464,
	kAudioDevicePropertyStreams = 0x73746d23,
	kAudioDevicePropertyStreamFormat = 0x73666d74,
	kAudioDevicePropertyDeviceUID = 0x75696420,
	kAudioDevicePropertyDeviceNameCFString = 0x6c6e616d,
	kAudioFormatLinearPCM = 0x6c70636d,
	kAudioFormatFlagIsFloat = 1,
	kAudioFormatFlagIsPacked = 8,
};

OSStatus AudioObjectGetPropertyDataSize(AudioObjectID inObjectID, const AudioObjectPropertyAddress *inAddress,
					UInt32 inQualifierDataSize, const void *inQualifierData, UInt32 *outDataSize);
OSStatus AudioObjectGetPropertyData(AudioObjectID inObjectID, const AudioObjectPropertyAddress *inAddress,
				    UInt32 inQualifierDataSize, const void *inQualifierData, UInt32 *ioDataSize,
				    void *outData);
OSStatus AudioDeviceCreateIOProcID(AudioDeviceID inDevice, AudioDeviceIOProc inProc, void *inClientData,
				   AudioDeviceIOProcID *outProcID);
OSStatus AudioDeviceDestroyIOProcID(AudioDeviceID inDevice, AudioDeviceIOProcID inProcID);
OSStatus AudioDeviceStart(AudioDeviceID inDevice, AudioDeviceIOProcID inProcID);
OSStatus AudioDeviceStop(AudioDeviceID inDevice, AudioDeviceIOProcID inProcID);
