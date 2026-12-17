/* Test-only stand-in for AudioToolbox/AudioQueue.h: the oracle build compiles
 * libobs/audio-monitoring/osx/coreaudio-output.c.h and its adapter on every
 * host, so this shadows the Apple header with the types, constants and calls
 * they use. The fake queues live in oracle/coreaudio_output.c. */
#pragma once

#include <CoreAudio/CoreAudio.h>
#include <CoreFoundation/CFString.h>
#include <stdint.h>

typedef float Float32;
typedef uint32_t AudioQueuePropertyID;
typedef uint32_t AudioQueueParameterID;

struct opaque_audio_queue;
typedef struct opaque_audio_queue *AudioQueueRef;

struct AudioQueueBuffer {
	UInt32 mAudioDataBytesCapacity;
	void *mAudioData;
	UInt32 mAudioDataByteSize;
	void *mUserData;
};
typedef struct AudioQueueBuffer *AudioQueueBufferRef;

typedef void (*AudioQueueOutputCallback)(void *inUserData, AudioQueueRef inAQ, AudioQueueBufferRef inBuffer);

struct AudioStreamPacketDescription;

enum {
	kAudioQueueProperty_CurrentDevice = 0x61716364,
	kAudioQueueParam_Volume = 1,
};

OSStatus AudioQueueNewOutput(const AudioStreamBasicDescription *inFormat, AudioQueueOutputCallback inCallback,
			     void *inUserData, void *inRunLoop, void *inRunLoopMode, UInt32 inFlags,
			     AudioQueueRef *outAQ);
OSStatus AudioQueueDispose(AudioQueueRef inAQ, Boolean immediate);
OSStatus AudioQueueAllocateBuffer(AudioQueueRef inAQ, UInt32 inBufferSize, AudioQueueBufferRef *outBuffer);
OSStatus AudioQueueFreeBuffer(AudioQueueRef inAQ, AudioQueueBufferRef inBuffer);
OSStatus AudioQueueSetProperty(AudioQueueRef inAQ, AudioQueuePropertyID inPropertyID, const void *inData,
			       UInt32 inDataSize);
OSStatus AudioQueueSetParameter(AudioQueueRef inAQ, AudioQueueParameterID inParamID, Float32 inValue);
OSStatus AudioQueueStart(AudioQueueRef inAQ, const AudioTimeStamp *inStartTime);
OSStatus AudioQueuePause(AudioQueueRef inAQ);
OSStatus AudioQueueStop(AudioQueueRef inAQ, Boolean immediate);
OSStatus AudioQueueEnqueueBuffer(AudioQueueRef inAQ, AudioQueueBufferRef inBuffer, UInt32 inNumPacketDescriptions,
				 const struct AudioStreamPacketDescription *inPacketDescriptions);
