#include "plugins/mac-capture/build/mac-capture.pch.h"

#define PROPERTY_DEFAULT_DEVICE kAudioHardwarePropertyDefaultInputDevice
#define PROPERTY_FORMATS kAudioStreamPropertyAvailablePhysicalFormats

#define SCOPE_OUTPUT kAudioUnitScope_Output
#define SCOPE_INPUT kAudioUnitScope_Input
#define SCOPE_GLOBAL kAudioUnitScope_Global

#define BUS_OUTPUT 0
#define BUS_INPUT 1

#define set_property AudioUnitSetProperty
#define get_property AudioUnitGetProperty

#define TEXT_AUDIO_INPUT obs_module_text("CoreAudio.InputCapture");
#define TEXT_AUDIO_OUTPUT obs_module_text("CoreAudio.OutputCapture");
#define TEXT_DEVICE obs_module_text("CoreAudio.Device")
#define TEXT_DEVICE_DEFAULT obs_module_text("CoreAudio.Device.Default")

enum {
	COREAUDIO_RT_RING_CAPACITY_FRAMES = 32768,
	COREAUDIO_RT_CHUNK_FRAMES = 512,
};

struct coreaudio_data {
	char *device_name;
	char *device_uid;
	AudioUnit unit;
	AudioDeviceID device_id;
	AudioBufferList *buf_list;
	bool au_initialized;
	bool active;
	bool default_device;
	bool input;
	bool no_devices;

	uint32_t available_channels;
	char **channel_names;
	int32_t *channel_map;
	uint32_t buffer_frame_size;
	uint32_t channel_offset;

	uint32_t sample_rate;
	enum audio_format format;
	enum speaker_layout speakers;
	bool enable_downmix;
	bool legacy_audioqueue;

	/* Lock-free RT decoupling (#6353): zero locks/allocs/logs on CoreAudio RT thread. */
	bool use_rt_ring;
	uint32_t rt_channels;
	struct spsc_fifo rt_rings[MAX_AUDIO_CHANNELS];
	uint64_t rt_last_timestamp;
	volatile long rt_render_errors;
	volatile long rt_overruns;
	volatile bool rt_running;
	os_sem_t *rt_sem;
	pthread_t consumer_thread;
	bool consumer_started;

	pthread_t reconnect_thread;
	os_event_t *exit_event;
	struct coreaudio_wake *wake;
	volatile bool reconnecting;
	unsigned long retry_time;
	struct coreaudio_retry retry;

	obs_source_t *source;
};

static bool get_default_output_device(struct coreaudio_data *ca)
{
	struct device_list list;

	memset(&list, 0, sizeof(struct device_list));
	coreaudio_enum_devices(&list, false);

	if (!list.items.num) {
		return false;
	}

	bfree(ca->device_uid);
	ca->device_uid = bstrdup(list.items.array[0].value.array);

	device_list_free(&list);
	return true;
}

static bool find_device_id_by_uid(struct coreaudio_data *ca)
{
	UInt32 size = sizeof(AudioDeviceID);
	CFStringRef cf_uid = NULL;
	CFStringRef qual = NULL;
	UInt32 qual_size = 0;
	OSStatus stat;
	bool success;

	AudioObjectPropertyAddress addr = {.mScope = kAudioObjectPropertyScopeGlobal,
					   .mElement = kAudioObjectPropertyElementMain};

	if (!ca->device_uid) {
		ca->device_uid = bstrdup("default");
	}

	ca->default_device = false;
	ca->no_devices = false;

	/* have to do this because mac output devices don't actually exist */
	if (astrcmpi(ca->device_uid, "default") == 0) {
		if (ca->input) {
			ca->default_device = true;
		} else {
			if (!get_default_output_device(ca)) {
				ca->no_devices = true;
				return false;
			}
		}
	}

	cf_uid = CFStringCreateWithCString(NULL, ca->device_uid, kCFStringEncodingUTF8);

	if (ca->default_device) {
		addr.mSelector = kAudioHardwarePropertyDefaultInputDevice;
		stat = AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, qual_size, &qual, &size,
						  &ca->device_id);
		success = (stat == noErr);
	} else {
		success = coreaudio_get_device_id(cf_uid, &ca->device_id);
	}

	if (cf_uid) {
		CFRelease(cf_uid);
	}

	return success;
}

static inline void ca_warn(struct coreaudio_data *ca, const char *func, const char *format, ...)
{
	va_list args;
	struct dstr str = {0};

	va_start(args, format);

	dstr_printf(&str, "[%s]:[device '%s'] ", func, ca->device_name);
	/* Pass-through of the caller's format string. */
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wformat-nonliteral"
	dstr_vcatf(&str, format, args);
#pragma GCC diagnostic pop
	blog(LOG_WARNING, "%s", str.array);
	dstr_free(&str);

	va_end(args);
}

static inline bool ca_success(OSStatus stat, struct coreaudio_data *ca, const char *func, const char *action)
{
	if (stat != noErr) {
		blog(LOG_WARNING, "[%s]:[device '%s'] %s failed: %d", func, ca->device_name, action, (int)stat);
		return false;
	}

	return true;
}

enum coreaudio_io_type {
	IO_TYPE_INPUT,
	IO_TYPE_OUTPUT,
};

static inline bool enable_io(struct coreaudio_data *ca, enum coreaudio_io_type type, bool enable)
{
	UInt32 enable_int = enable;
	return set_property(ca->unit, kAudioOutputUnitProperty_EnableIO,
			    (type == IO_TYPE_INPUT) ? SCOPE_INPUT : SCOPE_OUTPUT,
			    (type == IO_TYPE_INPUT) ? BUS_INPUT : BUS_OUTPUT, &enable_int, sizeof(enable_int));
}

static inline enum speaker_layout convert_ca_speaker_layout(UInt32 channels)
{
	switch (channels) {
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	case 8:
		return SPEAKERS_7POINT1;
	}
	return SPEAKERS_UNKNOWN;
}

static inline enum audio_format convert_ca_format(UInt32 format_flags, UInt32 bits)
{
	bool planar = (format_flags & kAudioFormatFlagIsNonInterleaved) != 0;

	if (format_flags & kAudioFormatFlagIsFloat) {
		return planar ? AUDIO_FORMAT_FLOAT_PLANAR : AUDIO_FORMAT_FLOAT;
	}

	if (!(format_flags & kAudioFormatFlagIsSignedInteger) && bits == 8) {
		return planar ? AUDIO_FORMAT_U8BIT_PLANAR : AUDIO_FORMAT_U8BIT;
	}

	/* not float?  not signed int?  no clue, fail */
	if ((format_flags & kAudioFormatFlagIsSignedInteger) == 0) {
		return AUDIO_FORMAT_UNKNOWN;
	}

	if (bits == 16) {
		return planar ? AUDIO_FORMAT_16BIT_PLANAR : AUDIO_FORMAT_16BIT;
	} else if (bits == 32) {
		return planar ? AUDIO_FORMAT_32BIT_PLANAR : AUDIO_FORMAT_32BIT;
	}

	return AUDIO_FORMAT_UNKNOWN;
}

