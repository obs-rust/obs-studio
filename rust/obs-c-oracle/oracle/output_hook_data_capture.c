/* Tier 3 (#6917): the unchanged hook_data_capture() of
 * libobs/obs-output-hook-data-capture.c.h, renamed oracle_hook_data_capture,
 * against the Rust export obs_output_hook_data_capture().
 *
 * Both run over the same real-layout struct obs_output with scripted flags,
 * delay_sec, delay_flags and preserve_active(). The export reaches it
 * through the production adapter
 * (libobs/obs-output-hook-data-capture-fields.c.h, compiled here under its
 * own names, the one definition of each adapter in the oracle library); the
 * original runs the C decisions of oracle/output_raw_audio.c. Recording
 * stand-ins take the place of pthread_mutex_lock(), pthread_mutex_unlock(),
 * reset_packet_data(), os_atomic_set_bool(), blog(), preserve_active(),
 * start_audio_encoders(), start_video_encoders(), start_raw_video(),
 * obs_output_get_video_conversion() and start_raw_audio(). Each logs its
 * arguments (which callback, whether the mutex, video, conversion and
 * output are the fixture's own, the log line's level, format and values)
 * and whether the interleave mutex was held and delay_active set when it
 * ran; the atomic also logs the delay fields it publishes. The callbacks are
 * stand-in markers, so a start that names the wrong one shows. Each run
 * gives the log and the delay fields afterwards. Planted mutants of the
 * original run through the same fixture.
 *
 * _NO_CRT_STDIO_INLINE: nothing here formats, so the MSVC UCRT's inline
 * stdio stays declarations only and a COFF link never pulls this member
 * into an unrelated test. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define OHDC_TLS __declspec(thread)
#else
#define OHDC_TLS _Thread_local
#endif

#define OHDC_LOG_MAX 16

enum ohdc_op {
	OHDC_LOCK = 1,
	OHDC_UNLOCK,
	OHDC_RESET,
	OHDC_SET_BOOL,
	OHDC_LOG,
	OHDC_START_AUDIO,
	OHDC_START_VIDEO,
	OHDC_START_RAW_VIDEO,
	OHDC_START_RAW_AUDIO,
};

/* One run as the Rust test scripts it. */
struct ohdc_input {
	uint32_t flags;
	uint32_t delay_sec;
	uint32_t delay_flags;
	uint32_t preserve; /* what preserve_active() answers */
};

/* One logged step. `ok`: the arguments are the fixture's own (the mutex,
 * the output, its video and conversion, divisor 1, delay_active set to true,
 * LOG_INFO with the original's format and the output's name). `arg`:
 * START_AUDIO and START_VIDEO, the callback (1 process_delay, 2
 * interleave_packets, 3 default_encoded_callback, 0 other); START_RAW_VIDEO,
 * 1 when the callback is default_raw_video_callback; SET_BOOL, the
 * delay_callback's id, | 0x10 when delay_cur_flags is delay_flags; LOG, the
 * logged delay. `value`: SET_BOOL, active_delay_ns; LOG, the preserve word
 * (1 "on", 0 "off", 2 other). `locked` and `delay_active`: the interleave
 * mutex held and delay_active set when the step ran. */
struct ohdc_entry {
	uint32_t op;
	uint32_t ok;
	uint32_t arg;
	uint32_t locked;
	uint32_t delay_active;
	uint32_t pad;
	uint64_t value;
};

struct ohdc_run {
	uint32_t log_count;
	uint32_t delay_active;
	uint32_t delay_callback; /* id, as `arg` above */
	uint32_t delay_cur_flags;
	uint64_t active_delay_ns;
	struct ohdc_entry log[OHDC_LOG_MAX];
};

struct ohdc_fixture {
	struct obs_output output;
	struct ohdc_run *run;
	bool preserve;
	bool locked;
};
static OHDC_TLS struct ohdc_fixture *current;

static char ohdc_video_marker;
static struct video_scale_info ohdc_conversion_marker;

static struct ohdc_entry *ohdc_next(uint32_t op, bool ok, uint32_t arg, uint64_t value)
{
	struct ohdc_fixture *f = current;
	struct ohdc_run *run = f->run;
	struct ohdc_entry *e = NULL;
	if (run->log_count < OHDC_LOG_MAX) {
		e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1u : 0u;
		e->arg = arg;
		e->locked = f->locked ? 1u : 0u;
		e->delay_active = os_atomic_load_bool(&f->output.delay_active) ? 1u : 0u;
		e->value = value;
	}
	run->log_count++;
	return e;
}

