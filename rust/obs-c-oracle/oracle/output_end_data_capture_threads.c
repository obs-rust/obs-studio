/* Tier 3 (#6862): the unchanged end_data_capture_thread(),
 * shutdown_unstarted_encoders() and shutdown_unstarted_encoders_thread() of
 * libobs/obs-output-end-data-capture-threads.c.h, renamed oracle_*, against
 * the Rust work_with().
 *
 * Both run over the same real-layout struct obs_output with scripted flags,
 * delay and encoder slots (each set slot a distinct marker encoder). The
 * Rust reaches it through the production adapter
 * (libobs/obs-output-end-data-capture-threads-fields.c.h, compiled here under
 * its own names, the one definition of each adapter in the oracle library);
 * the original runs the C decisions of oracle/output_stop.c and
 * oracle/output_raw_audio.c. Recording stand-ins take the place of
 * stop_video_encoders(), stop_audio_encoders(), stop_raw_video(),
 * stop_raw_audio(), obs_service_deactivate(), obs_output_cleanup_delay(),
 * os_atomic_set_bool(), do_output_signal(), os_event_signal() and
 * obs_encoder_shutdown_unstarted(). Each logs its arguments (which callback,
 * whether the video, service, event, output and encoder are the fixture's
 * own, the signal name, which atomic is set to what) and the output's
 * `active` and `end_data_capture_thread_active` when it ran. The callbacks
 * are stand-in markers, so a stop that names the wrong one shows. Each run
 * gives the log, both atomics afterwards and whether the body returned NULL.
 * Planted mutants of the originals run through the same fixture.
 *
 * _NO_CRT_STDIO_INLINE: nothing here formats, so the MSVC UCRT's inline
 * stdio stays declarations only and a COFF link never pulls this member
 * into an unrelated test. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define OECT_TLS __declspec(thread)
#else
#define OECT_TLS _Thread_local
#endif

#define OECT_LOG_MAX 24

enum oect_op {
	OECT_STOP_VIDEO = 1,
	OECT_STOP_AUDIO,
	OECT_STOP_RAW_VIDEO,
	OECT_STOP_RAW_AUDIO,
	OECT_DEACTIVATE_SERVICE,
	OECT_CLEANUP_DELAY,
	OECT_SET_BOOL,
	OECT_SIGNAL,
	OECT_EVENT,
	OECT_SHUTDOWN,
};

/* Which function a run calls. */
enum oect_mode {
	OECT_END_THREAD,      /* end_data_capture_thread(output) */
	OECT_SHUTDOWN_ONLY,   /* shutdown_unstarted_encoders(output) */
	OECT_SHUTDOWN_THREAD, /* shutdown_unstarted_encoders_thread(output) */
};

/* One run as the Rust test scripts it. */
struct oect_input {
	uint32_t flags;
	uint32_t mode;
	uint64_t active_delay_ns;
	uint32_t video_mask; /* bit i: video_encoders[i] holds an encoder */
	uint32_t audio_mask; /* bit i: audio_encoders[i] holds an encoder */
};

/* One logged step. `arg`: STOP_VIDEO and STOP_AUDIO, the callback (1
 * process_delay, 2 interleave_packets, 3 default_encoded_callback, 0 other);
 * STOP_RAW_VIDEO, 1 when the callback is default_raw_video_callback;
 * SET_BOOL, the atomic (1 active, 2 end_data_capture_thread_active, 3
 * other); SHUTDOWN, the slot (0x100 for video, | its index, 0xffff for an
 * encoder in no slot). `ok`: the rest of the arguments are the fixture's own
 * (the output, its video, its service with remove false, its stopping
 * event, "deactivate", a set to false). `active` and `thread_active`: the
 * two atomics when the step ran. */
struct oect_entry {
	uint32_t op;
	uint32_t ok;
	uint32_t arg;
	uint32_t active;
	uint32_t thread_active;
	uint32_t pad;
};

struct oect_run {
	uint32_t log_count;
	uint32_t active;
	uint32_t thread_active;
	uint32_t ret_null;
	struct oect_entry log[OECT_LOG_MAX];
};