static char *sanitize_device_name(char *name)
{
	const size_t max_len = 64;
	size_t len = strlen(name);
	char buf[64];
	size_t out_idx = 0;

	for (size_t i = len > max_len ? len - max_len : 0; i < len; i++) {
		char c = name[i];
		if (isalnum(c)) {
			buf[out_idx++] = name[i];
		}
		if (c == '-' || c == ' ' || c == '_' || c == ':') {
			buf[out_idx++] = '_';
		}
	}
	return bstrdup_n(buf, out_idx);
}

static char **coreaudio_get_channel_names(struct coreaudio_data *ca)
{
	/* A device with no capture stream reports zero channels, and bzalloc(0) is a
	 * deliberate crash in libobs (#2482). Callers index this only up to
	 * available_channels, which is zero here. */
	if (!ca->available_channels) {
		return NULL;
	}

	char **channel_names = bzalloc(sizeof(char *) * ca->available_channels);

	for (uint32_t i = 0; i < ca->available_channels; i++) {
		CFStringRef cf_chan_name = NULL;
		UInt32 dataSize = sizeof(cf_chan_name);
		AudioObjectPropertyAddress pa;
		pa.mSelector = kAudioObjectPropertyElementName;
		pa.mScope = kAudioDevicePropertyScopeInput;
		pa.mElement = i + 1;
		OSStatus stat = AudioObjectGetPropertyData(ca->device_id, &pa, 0, NULL, &dataSize, &cf_chan_name);

		struct dstr name;
		dstr_init(&name);
		if (ca_success(stat, ca, "coreaudio_init_format", "get channel names") &&
		    CFStringGetLength(cf_chan_name)) {

			char *channelName = cfstr_copy_cstr(cf_chan_name, kCFStringEncodingUTF8);

			dstr_printf(&name, "%s", channelName);

			if (channelName) {
				bfree(channelName);
			}
		} else {
			dstr_printf(&name, "%s %d", obs_module_text("CoreAudio.Channel.Device"), i + 1);
		}
		channel_names[i] = bstrdup_n(name.array, name.len);
		dstr_free(&name);

		if (cf_chan_name) {
			CFRelease(cf_chan_name);
		}
	}
	return channel_names;
}

static bool coreaudio_init_format(struct coreaudio_data *ca)
{
	AudioStreamBasicDescription desc;
	AudioStreamBasicDescription inputDescription;
	OSStatus stat;
	UInt32 size;
	struct obs_audio_info aoi;
	if (!obs_get_audio_info(&aoi)) {
		blog(LOG_WARNING, "No active audio");
		return false;
	}
	ca->speakers = aoi.speakers;
	uint32_t channels = get_audio_channels(ca->speakers);

	size = sizeof(inputDescription);
	stat = get_property(ca->unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 1, &inputDescription,
			    &size);

	if (!ca_success(stat, ca, "coreaudio_init_format", "get input device format")) {
		return false;
	}

	stat = get_property(ca->unit, kAudioUnitProperty_StreamFormat, SCOPE_OUTPUT, BUS_INPUT, &desc, &size);
	if (!ca_success(stat, ca, "coreaudio_init_format", "get input format")) {
		return false;
	}

	/* A pure output device (the built-in speakers while they are the system
	 * default output) answers the query above with noErr and zero channels; it has
	 * no capture stream at all. Taking that count into the channel-name
	 * allocation crashed OBS while the scene collection was loading (#2482). */
	if (!coreaudio_capture_format(inputDescription.mChannelsPerFrame, MAX_DEVICE_INPUT_CHANNELS,
				      &ca->available_channels)) {
		ca_warn(ca, "coreaudio_init_format", "no capture stream: %u channels at %g Hz",
			(unsigned int)inputDescription.mChannelsPerFrame, inputDescription.mSampleRate);
		return false;
	}

	ca->channel_names = coreaudio_get_channel_names(ca);

	if (ca->enable_downmix) {
		blog(LOG_INFO, "Downmix enabled: %d to %d channels.", ca->available_channels, channels);
		desc.mChannelsPerFrame = ca->available_channels;
	} else {
		// Mute any channels mapped in config that we don't really have
		char *sep = "";
		struct dstr cm_str;
		dstr_init(&cm_str);
		for (size_t i = 0; i < channels; i++) {
			dstr_cat(&cm_str, sep);
			if (ca->channel_map[i] >= (int32_t)ca->available_channels) {
				ca->channel_map[i] = -1;
			}
			dstr_catf(&cm_str, "%d", ca->channel_map[i]);
			sep = ",";
		}
		blog(LOG_INFO, "Channel map enabled: [%s] (%d channels available)", cm_str.array,
		     ca->available_channels);
		dstr_free(&cm_str);

		stat = set_property(ca->unit, kAudioOutputUnitProperty_ChannelMap, SCOPE_OUTPUT, BUS_INPUT,
				    ca->channel_map, sizeof(SInt32) * channels);
		if (!ca_success(stat, ca, "coreaudio_init_format", "set channel map")) {
			return false;
		}

		desc.mChannelsPerFrame = channels;
	}

	desc.mSampleRate = inputDescription.mSampleRate;

	stat = set_property(ca->unit, kAudioUnitProperty_StreamFormat, SCOPE_OUTPUT, BUS_INPUT, &desc, size);
	if (!ca_success(stat, ca, "coreaudio_init_format", "set output format")) {
		return false;
	}

	if (desc.mFormatID != kAudioFormatLinearPCM) {
		ca_warn(ca, "coreaudio_init_format", "format is not PCM");
		return false;
	}

	ca->format = convert_ca_format(desc.mFormatFlags, desc.mBitsPerChannel);
	if (ca->format == AUDIO_FORMAT_UNKNOWN) {
		ca_warn(ca, "coreaudio_init_format",
			"unknown format flags: "
			"%u, bits: %u",
			(unsigned int)desc.mFormatFlags, (unsigned int)desc.mBitsPerChannel);
		return false;
	}

	ca->sample_rate = (uint32_t)desc.mSampleRate;

	return true;
}

