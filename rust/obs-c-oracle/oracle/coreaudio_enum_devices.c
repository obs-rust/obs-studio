/* Test-only oracle: the unmodified
 * libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h and
 * coreaudio-monitoring-available.c.h (#7068), the CoreAudio monitor's device
 * enumeration, devices_match(), get_desktop_default_id() and availability
 * check, over a fake CoreAudio property store and CoreFoundation strings.
 * Every property call, allocation, conversion, log and callback the adapter
 * makes is recorded in order.
 *
 * The driver runs one scenario from a clean host and leaves the trace, the
 * number of callbacks it delivered and its result behind for the parity
 * test, which runs the same scenario through the Rust core.
 *
 * The renamed calls' declarations come from the real headers through
 * coreaudio_enum_devices_host.h, so their signatures cannot drift from
 * libobs. */
#include "coreaudio_enum_devices_host.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- the trace ------------------------------------------------------ */

#define ORACLE_CA_TRACE_MAX 512
#define ORACLE_CA_EVENT_MAX 256
#define ORACLE_CA_WORLD_MAX 3

static char trace_events[ORACLE_CA_TRACE_MAX][ORACLE_CA_EVENT_MAX];
static size_t trace_len;

static void trace_event(const char *event)
{
	if (trace_len >= ORACLE_CA_TRACE_MAX)
		abort();
	snprintf(trace_events[trace_len], ORACLE_CA_EVENT_MAX, "%s", event);
	trace_len++;
}

#ifdef __GNUC__
__attribute__((format(printf, 1, 2)))
#endif
static void trace_format(const char *format, ...)
{
	va_list args;

	if (trace_len >= ORACLE_CA_TRACE_MAX)
		abort();
	va_start(args, format);
#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wformat-nonliteral"
#endif
	vsnprintf(trace_events[trace_len], ORACLE_CA_EVENT_MAX, format, args);
#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
	va_end(args);
	trace_len++;
}

size_t oracle_coreaudio_enum_trace_len(void)
{
	return trace_len;
}

const char *oracle_coreaudio_enum_trace_at(size_t index)
{
	if (index >= trace_len)
		return "";
	return trace_events[index];
}

/* ---- the fake device world ----------------------------------------- */

struct __oracle_cfstring {
	const char *kind;
	const char *text;
	bool convert_fails;
};

#define CA_KIND_UID 0
#define CA_KIND_NAME 1

struct oracle_ca_device {
	AudioDeviceID id;
	const char *uid;
	const char *name;
	UInt32 stream_bytes;
	bool uid_fails;
	bool name_fails;
	bool uid_convert_fails;
	bool name_convert_fails;
};

static struct oracle_ca_device world[ORACLE_CA_WORLD_MAX];
static size_t world_len;
static struct __oracle_cfstring cf_world[ORACLE_CA_WORLD_MAX][2];

static AudioDeviceID listed_ids[ORACLE_CA_WORLD_MAX];
static UInt32 listed_count;

static bool list_size_fails;
static bool list_data_fails;
static AudioDeviceID default_output_id;
static bool default_output_fails;
static AudioDeviceID system_output_id;
static bool system_output_fails;
static bool callback_continue;

static int result_bool;
static char result_id[256];
static bool result_has_id;
static size_t callback_count;

static int find_device(AudioDeviceID id)
{
	for (size_t i = 0; i < world_len; i++) {
		if (world[i].id == id)
			return (int)i;
	}
	return -1;
}

static CFStringRef cf_for(int index, int kind)
{
	struct __oracle_cfstring *cf = &cf_world[index][kind];

	cf->kind = kind == CA_KIND_UID ? "uid" : "name";
	cf->text = kind == CA_KIND_UID ? world[index].uid : world[index].name;
	cf->convert_fails = kind == CA_KIND_UID ? world[index].uid_convert_fails : world[index].name_convert_fails;
	return cf;
}

static void reset_world(void)
{
	trace_len = 0;
	callback_count = 0;
	result_bool = 0;
	result_id[0] = '\0';
	result_has_id = false;

	world_len = 3;
	world[0] = (struct oracle_ca_device){10, "uid-0", "Speakers", 16, false, false, false, false};
	world[1] = (struct oracle_ca_device){11, "uid-1", "Headphones", 16, false, false, false, false};
	world[2] = (struct oracle_ca_device){12, "BlackHole-2ch", "BlackHole 2ch", 16, false, false, false, false};

	listed_count = 2;
	listed_ids[0] = 10;
	listed_ids[1] = 11;
	listed_ids[2] = 0;

	list_size_fails = false;
	list_data_fails = false;
	default_output_id = 10;
	default_output_fails = false;
	system_output_id = 10;
	system_output_fails = false;
	callback_continue = true;
}