/* The callbacks: markers, never called. */
static void ohdc_process_delay(void *data, struct encoder_packet *packet, struct encoder_packet_time *packet_time)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(packet_time);
	abort();
}

static void ohdc_interleave_packets(void *data, struct encoder_packet *packet, struct encoder_packet_time *packet_time)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(packet_time);
	abort();
}

static inline void ohdc_default_encoded_callback(void *data, struct encoder_packet *packet,
						 struct encoder_packet_time *packet_time)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(packet_time);
	abort();
}

static inline void ohdc_default_raw_video_callback(void *param, struct video_data *frame)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(frame);
	abort();
}

static uint32_t ohdc_callback_id(encoded_callback_t cb)
{
	if (cb == ohdc_process_delay)
		return 1;
	if (cb == ohdc_interleave_packets)
		return 2;
	if (cb == ohdc_default_encoded_callback)
		return 3;
	return 0;
}

static int ohdc_lock(pthread_mutex_t *mutex)
{
	ohdc_next(OHDC_LOCK, mutex == &current->output.interleaved_mutex && !current->locked, 0, 0);
	current->locked = true;
	return 0;
}

static int ohdc_unlock(pthread_mutex_t *mutex)
{
	bool ok = mutex == &current->output.interleaved_mutex && current->locked;
	current->locked = false;
	ohdc_next(OHDC_UNLOCK, ok, 0, 0);
	return 0;
}

static inline void ohdc_reset_packet_data(obs_output_t *output)
{
	ohdc_next(OHDC_RESET, output == &current->output, 0, 0);
}

static void ohdc_set_bool(volatile bool *ptr, bool val)
{
	struct obs_output *o = &current->output;
	uint32_t arg = ohdc_callback_id(o->delay_callback) | (o->delay_cur_flags == o->delay_flags ? 0x10u : 0u);
	ohdc_next(OHDC_SET_BOOL, ptr == &o->delay_active && val, arg, o->active_delay_ns);
	os_atomic_set_bool(ptr, val);
}

static inline bool ohdc_preserve_active(struct obs_output *output)
{
	if (output != &current->output)
		abort();
	return current->preserve;
}

static const char ohdc_format[] = "Output '%s': %" PRIu32 " second delay "
				  "active, preserve on disconnect is %s";

static void ohdc_blog(int level, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	const char *name = va_arg(args, const char *);
	unsigned int delay = va_arg(args, unsigned int);
	const char *preserve = va_arg(args, const char *);
	va_end(args);
	bool ok = level == LOG_INFO && strcmp(format, ohdc_format) == 0 && name == current->output.context.name;
	uint64_t word = strcmp(preserve, "on") == 0 ? 1u : strcmp(preserve, "off") == 0 ? 0u : 2u;
	ohdc_next(OHDC_LOG, ok, delay, word);
}

static inline void ohdc_start_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	ohdc_next(OHDC_START_AUDIO, output == &current->output, ohdc_callback_id(encoded_callback), 0);
}

static inline void ohdc_start_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	ohdc_next(OHDC_START_VIDEO, output == &current->output, ohdc_callback_id(encoded_callback), 0);
}

static const struct video_scale_info *ohdc_video_conversion(obs_output_t *output)
{
	return output == &current->output ? &ohdc_conversion_marker : NULL;
}

static void ohdc_start_raw_video(video_t *video, const struct video_scale_info *conversion, uint32_t frame_rate_divisor,
				 void (*callback)(void *param, struct video_data *frame), void *param)
{
	bool ok = video == (video_t *)&ohdc_video_marker && conversion == &ohdc_conversion_marker &&
		  frame_rate_divisor == 1 && param == &current->output;
	ohdc_next(OHDC_START_RAW_VIDEO, ok, callback == ohdc_default_raw_video_callback ? 1u : 0u, 0);
}

static inline void ohdc_start_raw_audio(obs_output_t *output)
{
	ohdc_next(OHDC_START_RAW_AUDIO, output == &current->output, 0, 0);
}