static bool coreaudio_init_buffer(struct coreaudio_data *ca)
{
	UInt32 bufferSizeFrames;
	UInt32 bufferSizeBytes;
	UInt32 propertySize;
	OSStatus err = noErr;

	if (ca->buffer_frame_size > 0) {
		AudioValueRange range = {0.0, 0.0};
		UInt32 rangeSize = sizeof(range);
		AudioObjectPropertyAddress rangeAddr = {kAudioDevicePropertyBufferFrameSizeRange,
							kAudioObjectPropertyScopeGlobal,
							kAudioObjectPropertyElementMain};
		UInt32 targetFrames = ca->buffer_frame_size;
		if (AudioObjectGetPropertyData(ca->device_id, &rangeAddr, 0, NULL, &rangeSize, &range) == noErr &&
		    range.mMinimum > 0.0 && range.mMaximum >= range.mMinimum) {
			if ((Float64)targetFrames < range.mMinimum) {
				targetFrames = (UInt32)range.mMinimum;
			}
			if ((Float64)targetFrames > range.mMaximum) {
				targetFrames = (UInt32)range.mMaximum;
			}
		}
		AudioObjectPropertyAddress sizeAddr = {kAudioDevicePropertyBufferFrameSize,
						       kAudioObjectPropertyScopeGlobal,
						       kAudioObjectPropertyElementMain};
		OSStatus setStat = AudioObjectSetPropertyData(ca->device_id, &sizeAddr, 0, NULL, sizeof(targetFrames),
							      &targetFrames);
		if (setStat == noErr) {
			blog(LOG_INFO, "coreaudio: set buffer frame size to %u frames on '%s'",
			     (unsigned int)targetFrames, ca->device_name);
		}
	}

	propertySize = sizeof(bufferSizeFrames);
	err = AudioUnitGetProperty(ca->unit, kAudioDevicePropertyBufferFrameSize, kAudioUnitScope_Global, 0,
				   &bufferSizeFrames, &propertySize);

	if (!ca_success(err, ca, "coreaudio_init_buffer", "get buffer frame size")) {
		return false;
	}

	bufferSizeBytes = bufferSizeFrames * sizeof(Float32);

	AudioStreamBasicDescription streamDescription;
	propertySize = sizeof(streamDescription);
	err = AudioUnitGetProperty(ca->unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 1,
				   &streamDescription, &propertySize);

	if (!ca_success(err, ca, "coreaudio_init_buffer", "get stream format")) {
		return false;
	}

	if (!ca->enable_downmix) {
		streamDescription.mChannelsPerFrame = get_audio_channels(ca->speakers);
	}

	Float64 rate = 0.0;
	propertySize = sizeof(Float64);
	AudioObjectPropertyAddress propertyAddress = {kAudioDevicePropertyNominalSampleRate,
						      kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};

	err = AudioObjectGetPropertyData(ca->device_id, &propertyAddress, 0, NULL, &propertySize, &rate);

	if (!ca_success(err, ca, "coreaudio_init_buffer", "get input sample rate")) {
		return false;
	}

	streamDescription.mSampleRate = rate;

	/* Keep the existing int-sized buffer-list length at the allocation boundary. */
	int bufferPropertySize = (int)(offsetof(AudioBufferList, mBuffers[0]) +
				       (sizeof(AudioBuffer) * streamDescription.mChannelsPerFrame));

	AudioBufferList *inputBuffer = (AudioBufferList *)bmalloc((size_t)bufferPropertySize);
	inputBuffer->mNumberBuffers = streamDescription.mChannelsPerFrame;

	for (UInt32 i = 0; i < inputBuffer->mNumberBuffers; i++) {
		inputBuffer->mBuffers[i].mNumberChannels = 1;
		inputBuffer->mBuffers[i].mDataByteSize = bufferSizeBytes;
		inputBuffer->mBuffers[i].mData = bmalloc(bufferSizeBytes);
	}

	ca->buf_list = inputBuffer;
	return true;
}

static void buf_list_free(AudioBufferList *buf_list)
{
	if (buf_list) {
		for (UInt32 i = 0; i < buf_list->mNumberBuffers; i++) {
			bfree(buf_list->mBuffers[i].mData);
		}

		bfree(buf_list);
	}
}

static uint64_t coreaudio_rt_chunk_timestamp_ns(uint64_t end_ts, uint64_t remaining_frames, uint32_t sample_rate)
{
	if (sample_rate == 0) {
		return end_ts;
	}
	const uint64_t remaining_ns = util_mul_div64(remaining_frames, 1000000000ULL, (uint64_t)sample_rate);
	return end_ts >= remaining_ns ? end_ts - remaining_ns : 0ULL;
}