/* ---- the fake libobs and Apple calls -------------------------------- */

void oracle_coreaudio_enum_blog(int log_level, const char *format, ...)
{
	(void)log_level;
	(void)format;
	trace_event("blog");
}

void *oracle_coreaudio_enum_bmalloc(size_t size)
{
	/* bzalloc() is util/bmem.h's static inline around bmalloc() and
	 * memset(); the trace names the call the core made. */
	trace_format("bzalloc:%zu", size);
	return malloc(size);
}

void *oracle_coreaudio_enum_bmemdup(const void *ptr, size_t size)
{
	char *copy;

	trace_format("bstrdup:%s", (const char *)ptr);
	copy = (char *)malloc(size);
	if (copy)
		memcpy(copy, ptr, size);
	return copy;
}

void oracle_coreaudio_enum_bfree(void *ptr)
{
	if (!ptr) {
		trace_event("bfree:null");
		return;
	}
	trace_format("bfree:%s", (const char *)ptr);
	free(ptr);
}

char *oracle_coreaudio_enum_cfstr_copy_cstr(CFStringRef cfstr, CFStringEncoding cfstr_enc)
{
	const struct __oracle_cfstring *cf = cfstr;
	size_t len;
	char *copy;

	(void)cfstr_enc;
	trace_format("copy_cstr:%s", cf->kind);
	if (cf->convert_fails)
		return NULL;
	len = strlen(cf->text);
	copy = (char *)malloc(len + 1);
	if (copy)
		memcpy(copy, cf->text, len + 1);
	return copy;
}

void oracle_coreaudio_enum_cf_release(CFStringRef cfstr)
{
	const struct __oracle_cfstring *cf = cfstr;

	trace_format("cf_release:%s", cf->kind);
}

OSStatus oracle_coreaudio_enum_get_property_data_size(AudioObjectID in_object_id,
						      const AudioObjectPropertyAddress *in_address,
						      UInt32 in_qualifier_data_size, const void *in_qualifier_data,
						      UInt32 *out_data_size)
{
	(void)in_qualifier_data_size;
	(void)in_qualifier_data;

	if (in_address->mSelector == kAudioDevicePropertyStreams) {
		int index;

		trace_format("streams_size:%u", (unsigned)in_object_id);
		index = find_device(in_object_id);
		if (out_data_size)
			*out_data_size = index >= 0 ? world[index].stream_bytes : 0;
		return 0;
	}

	if (in_address->mSelector == kAudioHardwarePropertyDevices) {
		trace_event("device_list_size");
		if (list_size_fails)
			return -1;
		if (out_data_size)
			*out_data_size = listed_count * (UInt32)sizeof(AudioDeviceID);
		return 0;
	}

	return -1;
}

OSStatus oracle_coreaudio_enum_get_property_data(AudioObjectID in_object_id,
						 const AudioObjectPropertyAddress *in_address,
						 UInt32 in_qualifier_data_size, const void *in_qualifier_data,
						 UInt32 *io_data_size, void *out_data)
{
	(void)in_qualifier_data_size;
	(void)in_qualifier_data;

	if (in_address->mSelector == kAudioHardwarePropertyDevices) {
		AudioDeviceID *ids = (AudioDeviceID *)out_data;

		trace_event("device_list");
		if (list_data_fails)
			return -1;
		for (UInt32 i = 0; i < listed_count; i++)
			ids[i] = listed_ids[i];
		if (io_data_size)
			*io_data_size = listed_count * (UInt32)sizeof(AudioDeviceID);
		return 0;
	}

	if (in_address->mSelector == kAudioDevicePropertyDeviceUID ||
	    in_address->mSelector == kAudioDevicePropertyDeviceNameCFString) {
		bool is_uid = in_address->mSelector == kAudioDevicePropertyDeviceUID;
		int index;

		if (is_uid)
			trace_format("get_uid:%u", (unsigned)in_object_id);
		else
			trace_format("get_name:%u", (unsigned)in_object_id);

		index = find_device(in_object_id);
		if (index < 0)
			return -1;
		if (is_uid ? world[index].uid_fails : world[index].name_fails)
			return -1;
		if (io_data_size)
			*io_data_size = (UInt32)sizeof(CFStringRef);
		*(CFStringRef *)out_data = cf_for(index, is_uid ? CA_KIND_UID : CA_KIND_NAME);
		return 0;
	}

	if (in_address->mSelector == kAudioHardwarePropertyDefaultOutputDevice) {
		trace_event("default_output");
		if (default_output_fails)
			return -1;
		if (io_data_size)
			*io_data_size = (UInt32)sizeof(AudioDeviceID);
		*(AudioDeviceID *)out_data = default_output_id;
		return 0;
	}

	if (in_address->mSelector == kAudioHardwarePropertyDefaultSystemOutputDevice) {
		trace_event("system_output");
		if (system_output_fails)
			return -1;
		if (io_data_size)
			*io_data_size = (UInt32)sizeof(AudioDeviceID);
		*(AudioDeviceID *)out_data = system_output_id;
		return 0;
	}

	return -1;
}