struct oect_fixture {
	struct obs_output output;
	struct oect_run *run;
};
static OECT_TLS struct oect_fixture *current;

static char oect_video_marker;
static char oect_service_marker;
static char oect_event_marker;
static char oect_video_encoders[MAX_OUTPUT_VIDEO_ENCODERS];
static char oect_audio_encoders[MAX_OUTPUT_AUDIO_ENCODERS];

static struct oect_entry *oect_next(uint32_t op, bool ok, uint32_t arg)
{
	struct oect_fixture *f = current;
	struct oect_run *run = f->run;
	struct oect_entry *e = NULL;
	if (run->log_count < OECT_LOG_MAX) {
		e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1u : 0u;
		e->arg = arg;
		e->active = os_atomic_load_bool(&f->output.active) ? 1u : 0u;
		e->thread_active = os_atomic_load_bool(&f->output.end_data_capture_thread_active) ? 1u : 0u;
	}
	run->log_count++;
	return e;
}

/* The callbacks: markers, never called. */
static void oect_process_delay(void *data, struct encoder_packet *packet, struct encoder_packet_time *packet_time)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(packet_time);
	abort();
}

static void oect_interleave_packets(void *data, struct encoder_packet *packet, struct encoder_packet_time *packet_time)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(packet_time);
	abort();
}

static inline void oect_default_encoded_callback(void *data, struct encoder_packet *packet,
						 struct encoder_packet_time *packet_time)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(packet_time);
	abort();
}

static inline void oect_default_raw_video_callback(void *param, struct video_data *frame)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(frame);
	abort();
}

static uint32_t oect_callback_id(encoded_callback_t cb)
{
	if (cb == oect_process_delay)
		return 1;
	if (cb == oect_interleave_packets)
		return 2;
	if (cb == oect_default_encoded_callback)
		return 3;
	return 0;
}

static inline void oect_stop_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	oect_next(OECT_STOP_VIDEO, output == &current->output, oect_callback_id(encoded_callback));
}

static inline void oect_stop_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	oect_next(OECT_STOP_AUDIO, output == &current->output, oect_callback_id(encoded_callback));
}

static void oect_stop_raw_video(video_t *video, void (*callback)(void *param, struct video_data *frame), void *param)
{
	bool ok = video == (video_t *)&oect_video_marker && param == &current->output;
	oect_next(OECT_STOP_RAW_VIDEO, ok, callback == oect_default_raw_video_callback ? 1u : 0u);
}

static inline void oect_stop_raw_audio(obs_output_t *output)
{
	oect_next(OECT_STOP_RAW_AUDIO, output == &current->output, 0);
}

static void oect_service_deactivate(struct obs_service *service, bool remove)
{
	oect_next(OECT_DEACTIVATE_SERVICE, service == (struct obs_service *)&oect_service_marker && !remove, 0);
}

static void oect_cleanup_delay(obs_output_t *output)
{
	oect_next(OECT_CLEANUP_DELAY, output == &current->output, 0);
}

static void oect_set_bool(volatile bool *ptr, bool val)
{
	struct oect_fixture *f = current;
	uint32_t which = ptr == &f->output.active ? 1u : ptr == &f->output.end_data_capture_thread_active ? 2u : 3u;
	oect_next(OECT_SET_BOOL, !val, which);
	os_atomic_set_bool(ptr, val);
}

static void oect_output_signal(struct obs_output *output, const char *signal)
{
	bool ok = output == &current->output && signal && strcmp(signal, "deactivate") == 0;
	oect_next(OECT_SIGNAL, ok, 0);
}

static void oect_event_signal(os_event_t *event)
{
	oect_next(OECT_EVENT, event == (os_event_t *)&oect_event_marker, 0);
}