static void *coreaudio_consumer_thread(void *arg)
{
	struct coreaudio_data *ca = arg;
	float planes[MAX_AUDIO_CHANNELS][COREAUDIO_RT_CHUNK_FRAMES];
	const uint32_t ch = ca->rt_channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : ca->rt_channels;
	uint64_t prev_anchor_end_ts = 0;
	uint64_t last_chunk_ts = 0;
	uint64_t next_expected_ts = 0;
	bool has_emitted = false;

	os_set_thread_name("mac-capture: coreaudio consumer");

	while (os_atomic_load_bool(&ca->rt_running)) {
		if (ca->rt_sem) {
			os_sem_wait(ca->rt_sem);
		}
		if (!os_atomic_load_bool(&ca->rt_running)) {
			break;
		}

		if (ch == 0) {
			continue;
		}

		for (;;) {
			uint64_t end_ts = 0;
			long batch_avail = 0;
			for (int attempt = 0; attempt < 4; ++attempt) {
				end_ts = __atomic_load_n(&ca->rt_last_timestamp, __ATOMIC_ACQUIRE);
				long avail = LONG_MAX;
				for (uint32_t i = 0; i < ch; ++i) {
					const long r = spsc_fifo_readable_frames(&ca->rt_rings[i]);
					if (r < avail) {
						avail = r;
					}
				}
				batch_avail = avail == LONG_MAX ? 0 : avail;
				if (batch_avail <= 0) {
					break;
				}
				if (__atomic_load_n(&ca->rt_last_timestamp, __ATOMIC_ACQUIRE) == end_ts) {
					break;
				}
			}
			if (batch_avail <= 0) {
				break;
			}

			const uint32_t rate = ca->sample_rate;
			const bool stale_anchor = has_emitted && end_ts == prev_anchor_end_ts;
			long remaining = batch_avail;
			while (remaining > 0) {
				const long chunk_frames =
					remaining > COREAUDIO_RT_CHUNK_FRAMES ? COREAUDIO_RT_CHUNK_FRAMES : remaining;
				uint64_t chunk_ts =
					stale_anchor
						? next_expected_ts
						: coreaudio_rt_chunk_timestamp_ns(end_ts, (uint64_t)remaining, rate);
				if (has_emitted && chunk_ts <= last_chunk_ts) {
					chunk_ts = next_expected_ts;
				}

				struct obs_source_audio audio;
				memset(&audio, 0, sizeof(audio));
				for (uint32_t i = 0; i < ch; ++i) {
					spsc_fifo_read(&ca->rt_rings[i], planes[i], chunk_frames);
					audio.data[i] = (uint8_t *)planes[i];
				}
				audio.frames = (uint32_t)chunk_frames;
				audio.speakers = convert_ca_speaker_layout(ch);
				audio.format = AUDIO_FORMAT_FLOAT_PLANAR;
				audio.samples_per_sec = rate;
				audio.timestamp = chunk_ts;

				obs_source_output_audio(ca->source, &audio);

				last_chunk_ts = chunk_ts;
				next_expected_ts = rate > 0 ? chunk_ts + util_mul_div64((uint64_t)chunk_frames,
											1000000000ULL, (uint64_t)rate)
							    : chunk_ts;
				has_emitted = true;
				remaining -= chunk_frames;
			}
			prev_anchor_end_ts = end_ts;
		}

		const long render_errs = os_atomic_load_long(&ca->rt_render_errors);
		if (render_errs > 0) {
			os_atomic_set_long(&ca->rt_render_errors, 0);
			blog(LOG_WARNING, "[input_callback]:[device '%s'] audio retrieval failed (%ldx)",
			     ca->device_name, render_errs);
		}
		const long overruns = os_atomic_load_long(&ca->rt_overruns);
		if (overruns > 0) {
			os_atomic_set_long(&ca->rt_overruns, 0);
			blog(LOG_WARNING, "[input_callback]:[device '%s'] RT ring buffer overrun (%ldx)",
			     ca->device_name, overruns);
		}
	}
	return NULL;
}

static bool coreaudio_rt_ring_start(struct coreaudio_data *ca)
{
	if (ca->legacy_audioqueue || ca->format != AUDIO_FORMAT_FLOAT_PLANAR || !ca->buf_list ||
	    ca->buf_list->mNumberBuffers == 0) {
		ca->use_rt_ring = false;
		return true;
	}

	const uint32_t ch = (ca->buf_list->mNumberBuffers > MAX_AUDIO_CHANNELS) ? MAX_AUDIO_CHANNELS
										: ca->buf_list->mNumberBuffers;
	if (os_sem_init(&ca->rt_sem, 0) != 0) {
		return false;
	}

	for (uint32_t i = 0; i < ch; ++i) {
		if (!spsc_fifo_init(&ca->rt_rings[i], COREAUDIO_RT_RING_CAPACITY_FRAMES)) {
			return false;
		}
	}

	ca->rt_channels = ch;
	os_atomic_set_long(&ca->rt_render_errors, 0);
	os_atomic_set_long(&ca->rt_overruns, 0);
	__atomic_store_n(&ca->rt_last_timestamp, 0ULL, __ATOMIC_RELAXED);
	os_atomic_set_bool(&ca->rt_running, true);
	ca->use_rt_ring = true;

	if (pthread_create(&ca->consumer_thread, NULL, coreaudio_consumer_thread, ca) != 0) {
		os_atomic_set_bool(&ca->rt_running, false);
		ca->use_rt_ring = false;
		return false;
	}
	ca->consumer_started = true;
	return true;
}

static void coreaudio_rt_ring_stop(struct coreaudio_data *ca)
{
	os_atomic_set_bool(&ca->rt_running, false);
	if (ca->consumer_started) {
		if (ca->rt_sem) {
			os_sem_post(ca->rt_sem);
		}
		pthread_join(ca->consumer_thread, NULL);
		ca->consumer_started = false;
	}
	for (uint32_t i = 0; i < MAX_AUDIO_CHANNELS; ++i) {
		spsc_fifo_free(&ca->rt_rings[i]);
	}
	if (ca->rt_sem) {
		os_sem_destroy(ca->rt_sem);
		ca->rt_sem = NULL;
	}
	ca->use_rt_ring = false;
	ca->rt_channels = 0;
}

/* Strictly RT-safe CoreAudio HAL input callback (#6353):
 * zero locks, zero allocs, zero blog(), zero obs_source_output_audio() on RT path. */
static OSStatus input_callback(void *data, AudioUnitRenderActionFlags *action_flags, const AudioTimeStamp *ts_data,
			       UInt32 bus_num, UInt32 frames, AudioBufferList *ignored_buffers)
{
	struct coreaudio_data *ca = data;
	OSStatus stat;

	stat = AudioUnitRender(ca->unit, action_flags, ts_data, bus_num, frames, ca->buf_list);
	if (stat != noErr) {
		os_atomic_inc_long(&ca->rt_render_errors);
		return noErr;
	}

	const uint64_t ts_ns = AudioConvertHostTimeToNanos(ts_data->mHostTime);

	if (ca->use_rt_ring && os_atomic_load_bool(&ca->rt_running)) {
		const uint32_t ch = ca->rt_channels;
		long min_writable = COREAUDIO_RT_RING_CAPACITY_FRAMES;
		for (uint32_t i = 0; i < ch; ++i) {
			const long w = spsc_fifo_writable_frames(&ca->rt_rings[i]);
			if (w < min_writable) {
				min_writable = w;
			}
		}
		if ((long)frames > min_writable) {
			os_atomic_inc_long(&ca->rt_overruns);
		} else {
			for (uint32_t i = 0; i < ch; ++i) {
				const float *src = (const float *)ca->buf_list->mBuffers[i].mData;
				if (src) {
					spsc_fifo_write(&ca->rt_rings[i], src, (long)frames);
				}
			}
			const uint64_t batch_ns = ca->sample_rate > 0 ? util_mul_div64((uint64_t)frames, 1000000000ULL,
										       (uint64_t)ca->sample_rate)
								      : 0ULL;
			__atomic_store_n(&ca->rt_last_timestamp, ts_ns + batch_ns, __ATOMIC_RELEASE);
			if (ca->rt_sem) {
				os_sem_post(ca->rt_sem);
			}
		}
		UNUSED_PARAMETER(ignored_buffers);
		return noErr;
	}

	struct obs_source_audio audio;
	memset(&audio, 0, sizeof(audio));
	for (UInt32 i = 0; i < ca->buf_list->mNumberBuffers; i++) {
		if (i < MAX_AUDIO_CHANNELS) {
			audio.data[i] = ca->buf_list->mBuffers[i].mData;
		}
	}

	audio.frames = frames;
	audio.speakers = (ca->buf_list->mNumberBuffers > MAX_AUDIO_CHANNELS) ? MAX_AUDIO_CHANNELS
									     : ca->buf_list->mNumberBuffers;
	audio.format = ca->format;
	audio.samples_per_sec = ca->sample_rate;
	audio.timestamp = ts_ns;

	obs_source_output_audio(ca->source, &audio);

	UNUSED_PARAMETER(ignored_buffers);
	return noErr;
}