#define process_delay ohdc_process_delay
#define interleave_packets ohdc_interleave_packets
#define default_encoded_callback ohdc_default_encoded_callback
#define default_raw_video_callback ohdc_default_raw_video_callback
#undef pthread_mutex_lock
#define pthread_mutex_lock ohdc_lock
#undef pthread_mutex_unlock
#define pthread_mutex_unlock ohdc_unlock
#define reset_packet_data ohdc_reset_packet_data
#define os_atomic_set_bool ohdc_set_bool
#define preserve_active ohdc_preserve_active
#define blog ohdc_blog
#define start_audio_encoders ohdc_start_audio_encoders
#define start_video_encoders ohdc_start_video_encoders
#define obs_output_get_video_conversion ohdc_video_conversion
#define start_raw_video ohdc_start_raw_video
#define start_raw_audio ohdc_start_raw_audio

/* The production adapter the Rust export calls, under its real names. Its
 * forwarder names the export and is never used here. */
#include "libobs/obs-output-hook-data-capture-fields.c.h"

/* The original, with the C decisions of oracle/output_raw_audio.c and the
 * flag tests of obs-output.c.h. */
static inline bool flag_encoded(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_ENCODED) != 0;
}

static inline bool flag_video(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_VIDEO) != 0;
}

static inline bool flag_audio(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_AUDIO) != 0;
}

bool oracle_obs_output_raw_audio_interleave(bool has_video, bool has_audio);
bool oracle_obs_output_raw_audio_delay_on(uint32_t delay_sec);
uint64_t oracle_obs_output_raw_audio_delay_ns(uint32_t delay_sec);
#define obs_output_raw_audio_interleave oracle_obs_output_raw_audio_interleave
#define obs_output_raw_audio_delay_on oracle_obs_output_raw_audio_delay_on
#define obs_output_raw_audio_delay_ns oracle_obs_output_raw_audio_delay_ns
#define hook_data_capture oracle_hook_data_capture
#include "libobs/obs-output-hook-data-capture.c.h"
#undef hook_data_capture

/* Planted mutants of the original, each one change. */
struct ohdc_shape {
	bool no_lock;           /* the packet data reset without the mutex */
	bool no_reset;          /* the packet data not reset */
	bool never_interleave;  /* default_encoded_callback with video and audio */
	bool always_interleave; /* interleave_packets with one track */
	bool delay_ignored;     /* the delay not looked at */
	bool active_first;      /* delay_active set before the delay fields */
	bool wrap_self;         /* delay_callback set after the swap: process_delay */
	bool delay_ms;          /* active_delay_ns in milliseconds' scale */
	bool no_log;            /* the delay line not logged */
	bool preserve_flipped;  /* "on" and "off" swapped */
	bool video_first;       /* the video encoders started before the audio */
	bool raw_audio_first;   /* the raw audio started before the raw video */
	bool no_conversion;     /* start_raw_video() with a NULL conversion */
	bool raw_both;          /* the raw path also run for an encoded output */
};

static OHDC_TLS const struct ohdc_shape *current_shape;

static void ohdc_mutant(struct obs_output *output)
{
	const struct ohdc_shape *m = current_shape;
	encoded_callback_t encoded_callback;
	bool has_video = flag_video(output);
	bool has_audio = flag_audio(output);

	if (flag_encoded(output)) {
		if (!m->no_lock)
			pthread_mutex_lock(&output->interleaved_mutex);
		if (!m->no_reset)
			reset_packet_data(output);
		if (!m->no_lock)
			pthread_mutex_unlock(&output->interleaved_mutex);

		bool both = obs_output_raw_audio_interleave(has_video, has_audio);
		if (m->never_interleave)
			both = false;
		if (m->always_interleave)
			both = has_video || has_audio;
		encoded_callback = both ? interleave_packets : default_encoded_callback;

		if (!m->delay_ignored && obs_output_raw_audio_delay_on(output->delay_sec)) {
			if (m->active_first)
				os_atomic_set_bool(&output->delay_active, true);
			output->active_delay_ns = m->delay_ms ? (uint64_t)output->delay_sec * 1000000ULL
							      : obs_output_raw_audio_delay_ns(output->delay_sec);
			output->delay_cur_flags = output->delay_flags;
			if (!m->wrap_self)
				output->delay_callback = encoded_callback;
			encoded_callback = process_delay;
			if (m->wrap_self)
				output->delay_callback = encoded_callback;
			if (!m->active_first)
				os_atomic_set_bool(&output->delay_active, true);

			bool preserve = preserve_active(output);
			if (m->preserve_flipped)
				preserve = !preserve;
			if (!m->no_log)
				blog(LOG_INFO,
				     "Output '%s': %" PRIu32 " second delay "
				     "active, preserve on disconnect is %s",
				     output->context.name, output->delay_sec, preserve ? "on" : "off");
		}

		if (m->video_first && has_video)
			start_video_encoders(output, encoded_callback);
		if (has_audio)
			start_audio_encoders(output, encoded_callback);
		if (!m->video_first && has_video)
			start_video_encoders(output, encoded_callback);
	}
	if (!flag_encoded(output) || m->raw_both) {
		if (m->raw_audio_first && has_audio)
			start_raw_audio(output);
		if (has_video)
			start_raw_video(output->video,
					m->no_conversion ? NULL : obs_output_get_video_conversion(output), 1,
					default_raw_video_callback, output);
		if (!m->raw_audio_first && has_audio)
			start_raw_audio(output);
	}
}