static void oect_shutdown_unstarted(obs_encoder_t *encoder)
{
	const char *p = (const char *)encoder;
	uint32_t slot = 0xffff;
	bool ok = false;
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (p == &oect_video_encoders[i]) {
			slot = 0x100u | (uint32_t)i;
			ok = current->output.video_encoders[i] == encoder;
		}
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (p == &oect_audio_encoders[i]) {
			slot = (uint32_t)i;
			ok = current->output.audio_encoders[i] == encoder;
		}
	}
	oect_next(OECT_SHUTDOWN, ok, slot);
}

#define process_delay oect_process_delay
#define interleave_packets oect_interleave_packets
#define default_encoded_callback oect_default_encoded_callback
#define default_raw_video_callback oect_default_raw_video_callback
#define stop_video_encoders oect_stop_video_encoders
#define stop_audio_encoders oect_stop_audio_encoders
#define stop_raw_video oect_stop_raw_video
#define stop_raw_audio oect_stop_raw_audio
#define obs_service_deactivate oect_service_deactivate
#define obs_output_cleanup_delay oect_cleanup_delay
#define os_atomic_set_bool oect_set_bool
#define do_output_signal oect_output_signal
/* The build names it oracle_os_event_signal (-D): the stand-in replaces that. */
#undef os_event_signal
#define os_event_signal oect_event_signal
#define obs_encoder_shutdown_unstarted oect_shutdown_unstarted

/* The production adapter the Rust calls, under its real names. */
#include "libobs/obs-output-end-data-capture-threads-fields.c.h"

/* The last step of the two threads, which is the Rust owner's in libobs
 * (#7705): here it is recorded as the C's. */
void oracle_output_end_data_capture_threads_finished(obs_output_t *output);
void oracle_output_end_data_capture_threads_finished(obs_output_t *output)
{
	os_atomic_set_bool(&output->end_data_capture_thread_active, false);
}

/* The originals, with the C decisions of oracle/output_stop.c and
 * oracle/output_raw_audio.c. */
bool oracle_obs_output_stop_encoded(uint32_t flags);
bool oracle_obs_output_stop_delay_on(uint64_t active_delay_ns);
bool oracle_obs_output_stop_has_video(uint32_t flags);
bool oracle_obs_output_stop_has_audio(uint32_t flags);
bool oracle_obs_output_stop_service(uint32_t flags);
bool oracle_obs_output_raw_audio_interleave(bool has_video, bool has_audio);
#define obs_output_stop_encoded oracle_obs_output_stop_encoded
#define obs_output_stop_delay_on oracle_obs_output_stop_delay_on
#define obs_output_stop_has_video oracle_obs_output_stop_has_video
#define obs_output_stop_has_audio oracle_obs_output_stop_has_audio
#define obs_output_stop_service oracle_obs_output_stop_service
#define obs_output_raw_audio_interleave oracle_obs_output_raw_audio_interleave
#define end_data_capture_thread oracle_end_data_capture_thread
#define shutdown_unstarted_encoders oracle_shutdown_unstarted_encoders
#define shutdown_unstarted_encoders_thread oracle_shutdown_unstarted_encoders_thread
#include "libobs/obs-output-end-data-capture-threads.c.h"
#undef shutdown_unstarted_encoders_thread
#undef shutdown_unstarted_encoders
#undef end_data_capture_thread

/* Planted mutants of the originals, each one change. */
struct oect_shape {
	bool delay_ignored;        /* no process_delay: the delay is not looked at */
	bool never_interleave;     /* default_encoded_callback with video and audio */
	bool audio_first;          /* the audio encoders stopped before the video */
	bool no_raw_audio;         /* a raw output's audio never stopped */
	bool service_always;       /* the service deactivated without its flag */
	bool remove_service;       /* obs_service_deactivate(service, true) */
	bool cleanup_always;       /* the delay cleaned up without a delay */
	bool signal_before;        /* "deactivate" before `active` is cleared */
	bool event_before;         /* stopping_event before "deactivate" */
	bool thread_flag_first;    /* end_data_capture_thread_active cleared first */
	bool shutdown_audio_first; /* the audio slots shut down before the video */
	bool shutdown_empty;       /* every slot shut down, set or not */
	bool shutdown_keep_flag;   /* the shutdown thread leaves its flag set */
};