static void coreaudio_stop(struct coreaudio_data *ca);
static bool coreaudio_init(struct coreaudio_data *ca);
static void coreaudio_uninit(struct coreaudio_data *ca);

static const AudioObjectPropertyAddress reconnect_wake_addrs[] = {
	{kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain},
	{PROPERTY_DEFAULT_DEVICE, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain},
};

static OSStatus reconnect_wake_callback(AudioObjectID id, UInt32 num_addresses,
					const AudioObjectPropertyAddress addresses[], void *data)
{
	/* Only the refcounted wake context, never the source (#1358). */
	coreaudio_wake_signal(data);

	UNUSED_PARAMETER(id);
	UNUSED_PARAMETER(num_addresses);
	UNUSED_PARAMETER(addresses);
	return noErr;
}

static void *reconnect_thread(void *param)
{
	struct coreaudio_data *ca = param;

	ca->reconnecting = true;
	bool listening[sizeof(reconnect_wake_addrs) / sizeof(reconnect_wake_addrs[0])] = {false};

	ca->wake->reset = false;
	os_event_reset(ca->wake->event);
	coreaudio_retry_reset(&ca->retry, ca->retry_time);

	/* A device-list or default-device change wakes the wait early and
	 * restarts the backoff at its base (#1358). */
	for (size_t i = 0; i < sizeof(reconnect_wake_addrs) / sizeof(reconnect_wake_addrs[0]); i++) {
		/* The registered listener holds its own reference. */
		coreaudio_wake_ref(ca->wake);
		listening[i] = AudioObjectAddPropertyListener(kAudioObjectSystemObject, &reconnect_wake_addrs[i],
							      reconnect_wake_callback, ca->wake) == noErr;
		if (!listening[i]) {
			coreaudio_wake_unref(ca->wake);
		}
	}

	for (;;) {
		bool cap_first = false;
		unsigned long wait = coreaudio_retry_next(&ca->retry, &cap_first);

		if (cap_first) {
			blog(LOG_INFO, "coreaudio: device '%s' still unavailable, retrying every %lu s",
			     ca->device_name, COREAUDIO_RETRY_MAX_MS / 1000);
		}

		int ret = os_event_timedwait(ca->wake->event, wait);
		if (os_event_try(ca->exit_event) == 0) {
			break;
		}
		if (ret == 0) {
			if (ca->wake->reset) {
				ca->wake->reset = false;
				coreaudio_retry_reset(&ca->retry, ca->retry_time);
			}
			continue;
		}
		if (coreaudio_init(ca)) {
			break;
		}
	}

	for (size_t i = 0; i < sizeof(reconnect_wake_addrs) / sizeof(reconnect_wake_addrs[0]); i++) {
		if (listening[i]) {
			AudioObjectRemovePropertyListener(kAudioObjectSystemObject, &reconnect_wake_addrs[i],
							  reconnect_wake_callback, ca->wake);
			/* Dropped only once the listener is unregistered. */
			coreaudio_wake_unref(ca->wake);
		}
	}

	blog(LOG_DEBUG, "coreaudio: exit the reconnect thread");
	ca->reconnecting = false;
	return NULL;
}

static void coreaudio_begin_reconnect(struct coreaudio_data *ca)
{
	int ret;

	if (ca->reconnecting) {
		return;
	}

	ret = pthread_create(&ca->reconnect_thread, NULL, reconnect_thread, ca);
	if (ret != 0) {
		blog(LOG_WARNING,
		     "[coreaudio_begin_reconnect] failed to "
		     "create thread, error code: %d",
		     ret);
	}
}

static OSStatus notification_callback(AudioObjectID id, UInt32 num_addresses,
				      const AudioObjectPropertyAddress addresses[], void *data)
{
	struct coreaudio_data *ca = data;

	coreaudio_stop(ca);
	coreaudio_uninit(ca);

	if (addresses[0].mSelector == PROPERTY_DEFAULT_DEVICE) {
		ca->retry_time = 300;
	} else {
		ca->retry_time = 2000;
	}

	blog(LOG_INFO,
	     "coreaudio: device '%s' disconnected or changed.  "
	     "attempting to reconnect",
	     ca->device_name);

	coreaudio_begin_reconnect(ca);

	UNUSED_PARAMETER(id);
	UNUSED_PARAMETER(num_addresses);

	return noErr;
}

static OSStatus add_listener(struct coreaudio_data *ca, UInt32 property)
{
	AudioObjectPropertyAddress addr = {property, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};

	return AudioObjectAddPropertyListener(ca->device_id, &addr, notification_callback, ca);
}

static bool coreaudio_init_hooks(struct coreaudio_data *ca)
{
	OSStatus stat;
	AURenderCallbackStruct callback_info = {.inputProc = input_callback, .inputProcRefCon = ca};

	stat = add_listener(ca, kAudioDevicePropertyDeviceIsAlive);
	if (!ca_success(stat, ca, "coreaudio_init_hooks", "set disconnect callback")) {
		return false;
	}

	stat = add_listener(ca, PROPERTY_FORMATS);
	if (!ca_success(stat, ca, "coreaudio_init_hooks", "set format change callback")) {
		return false;
	}

	if (ca->default_device) {
		AudioObjectPropertyAddress addr = {PROPERTY_DEFAULT_DEVICE, kAudioObjectPropertyScopeGlobal,
						   kAudioObjectPropertyElementMain};

		stat = AudioObjectAddPropertyListener(kAudioObjectSystemObject, &addr, notification_callback, ca);
		if (!ca_success(stat, ca, "coreaudio_init_hooks", "set device change callback")) {
			return false;
		}
	}

	stat = set_property(ca->unit, kAudioOutputUnitProperty_SetInputCallback, SCOPE_GLOBAL, 0, &callback_info,
			    sizeof(callback_info));
	if (!ca_success(stat, ca, "coreaudio_init_hooks", "set input callback")) {
		return false;
	}

	return true;
}