#undef obs_output_raw_audio_delay_ns
#undef obs_output_raw_audio_delay_on
#undef obs_output_raw_audio_interleave
#undef start_raw_audio
#undef start_raw_video
#undef obs_output_get_video_conversion
#undef start_video_encoders
#undef start_audio_encoders
#undef blog
#undef preserve_active
#undef os_atomic_set_bool
#undef reset_packet_data
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#undef default_raw_video_callback
#undef default_encoded_callback
#undef interleave_packets
#undef process_delay

static const struct ohdc_shape shapes[] = {
	{.no_lock = true},       {.no_reset = true},         {.never_interleave = true}, {.always_interleave = true},
	{.delay_ignored = true}, {.active_first = true},     {.wrap_self = true},        {.delay_ms = true},
	{.no_log = true},        {.preserve_flipped = true}, {.video_first = true},      {.raw_audio_first = true},
	{.no_conversion = true}, {.raw_both = true},
};

#define OHDC_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*ohdc_hook_fn)(struct obs_output *output);

static void ohdc_run_one(ohdc_hook_fn fn, const struct ohdc_input *cfg, struct ohdc_run *run)
{
	struct ohdc_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->run = run;
	f->preserve = cfg->preserve != 0;
	f->output.context.name = "hooked output";
	f->output.info.flags = cfg->flags;
	f->output.delay_sec = cfg->delay_sec;
	f->output.delay_flags = cfg->delay_flags;
	f->output.delay_cur_flags = ~cfg->delay_flags;
	f->output.video = (video_t *)&ohdc_video_marker;

	current = f;
	fn(&f->output);
	current = NULL;

	run->delay_active = os_atomic_load_bool(&f->output.delay_active) ? 1u : 0u;
	run->delay_callback = ohdc_callback_id(f->output.delay_callback) | (f->output.delay_callback ? 0u : 0x20u);
	run->delay_cur_flags = f->output.delay_cur_flags;
	run->active_delay_ns = f->output.active_delay_ns;
	if (f->locked)
		run->delay_callback |= 0x40u; /* the mutex left held */
	free(f);
}

void oracle_output_hook_data_capture_layout(size_t *out);
void oracle_output_hook_data_capture_run(ohdc_hook_fn fn, const struct ohdc_input *cfg, struct ohdc_run *run);
unsigned oracle_output_hook_data_capture_mutants(void);
void oracle_output_hook_data_capture_mutant_run(unsigned index, const struct ohdc_input *cfg, struct ohdc_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_hook_data_capture_layout(size_t *out)
{
	out[0] = sizeof(struct ohdc_input);
	out[1] = sizeof(struct ohdc_entry);
	out[2] = sizeof(struct ohdc_run);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_hook_data_capture_run(ohdc_hook_fn fn, const struct ohdc_input *cfg, struct ohdc_run *run)
{
	ohdc_run_one(fn ? fn : oracle_hook_data_capture, cfg, run);
}

unsigned oracle_output_hook_data_capture_mutants(void)
{
	return (unsigned)OHDC_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_hook_data_capture_mutant_run(unsigned index, const struct ohdc_input *cfg, struct ohdc_run *run)
{
	if (index >= OHDC_MUTANTS)
		abort();
	current_shape = &shapes[index];
	ohdc_run_one(ohdc_mutant, cfg, run);
	current_shape = NULL;
}