/* ---- the device rules, through the oracle's C build ------------------ */

/* The reference's calls to the ported rule functions resolve to the
 * oracle's own renamed copy (coreaudio_device_rules.c), so they never
 * collide with the Rust shims linked into the test binary. */
#define coreaudio_device_listed oracle_coreaudio_device_listed
#define coreaudio_device_count oracle_coreaudio_device_count
#define coreaudio_device_is_default oracle_coreaudio_device_is_default
#define coreaudio_device_names_match oracle_coreaudio_device_names_match
#define coreaudio_device_is_input oracle_coreaudio_device_is_input

bool oracle_coreaudio_device_listed(bool allow_inputs, uint32_t output_stream_bytes);
uint32_t oracle_coreaudio_device_count(uint32_t first_size, uint32_t second_size, size_t id_size);
bool oracle_coreaudio_device_is_default(const char *id);
bool oracle_coreaudio_device_names_match(const char *name1, const char *name2);
bool oracle_coreaudio_device_is_input(const char *uid);

/* ---- the scenario driver -------------------------------------------- */

static bool user_callback(void *data, const char *name, const char *id)
{
	(void)data;
	trace_format("callback:%s:%s", name, id);
	callback_count++;
	return callback_continue;
}

static void capture_id(const char *id)
{
	result_has_id = true;
	snprintf(result_id, sizeof(result_id), "%s", id ? id : "(null)");
}

int oracle_coreaudio_enum_result(void)
{
	return result_bool;
}

const char *oracle_coreaudio_enum_id(void)
{
	return result_has_id ? result_id : "";
}

size_t oracle_coreaudio_enum_callbacks(void)
{
	return callback_count;
}