static void coreaudio_remove_hooks(struct coreaudio_data *ca)
{
	AURenderCallbackStruct callback_info = {.inputProc = NULL, .inputProcRefCon = NULL};

	AudioObjectPropertyAddress addr = {kAudioDevicePropertyDeviceIsAlive, kAudioObjectPropertyScopeGlobal,
					   kAudioObjectPropertyElementMain};

	AudioObjectRemovePropertyListener(ca->device_id, &addr, notification_callback, ca);

	addr.mSelector = PROPERTY_FORMATS;
	AudioObjectRemovePropertyListener(ca->device_id, &addr, notification_callback, ca);

	if (ca->default_device) {
		addr.mSelector = PROPERTY_DEFAULT_DEVICE;
		AudioObjectRemovePropertyListener(kAudioObjectSystemObject, &addr, notification_callback, ca);
	}

	set_property(ca->unit, kAudioOutputUnitProperty_SetInputCallback, SCOPE_GLOBAL, 0, &callback_info,
		     sizeof(callback_info));
}

static bool coreaudio_get_device_name(struct coreaudio_data *ca)
{
	CFStringRef cf_name = NULL;
	UInt32 size = sizeof(CFStringRef);
	char *name = NULL;

	const AudioObjectPropertyAddress addr = {kAudioDevicePropertyDeviceNameCFString, kAudioObjectPropertyScopeInput,
						 kAudioObjectPropertyElementMain};

	OSStatus stat = AudioObjectGetPropertyData(ca->device_id, &addr, 0, NULL, &size, &cf_name);
	if (stat != noErr) {
		blog(LOG_WARNING,
		     "[coreaudio_get_device_name] failed to "
		     "get name: %d",
		     (int)stat);
		return false;
	}

	name = cfstr_copy_cstr(cf_name, kCFStringEncodingUTF8);
	if (!name) {
		blog(LOG_WARNING, "[coreaudio_get_device_name] failed to "
				  "convert name to cstr for some reason");
		return false;
	}

	bfree(ca->device_name);
	ca->device_name = name;

	if (cf_name) {
		CFRelease(cf_name);
	}

	return true;
}

static bool coreaudio_start(struct coreaudio_data *ca)
{
	OSStatus stat;

	if (ca->active) {
		return true;
	}

	stat = AudioOutputUnitStart(ca->unit);
	if (ca_success(stat, ca, "coreaudio_start", "start audio")) {
		ca->active = true;
		return true;
	}
	return false;
}

static void coreaudio_stop(struct coreaudio_data *ca)
{
	OSStatus stat;

	if (!ca->active) {
		return;
	}

	ca->active = false;

	stat = AudioOutputUnitStop(ca->unit);
	ca_success(stat, ca, "coreaudio_stop", "stop audio");
}

static bool coreaudio_init_unit(struct coreaudio_data *ca)
{
	AudioComponentDescription desc = {.componentType = kAudioUnitType_Output,
					  .componentSubType = kAudioUnitSubType_HALOutput};

	AudioComponent component = AudioComponentFindNext(NULL, &desc);
	if (!component) {
		ca_warn(ca, "coreaudio_init_unit", "find component failed");
		return false;
	}

	OSStatus stat = AudioComponentInstanceNew(component, &ca->unit);
	if (!ca_success(stat, ca, "coreaudio_init_unit", "instance unit")) {
		return false;
	}

	ca->au_initialized = true;
	return true;
}

static bool coreaudio_init(struct coreaudio_data *ca)
{
	OSStatus stat;

	if (ca->au_initialized) {
		return true;
	}

	if (!find_device_id_by_uid(ca)) {
		return false;
	}
	if (!coreaudio_get_device_name(ca)) {
		return false;
	}
	if (!coreaudio_init_unit(ca)) {
		return false;
	}

	stat = enable_io(ca, IO_TYPE_INPUT, true);
	if (!ca_success(stat, ca, "coreaudio_init", "enable input io")) {
		goto fail;
	}

	stat = enable_io(ca, IO_TYPE_OUTPUT, false);
	if (!ca_success(stat, ca, "coreaudio_init", "disable output io")) {
		goto fail;
	}

	stat = set_property(ca->unit, kAudioOutputUnitProperty_CurrentDevice, SCOPE_GLOBAL, 0, &ca->device_id,
			    sizeof(ca->device_id));
	if (!ca_success(stat, ca, "coreaudio_init", "set current device")) {
		goto fail;
	}

	if (!coreaudio_init_format(ca)) {
		goto fail;
	}
	if (!coreaudio_init_buffer(ca)) {
		goto fail;
	}
	if (!coreaudio_init_hooks(ca)) {
		goto fail;
	}

	stat = AudioUnitInitialize(ca->unit);
	if (!ca_success(stat, ca, "coreaudio_initialize", "initialize")) {
		goto fail;
	}

	if (!coreaudio_rt_ring_start(ca)) {
		goto fail;
	}

	if (!coreaudio_start(ca)) {
		goto fail;
	}

	blog(LOG_INFO, "coreaudio: Device '%s' [%" PRIu32 " Hz] initialized", ca->device_name, ca->sample_rate);
	return ca->au_initialized;

fail:
	coreaudio_uninit(ca);
	return false;
}

static void coreaudio_try_init(struct coreaudio_data *ca)
{
	if (!coreaudio_init(ca)) {
		blog(LOG_INFO,
		     "coreaudio: failed to find device "
		     "uid: %s, waiting for connection",
		     ca->device_uid);

		ca->retry_time = 2000;

		if (ca->no_devices) {
			blog(LOG_INFO, "coreaudio: no device found");
		} else {
			coreaudio_begin_reconnect(ca);
		}
	}
}

static void coreaudio_uninit(struct coreaudio_data *ca)
{
	if (!ca->au_initialized) {
		return;
	}

	if (ca->unit) {
		coreaudio_stop(ca);

		OSStatus stat = AudioUnitUninitialize(ca->unit);
		ca_success(stat, ca, "coreaudio_uninit", "uninitialize");

		coreaudio_remove_hooks(ca);

		stat = AudioComponentInstanceDispose(ca->unit);
		ca_success(stat, ca, "coreaudio_uninit", "dispose");

		ca->unit = NULL;
	}

	ca->au_initialized = false;

	coreaudio_rt_ring_stop(ca);

	buf_list_free(ca->buf_list);
	ca->buf_list = NULL;

	if (ca->channel_names) {
		for (uint32_t i = 0; i < ca->available_channels; i++) {
			bfree(ca->channel_names[i]);
		}
		bfree(ca->channel_names);
		ca->channel_names = NULL;
	}
}