static OECT_TLS const struct oect_shape *current_shape;

static void *oect_mutant_end_thread(void *data)
{
	const struct oect_shape *m = current_shape;
	encoded_callback_t encoded_callback;
	obs_output_t *output = data;
	bool has_video = obs_output_stop_has_video(output->info.flags);
	bool has_audio = obs_output_stop_has_audio(output->info.flags);

	if (m->thread_flag_first)
		os_atomic_set_bool(&output->end_data_capture_thread_active, false);

	if (obs_output_stop_encoded(output->info.flags)) {
		if (!m->delay_ignored && obs_output_stop_delay_on(output->active_delay_ns))
			encoded_callback = process_delay;
		else
			encoded_callback = !m->never_interleave && obs_output_raw_audio_interleave(has_video, has_audio)
						   ? interleave_packets
						   : default_encoded_callback;

		if (m->audio_first && has_audio)
			stop_audio_encoders(output, encoded_callback);
		if (has_video)
			stop_video_encoders(output, encoded_callback);
		if (!m->audio_first && has_audio)
			stop_audio_encoders(output, encoded_callback);
	} else {
		if (has_video)
			stop_raw_video(output->video, default_raw_video_callback, output);
		if (has_audio && !m->no_raw_audio)
			stop_raw_audio(output);
	}

	if (m->service_always || obs_output_stop_service(output->info.flags))
		obs_service_deactivate(output->service, m->remove_service);

	if (m->cleanup_always || obs_output_stop_delay_on(output->active_delay_ns))
		obs_output_cleanup_delay(output);

	if (m->signal_before)
		do_output_signal(output, "deactivate");
	os_atomic_set_bool(&output->active, false);
	if (m->event_before)
		os_event_signal(output->stopping_event);
	if (!m->signal_before)
		do_output_signal(output, "deactivate");
	if (!m->event_before)
		os_event_signal(output->stopping_event);
	if (!m->thread_flag_first)
		os_atomic_set_bool(&output->end_data_capture_thread_active, false);

	return NULL;
}

static void oect_mutant_shutdown_video(obs_output_t *output)
{
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (current_shape->shutdown_empty || output->video_encoders[i])
			obs_encoder_shutdown_unstarted(output->video_encoders[i]);
	}
}

static void oect_mutant_shutdown_audio(obs_output_t *output)
{
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (current_shape->shutdown_empty || output->audio_encoders[i])
			obs_encoder_shutdown_unstarted(output->audio_encoders[i]);
	}
}

static void oect_mutant_shutdown(obs_output_t *output)
{
	if (current_shape->shutdown_audio_first) {
		oect_mutant_shutdown_audio(output);
		oect_mutant_shutdown_video(output);
	} else {
		oect_mutant_shutdown_video(output);
		oect_mutant_shutdown_audio(output);
	}
}

static void *oect_mutant_shutdown_thread(void *data)
{
	obs_output_t *output = data;
	oect_mutant_shutdown(output);
	if (!current_shape->shutdown_keep_flag)
		os_atomic_set_bool(&output->end_data_capture_thread_active, false);
	return NULL;
}

#undef obs_output_raw_audio_interleave
#undef obs_output_stop_service
#undef obs_output_stop_has_audio
#undef obs_output_stop_has_video
#undef obs_output_stop_delay_on
#undef obs_output_stop_encoded
#undef obs_encoder_shutdown_unstarted
#undef os_event_signal
#undef do_output_signal
#undef os_atomic_set_bool
#undef obs_output_cleanup_delay
#undef obs_service_deactivate
#undef stop_raw_audio
#undef stop_raw_video
#undef stop_audio_encoders
#undef stop_video_encoders
#undef default_raw_video_callback
#undef default_encoded_callback
#undef interleave_packets
#undef process_delay

static const struct oect_shape shapes[] = {
	{.delay_ignored = true},      {.never_interleave = true},     {.audio_first = true},
	{.no_raw_audio = true},       {.service_always = true},       {.remove_service = true},
	{.cleanup_always = true},     {.signal_before = true},        {.event_before = true},
	{.thread_flag_first = true},  {.shutdown_audio_first = true}, {.shutdown_empty = true},
	{.shutdown_keep_flag = true},
};