void oracle_coreaudio_enum_run(int scenario)
{
	/* success_() is in this translation unit's precompiled header and is
	 * used by the adapter TU; reference it so -Wunused-function stays
	 * quiet here too. */
	(void)&success_;

	reset_world();

	switch (scenario) {
	case ORACLE_CA_ENUM_TWO_DEVICES:
		oracle_coreaudio_enum_enum_devices(user_callback, NULL);
		break;
	case ORACLE_CA_ENUM_CALLBACK_STOPS:
		callback_continue = false;
		oracle_coreaudio_enum_enum_devices(user_callback, NULL);
		break;
	case ORACLE_CA_ENUM_STREAMS_ZERO_SKIPPED:
		world[0].stream_bytes = 0;
		oracle_coreaudio_enum_enum_devices(user_callback, NULL);
		break;
	case ORACLE_CA_ENUM_LIST_SIZE_FAILS:
		list_size_fails = true;
		oracle_coreaudio_enum_enum_devices(user_callback, NULL);
		break;
	case ORACLE_CA_ENUM_LIST_DATA_FAILS:
		list_data_fails = true;
		oracle_coreaudio_enum_enum_devices(user_callback, NULL);
		break;
	case ORACLE_CA_ENUM_UID_FAILS:
		world[0].uid_fails = true;
		oracle_coreaudio_enum_enum_devices(user_callback, NULL);
		break;
	case ORACLE_CA_ENUM_NAME_FAILS:
		world[0].name_fails = true;
		oracle_coreaudio_enum_enum_devices(user_callback, NULL);
		break;
	case ORACLE_CA_ENUM_NAME_CONVERSION_FAILS:
		world[0].name_convert_fails = true;
		oracle_coreaudio_enum_enum_devices(user_callback, NULL);
		break;
	case ORACLE_CA_ENUM_UID_CONVERSION_FAILS:
		world[0].uid_convert_fails = true;
		oracle_coreaudio_enum_enum_devices(user_callback, NULL);
		break;
	case ORACLE_CA_ENUM_NO_DEVICES:
		listed_count = 0;
		oracle_coreaudio_enum_enum_devices(user_callback, NULL);
		break;

	case ORACLE_CA_MATCH_NULL_LEFT:
		result_bool = oracle_coreaudio_enum_devices_match(NULL, "uid-0");
		break;
	case ORACLE_CA_MATCH_NULL_RIGHT:
		result_bool = oracle_coreaudio_enum_devices_match("uid-0", NULL);
		break;
	case ORACLE_CA_MATCH_EQUAL:
		result_bool = oracle_coreaudio_enum_devices_match("uid-0", "uid-0");
		break;
	case ORACLE_CA_MATCH_DIFFERENT:
		result_bool = oracle_coreaudio_enum_devices_match("uid-0", "uid-1");
		break;
	case ORACLE_CA_MATCH_DEFAULT_LEFT:
		result_bool = oracle_coreaudio_enum_devices_match("default", "uid-0");
		break;
	case ORACLE_CA_MATCH_DEFAULT_RIGHT:
		result_bool = oracle_coreaudio_enum_devices_match("uid-1", "default");
		break;
	case ORACLE_CA_MATCH_DEFAULT_BOTH:
		result_bool = oracle_coreaudio_enum_devices_match("default", "default");
		break;
	case ORACLE_CA_MATCH_DEFAULT_MISMATCH:
		result_bool = oracle_coreaudio_enum_devices_match("default", "uid-1");
		break;
	case ORACLE_CA_MATCH_DEFAULT_OUTPUT_FAILS:
		default_output_fails = true;
		result_bool = oracle_coreaudio_enum_devices_match("default", "uid-0");
		break;
	case ORACLE_CA_MATCH_DEFAULT_UID_FAILS:
		world[0].uid_fails = true;
		result_bool = oracle_coreaudio_enum_devices_match("default", "uid-0");
		break;
	case ORACLE_CA_MATCH_DEFAULT_STREAMS_ZERO:
		world[0].stream_bytes = 0;
		result_bool = oracle_coreaudio_enum_devices_match("default", "uid-0");
		break;
	case ORACLE_CA_MATCH_SAME_NAME_DIFFERENT_UID:
		world[1].name = "Speakers";
		result_bool = oracle_coreaudio_enum_devices_match("uid-0", "uid-1");
		break;

	case ORACLE_CA_DESKTOP_ALREADY_SET: {
		char *id = (char *)malloc(sizeof("existing"));

		memcpy(id, "existing", sizeof("existing"));
		oracle_coreaudio_enum_get_desktop_default_id(&id);
		capture_id(id);
		free(id);
		break;
	}
	case ORACLE_CA_DESKTOP_VIRTUAL_SYSTEM_OUTPUT: {
		char *id = NULL;

		system_output_id = 12;
		oracle_coreaudio_enum_get_desktop_default_id(&id);
		capture_id(id);
		free(id);
		break;
	}
	case ORACLE_CA_DESKTOP_NONVIRTUAL_FALLS_BACK: {
		char *id = NULL;

		listed_count = 3;
		listed_ids[2] = 12;
		system_output_id = 10;
		oracle_coreaudio_enum_get_desktop_default_id(&id);
		capture_id(id);
		free(id);
		break;
	}
	case ORACLE_CA_DESKTOP_NO_VIRTUAL_EMPTY: {
		char *id = NULL;

		system_output_id = 10;
		oracle_coreaudio_enum_get_desktop_default_id(&id);
		capture_id(id);
		free(id);
		break;
	}
	case ORACLE_CA_DESKTOP_SYSTEM_FAILS: {
		char *id = NULL;

		system_output_fails = true;
		oracle_coreaudio_enum_get_desktop_default_id(&id);
		capture_id(id);
		free(id);
		break;
	}
	case ORACLE_CA_DESKTOP_SYSTEM_STREAMS_ZERO: {
		char *id = NULL;

		world[0].stream_bytes = 0;
		system_output_id = 10;
		oracle_coreaudio_enum_get_desktop_default_id(&id);
		capture_id(id);
		free(id);
		break;
	}
	case ORACLE_CA_DESKTOP_SYSTEM_UID_FAILS: {
		char *id = NULL;

		world[0].uid_fails = true;
		system_output_id = 10;
		oracle_coreaudio_enum_get_desktop_default_id(&id);
		capture_id(id);
		free(id);
		break;
	}

	case ORACLE_CA_AVAILABLE:
		result_bool = oracle_coreaudio_enum_available();
		break;

	default:
		abort();
	}
}

/* The two files under test, compiled in this translation unit after the
 * fakes and rules they call. obs_enum_audio_monitoring_device() and
 * enum_audio_devices() name themselves with __FUNCTION__, a GCC, Clang and
 * MSVC extension that -Wpedantic rejects; the files are compiled unmodified. */
#if defined(__GNUC__) || defined(__clang__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wpedantic"
#endif
#include "audio-monitoring/osx/coreaudio-enum-devices.c.h"
#include "audio-monitoring/osx/coreaudio-monitoring-available.c.h"
#if defined(__GNUC__) || defined(__clang__)
#pragma GCC diagnostic pop
#endif