/* ------------------------------------------------------------------------- */

static const char *coreaudio_input_getname(void *unused)
{
	UNUSED_PARAMETER(unused);
	return TEXT_AUDIO_INPUT;
}

static const char *coreaudio_output_getname(void *unused)
{
	UNUSED_PARAMETER(unused);
	return TEXT_AUDIO_OUTPUT;
}

static void coreaudio_shutdown(struct coreaudio_data *ca)
{
	if (ca->reconnecting) {
		os_event_signal(ca->exit_event);
		os_event_signal(ca->wake->event);
		pthread_join(ca->reconnect_thread, NULL);
		os_event_reset(ca->exit_event);
	}

	coreaudio_uninit(ca);

	if (ca->unit) {
		AudioComponentInstanceDispose(ca->unit);
	}
}

static void coreaudio_destroy(void *data)
{
	struct coreaudio_data *ca = data;

	if (ca) {
		coreaudio_shutdown(ca);
		/* If the device is also used for monitoring, a cleanup is needed. */
		if (!ca->input) {
			obs_source_audio_output_capture_device_changed(ca->source, NULL);
		}

		os_event_destroy(ca->exit_event);
		/* The source's reference; the last one frees the context. */
		coreaudio_wake_unref(ca->wake);

		if (ca->channel_map) {
			bfree(ca->channel_map);
			ca->channel_map = NULL;
		}

		bfree(ca->device_name);
		bfree(ca->device_uid);
		bfree(ca);
	}
}

static void coreaudio_set_channels(struct coreaudio_data *ca, obs_data_t *settings)
{
	bfree(ca->channel_map);
	ca->channel_map = bzalloc(sizeof(SInt32) * MAX_AUDIO_CHANNELS);

	char *device_config_name = sanitize_device_name(ca->device_uid);
	for (uint8_t i = 0; i < MAX_AUDIO_CHANNELS; i++) {
		char setting_name[128];
		snprintf(setting_name, 128, "output-%s-%i", device_config_name, i + 1);
		if (obs_data_has_user_value(settings, setting_name)) {
			int64_t found = obs_data_get_int(settings, setting_name);
			int64_t adjusted = found > 0 ? found - 1 : -1;
			ca->channel_map[i] = (int32_t)adjusted;
		} else if (ca->channel_offset > 0) {
			ca->channel_map[i] = (int32_t)(ca->channel_offset + i);
		} else {
			ca->channel_map[i] = -1;
		}
	}
	bfree(device_config_name);
}

static void coreaudio_update(void *data, obs_data_t *settings)
{
	struct coreaudio_data *ca = data;
	const char *new_id = obs_data_get_string(settings, "device_id");

	if (!ca->input && strcmp(new_id, ca->device_uid) != 0) {
		obs_source_audio_output_capture_device_changed(ca->source, new_id);
	}

	coreaudio_shutdown(ca);

	bfree(ca->device_uid);
	ca->device_uid = bstrdup(new_id);

	ca->enable_downmix = obs_data_get_bool(settings, "enable_downmix");
	ca->legacy_audioqueue = obs_data_get_bool(settings, "legacy_audioqueue");
	ca->buffer_frame_size = (uint32_t)obs_data_get_int(settings, "buffer_frame_size");
	ca->channel_offset = (uint32_t)obs_data_get_int(settings, "channel_offset");

	if (!ca->enable_downmix) {
		coreaudio_set_channels(ca, settings);
	}

	coreaudio_try_init(ca);
}

static void coreaudio_defaults(obs_data_t *settings)
{
	obs_data_set_default_string(settings, "device_id", "default");
	obs_data_set_default_bool(settings, "enable_downmix", true);
	obs_data_set_default_bool(settings, "legacy_audioqueue", false);
	obs_data_set_default_int(settings, "buffer_frame_size", 0);
	obs_data_set_default_int(settings, "channel_offset", 0);
}

static void *coreaudio_create(obs_data_t *settings, obs_source_t *source, bool input)
{
	struct coreaudio_data *ca = bzalloc(sizeof(struct coreaudio_data));

	if (os_event_init(&ca->exit_event, OS_EVENT_TYPE_MANUAL) != 0) {
		blog(LOG_ERROR,
		     "[coreaudio_create] failed to create "
		     "semephore: %d",
		     errno);
		bfree(ca);
		return NULL;
	}

	ca->wake = coreaudio_wake_create();
	if (!ca->wake) {
		blog(LOG_ERROR, "[coreaudio_create] failed to create wake event: %d", errno);
		os_event_destroy(ca->exit_event);
		bfree(ca);
		return NULL;
	}

	ca->device_uid = bstrdup(obs_data_get_string(settings, "device_id"));
	ca->source = source;
	ca->input = input;
	ca->enable_downmix = obs_data_get_bool(settings, "enable_downmix");
	ca->legacy_audioqueue = obs_data_get_bool(settings, "legacy_audioqueue");
	ca->buffer_frame_size = (uint32_t)obs_data_get_int(settings, "buffer_frame_size");
	ca->channel_offset = (uint32_t)obs_data_get_int(settings, "channel_offset");

	if (!ca->enable_downmix) {
		coreaudio_set_channels(ca, settings);
	}

	if (!ca->device_uid) {
		ca->device_uid = bstrdup("default");
	}

	coreaudio_try_init(ca);
	if (!ca->input) {
		obs_source_audio_output_capture_device_changed(source, ca->device_uid);
	}

	return ca;
}

static void *coreaudio_create_input_capture(obs_data_t *settings, obs_source_t *source)
{
	return coreaudio_create(settings, source, true);
}

static void *coreaudio_create_output_capture(obs_data_t *settings, obs_source_t *source)
{
	return coreaudio_create(settings, source, false);
}

static void coreaudio_fill_combo_with_inputs(const struct coreaudio_data *ca, obs_property_t *input_combo,
					     uint32_t output_channel)
{
	bool hasMutedChannel = false;
	obs_property_list_clear(input_combo);

	if (output_channel < ca->available_channels) {
		obs_property_list_add_int(input_combo, ca->channel_names[output_channel], output_channel + 1);
	} else {
		obs_property_list_add_int(input_combo, obs_module_text("CoreAudio.None"), -1);
		hasMutedChannel = true;
	}

	for (uint32_t input_chan = 0; input_chan < ca->available_channels; input_chan++) {

		if (input_chan != output_channel) {
			obs_property_list_add_int(input_combo, ca->channel_names[input_chan], input_chan + 1);
		}
	}

	if (!hasMutedChannel) {
		obs_property_list_add_int(input_combo, obs_module_text("CoreAudio.None"), -1);
	}
}