#define OECT_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void *(*oect_thread_fn)(void *data);
typedef void (*oect_shutdown_fn)(obs_output_t *output);

/* The three functions under test. */
struct oect_fns {
	oect_thread_fn end_thread;
	oect_shutdown_fn shutdown;
	oect_thread_fn shutdown_thread;
};

static const struct oect_fns oect_originals = {
	oracle_end_data_capture_thread,
	oracle_shutdown_unstarted_encoders,
	oracle_shutdown_unstarted_encoders_thread,
};

static const struct oect_fns oect_mutants = {
	oect_mutant_end_thread,
	oect_mutant_shutdown,
	oect_mutant_shutdown_thread,
};

static void oect_run_one(const struct oect_fns *fns, const struct oect_input *cfg, struct oect_run *run)
{
	if (cfg->mode > OECT_SHUTDOWN_THREAD)
		abort();
	struct oect_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->run = run;
	f->output.context.name = "ending output";
	f->output.info.flags = cfg->flags;
	f->output.active_delay_ns = cfg->active_delay_ns;
	f->output.video = (video_t *)&oect_video_marker;
	f->output.service = (struct obs_service *)&oect_service_marker;
	f->output.stopping_event = (os_event_t *)&oect_event_marker;
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (cfg->video_mask & (1u << i))
			f->output.video_encoders[i] = (obs_encoder_t *)&oect_video_encoders[i];
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (cfg->audio_mask & (1u << i))
			f->output.audio_encoders[i] = (obs_encoder_t *)&oect_audio_encoders[i];
	}
	os_atomic_set_bool(&f->output.active, true);
	os_atomic_set_bool(&f->output.end_data_capture_thread_active, true);

	current = f;
	void *ret = NULL;
	if (cfg->mode == OECT_END_THREAD)
		ret = fns->end_thread(&f->output);
	else if (cfg->mode == OECT_SHUTDOWN_ONLY)
		fns->shutdown(&f->output);
	else
		ret = fns->shutdown_thread(&f->output);
	current = NULL;

	run->ret_null = ret == NULL ? 1u : 0u;
	run->active = os_atomic_load_bool(&f->output.active) ? 1u : 0u;
	run->thread_active = os_atomic_load_bool(&f->output.end_data_capture_thread_active) ? 1u : 0u;
	free(f);
}

void oracle_output_end_data_capture_threads_layout(size_t *out);
void oracle_output_end_data_capture_threads_run(const struct oect_fns *fns, const struct oect_input *cfg,
						struct oect_run *run);
unsigned oracle_output_end_data_capture_threads_mutants(void);
void oracle_output_end_data_capture_threads_mutant_run(unsigned index, const struct oect_input *cfg,
						       struct oect_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_end_data_capture_threads_layout(size_t *out)
{
	out[0] = sizeof(struct oect_input);
	out[1] = sizeof(struct oect_entry);
	out[2] = sizeof(struct oect_run);
	out[3] = sizeof(struct oect_fns);
	out[4] = MAX_OUTPUT_VIDEO_ENCODERS;
	out[5] = MAX_OUTPUT_AUDIO_ENCODERS;
}

/* One run of `fns` (NULL: the originals). */
void oracle_output_end_data_capture_threads_run(const struct oect_fns *fns, const struct oect_input *cfg,
						struct oect_run *run)
{
	oect_run_one(fns ? fns : &oect_originals, cfg, run);
}

unsigned oracle_output_end_data_capture_threads_mutants(void)
{
	return (unsigned)OECT_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_end_data_capture_threads_mutant_run(unsigned index, const struct oect_input *cfg,
						       struct oect_run *run)
{
	if (index >= OECT_MUTANTS)
		abort();
	current_shape = &shapes[index];
	oect_run_one(&oect_mutants, cfg, run);
	current_shape = NULL;
}