static void ensure_output_channel_prop(const struct coreaudio_data *ca, obs_properties_t *props,
				       const char *device_config_name, uint32_t out_chan)
{
	struct dstr name;
	dstr_init(&name);
	dstr_printf(&name, "output-%s-%d", device_config_name, out_chan + 1);

	obs_property_t *prop = obs_properties_get(props, name.array);

	if (prop) {
		obs_property_set_visible(prop, true);
	} else {
		struct dstr label;
		dstr_init(&label);
		dstr_printf(&label, "%s %i", obs_module_text("CoreAudio.Channel"), out_chan + 1);
		obs_property_t *input_combo = obs_properties_add_list(props, name.array, label.array,
								      OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_INT);
		dstr_free(&label);
		coreaudio_fill_combo_with_inputs(ca, input_combo, out_chan);
	}
	dstr_free(&name);
}

static void ensure_output_channels_visible(obs_properties_t *props, const struct coreaudio_data *ca, uint32_t channels)
{
	char *device_config_name = sanitize_device_name(ca->device_uid);
	for (uint32_t out_chan = 0; out_chan < channels; out_chan++) {
		ensure_output_channel_prop(ca, props, device_config_name, out_chan);
	}
	bfree(device_config_name);
}

static void hide_all_output_channels(obs_properties_t *props)
{
	for (obs_property_t *prop = obs_properties_first(props); prop != NULL; obs_property_next(&prop)) {
		const char *prop_name = obs_property_name(prop);
		if (strncmp("output-", prop_name, 7) == 0) {
			obs_property_set_visible(prop, false);
		}
	}
}

static bool coreaudio_device_changed(void *data, obs_properties_t *props, obs_property_t *p, obs_data_t *settings)
{
	struct coreaudio_data *ca = data;
	if (ca != NULL) {
		hide_all_output_channels(props);

		if (!ca->enable_downmix) {
			uint32_t channels = get_audio_channels(ca->speakers);
			ensure_output_channels_visible(props, ca, channels);
		}
	}
	UNUSED_PARAMETER(p);
	UNUSED_PARAMETER(settings);
	return true;
}

static bool coreaudio_downmix_changed(void *data, obs_properties_t *props, obs_property_t *p __unused,
				      obs_data_t *settings)
{
	struct coreaudio_data *ca = data;
	if (ca != NULL) {
		bool enable_downmix = obs_data_get_bool(settings, "enable_downmix");
		ca->enable_downmix = enable_downmix;

		hide_all_output_channels(props);

		if (!ca->enable_downmix) {
			uint32_t channels = get_audio_channels(ca->speakers);
			ensure_output_channels_visible(props, ca, channels);
		}
	}

	return true;
}

static obs_properties_t *coreaudio_properties(bool input, void *data)
{
	struct coreaudio_data *ca = data;
	obs_properties_t *props = obs_properties_create();
	obs_property_t *property;
	struct device_list devices;

	memset(&devices, 0, sizeof(struct device_list));

	property =
		obs_properties_add_list(props, "device_id", TEXT_DEVICE, OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);

	coreaudio_enum_devices(&devices, input);

	if (devices.items.num) {
		obs_property_list_add_string(property, TEXT_DEVICE_DEFAULT, "default");
	}

	for (size_t i = 0; i < devices.items.num; i++) {
		struct device_item *item = devices.items.array + i;
		obs_property_list_add_string(property, item->name.array, item->value.array);
	}

	obs_property_set_modified_callback2(property, coreaudio_device_changed, ca);

	property = obs_properties_add_list(props, "buffer_frame_size", obs_module_text("CoreAudio.BufferFrameSize"),
					   OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_INT);
	obs_property_list_add_int(property, obs_module_text("CoreAudio.BufferFrameSize.Default"), 0);
	obs_property_list_add_int(property, "32 frames", 32);
	obs_property_list_add_int(property, "64 frames", 64);
	obs_property_list_add_int(property, "128 frames", 128);
	obs_property_list_add_int(property, "256 frames", 256);

	property = obs_properties_add_bool(props, "enable_downmix", obs_module_text("CoreAudio.Downmix"));
	obs_property_set_modified_callback2(property, coreaudio_downmix_changed, ca);

	obs_properties_add_int(props, "channel_offset", obs_module_text("CoreAudio.ChannelOffset"), 0, 56, 1);

	if (ca != NULL && ca->au_initialized) {
		uint32_t channels = get_audio_channels(ca->speakers);
		ensure_output_channels_visible(props, ca, channels);

		if (ca->enable_downmix) {
			hide_all_output_channels(props);
		}
	}

	device_list_free(&devices);
	return props;
}

static obs_properties_t *coreaudio_input_properties(void *data)
{
	return coreaudio_properties(true, data);
}

static obs_properties_t *coreaudio_output_properties(void *data)
{
	return coreaudio_properties(false, data);
}

struct obs_source_info coreaudio_input_capture_info = {
	.id = "coreaudio_input_capture",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO | OBS_SOURCE_DO_NOT_DUPLICATE,
	.get_name = coreaudio_input_getname,
	.create = coreaudio_create_input_capture,
	.destroy = coreaudio_destroy,
	.update = coreaudio_update,
	.get_defaults = coreaudio_defaults,
	.get_properties = coreaudio_input_properties,
	.icon_type = OBS_ICON_TYPE_AUDIO_INPUT,
};

struct obs_source_info coreaudio_output_capture_info = {
	.id = "coreaudio_output_capture",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO | OBS_SOURCE_DO_NOT_DUPLICATE | OBS_SOURCE_DO_NOT_SELF_MONITOR,
	.get_name = coreaudio_output_getname,
	.create = coreaudio_create_output_capture,
	.destroy = coreaudio_destroy,
	.update = coreaudio_update,
	.get_defaults = coreaudio_defaults,
	.get_properties = coreaudio_output_properties,
	.icon_type = OBS_ICON_TYPE_AUDIO_OUTPUT,
};

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef PROPERTY_DEFAULT_DEVICE
#undef PROPERTY_FORMATS
#undef SCOPE_OUTPUT
#undef SCOPE_INPUT
#undef SCOPE_GLOBAL
#undef BUS_OUTPUT
#undef BUS_INPUT
#undef set_property
#undef get_property
#undef TEXT_AUDIO_INPUT
#undef TEXT_AUDIO_OUTPUT
#undef TEXT_DEVICE
#undef TEXT_DEVICE_DEFAULT
