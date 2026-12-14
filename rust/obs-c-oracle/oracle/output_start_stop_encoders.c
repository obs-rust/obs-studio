/* Tier 3 (#6821): the unchanged start_audio_encoders(),
 * start_video_encoders(), stop_audio_encoders() and stop_video_encoders()
 * of libobs/obs-output-start-stop-encoders.c.h, renamed oracle_*, against
 * the Rust exports obs_output_start_audio_encoders() and its three
 * siblings.
 *
 * Both run over the same real-layout struct obs_output whose audio and
 * video slots hold marker encoders (one distinct address per slot) or
 * NULL. The exports reach them through the production adapter
 * (libobs/obs-output-start-stop-encoders-fields.c.h, compiled here under
 * its own names, the one definition of each adapter in the oracle
 * library). Recording stand-ins take the place of obs_encoder_start() and
 * obs_encoder_stop(); each logs which slot's encoder it got (or NULL or an
 * unknown pointer), which callback, and whether its param is the output
 * itself. Planted mutants of the originals run through the same fixture.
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
#define SSE_TLS __declspec(thread)
#else
#define SSE_TLS _Thread_local
#endif

#define SSE_LOG_MAX 16

enum sse_op {
	SSE_START = 1,
	SSE_STOP,
};

/* Which function: start audio, start video, stop audio, stop video. */
enum sse_fn {
	SSE_START_AUDIO,
	SSE_START_VIDEO,
	SSE_STOP_AUDIO,
	SSE_STOP_VIDEO,
};

/* One call as the Rust test scripts it. Bit i of a mask: slot i holds an
 * encoder. `cb` picks the callback, 3 for NULL. */
struct sse_input {
	uint32_t audio_mask;
	uint32_t video_mask;
	uint8_t fn;
	uint8_t cb;
	uint8_t pad[6];
};

/* One logged call. `ok` is 1 when its param is the output itself; `arg`
 * the slot (0x00-0x0f audio, 0x10-0x1f video, 0xfe NULL, 0xff unknown)
 * plus the callback's index (0-2, 3 NULL, 4 unknown) shifted left by 8. */
struct sse_entry {
	uint32_t op;
	uint32_t ok;
	uint64_t arg;
};

struct sse_run {
	uint32_t log_count;
	uint32_t pad;
	struct sse_entry log[SSE_LOG_MAX];
};

struct sse_fixture {
	struct obs_output output;
	struct sse_run *run;
};
static SSE_TLS struct sse_fixture *current;
static char sse_audio_markers[MAX_OUTPUT_AUDIO_ENCODERS];
static char sse_video_markers[MAX_OUTPUT_VIDEO_ENCODERS];

/* The three callbacks the capture can pass. Never called. */
static void sse_cb0(void *data, struct encoder_packet *packet, struct encoder_packet_time *frame_time)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(frame_time);
	abort();
}

static void sse_cb1(void *data, struct encoder_packet *packet, struct encoder_packet_time *frame_time)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(frame_time);
	abort();
}

static void sse_cb2(void *data, struct encoder_packet *packet, struct encoder_packet_time *frame_time)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(frame_time);
	abort();
}

static const encoded_callback_t sse_callbacks[4] = {sse_cb0, sse_cb1, sse_cb2, NULL};

static uint64_t sse_slot_code(const obs_encoder_t *encoder)
{
	const char *p = (const char *)encoder;
	if (!p)
		return 0xfe;
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		if (p == &sse_audio_markers[i])
			return i;
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		if (p == &sse_video_markers[i])
			return 0x10 + i;
	return 0xff;
}

static uint64_t sse_cb_code(encoded_callback_t cb)
{
	for (uint64_t i = 0; i < 4; i++)
		if (cb == sse_callbacks[i])
			return i;
	return 4;
}

static void sse_record(uint32_t op, obs_encoder_t *encoder, encoded_callback_t cb, void *param)
{
	struct sse_run *run = current->run;
	if (run->log_count < SSE_LOG_MAX) {
		struct sse_entry *e = &run->log[run->log_count];
		e->op = op;
		e->ok = param == &current->output ? 1 : 0;
		e->arg = sse_slot_code(encoder) | (sse_cb_code(cb) << 8);
	}
	run->log_count++;
}

static void sse_encoder_start(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param)
{
	sse_record(SSE_START, encoder, new_packet, param);
}

static void sse_encoder_stop(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param)
{
	sse_record(SSE_STOP, encoder, new_packet, param);
}

#define obs_encoder_start sse_encoder_start
#define obs_encoder_stop sse_encoder_stop

/* The production adapter the Rust exports call, under its real names. Its
 * inline forwarders name the exports and are never used here. */
#include "libobs/obs-output-start-stop-encoders-fields.c.h"

/* The originals. */
#define start_audio_encoders oracle_start_audio_encoders
#define start_video_encoders oracle_start_video_encoders
#define stop_audio_encoders oracle_stop_audio_encoders
#define stop_video_encoders oracle_stop_video_encoders
#include "libobs/obs-output-start-stop-encoders.c.h"
#undef stop_video_encoders
#undef stop_audio_encoders
#undef start_video_encoders
#undef start_audio_encoders

/* Planted mutants of the originals, each one change. */
struct sse_shape {
	bool skip_last_slot;
	bool from_slot_one;
	bool other_array;
	bool no_null_check;
	bool reverse;
	bool swap_start_stop;
	bool null_callback;
	bool fixed_callback;
	bool null_param;
	bool first_only;
};

static SSE_TLS const struct sse_shape *current_shape;

static void sse_mutant(obs_output_t *output, encoded_callback_t cb, bool video, bool stop)
{
	const struct sse_shape *m = current_shape;
	bool array_video = m->other_array ? !video : video;
	size_t n = video ? MAX_OUTPUT_VIDEO_ENCODERS : MAX_OUTPUT_AUDIO_ENCODERS;
	size_t limit = array_video ? MAX_OUTPUT_VIDEO_ENCODERS : MAX_OUTPUT_AUDIO_ENCODERS;
	if (n > limit)
		n = limit;
	if (m->skip_last_slot)
		n--;
	if (m->null_callback)
		cb = NULL;
	else if (m->fixed_callback)
		cb = sse_cb0;
	void *param = m->null_param ? NULL : output;
	bool do_stop = m->swap_start_stop ? !stop : stop;

	for (size_t k = m->from_slot_one ? 1 : 0; k < n; k++) {
		size_t i = m->reverse ? n - 1 - k : k;
		obs_encoder_t *encoder = array_video ? output->video_encoders[i] : output->audio_encoders[i];
		if (encoder || m->no_null_check) {
			if (do_stop)
				obs_encoder_stop(encoder, cb, param);
			else
				obs_encoder_start(encoder, cb, param);
			if (m->first_only)
				break;
		}
	}
}

static void sse_mutant_start_audio(obs_output_t *output, encoded_callback_t cb)
{
	sse_mutant(output, cb, false, false);
}

static void sse_mutant_start_video(obs_output_t *output, encoded_callback_t cb)
{
	sse_mutant(output, cb, true, false);
}

static void sse_mutant_stop_audio(obs_output_t *output, encoded_callback_t cb)
{
	sse_mutant(output, cb, false, true);
}

static void sse_mutant_stop_video(obs_output_t *output, encoded_callback_t cb)
{
	sse_mutant(output, cb, true, true);
}

#undef obs_encoder_stop
#undef obs_encoder_start

static const struct sse_shape shapes[] = {
	{.skip_last_slot = true}, {.from_slot_one = true},   {.other_array = true},   {.no_null_check = true},
	{.reverse = true},        {.swap_start_stop = true}, {.null_callback = true}, {.fixed_callback = true},
	{.null_param = true},     {.first_only = true},
};

#define SSE_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*sse_fn_t)(struct obs_output *output, encoded_callback_t encoded_callback);

/* The four functions under test, in enum sse_fn order. */
struct sse_fns {
	sse_fn_t fns[4];
};

static const struct sse_fns sse_originals = {{
	oracle_start_audio_encoders,
	oracle_start_video_encoders,
	oracle_stop_audio_encoders,
	oracle_stop_video_encoders,
}};

static const struct sse_fns sse_mutants = {{
	sse_mutant_start_audio,
	sse_mutant_start_video,
	sse_mutant_stop_audio,
	sse_mutant_stop_video,
}};

static void sse_run_one(const struct sse_fns *fns, const struct sse_input *cfg, struct sse_run *run)
{
	if (cfg->fn > SSE_STOP_VIDEO || cfg->cb > 3)
		abort();
	struct sse_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->run = run;
	f->output.context.name = "encoded output";
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		f->output.audio_encoders[i] = (cfg->audio_mask >> i & 1) ? (obs_encoder_t *)&sse_audio_markers[i]
									 : NULL;
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		f->output.video_encoders[i] = (cfg->video_mask >> i & 1) ? (obs_encoder_t *)&sse_video_markers[i]
									 : NULL;

	current = f;
	fns->fns[cfg->fn](&f->output, sse_callbacks[cfg->cb]);
	current = NULL;

	free(f);
}

void oracle_output_start_stop_encoders_layout(size_t *out);
void oracle_output_start_stop_encoders_run(const struct sse_fns *fns, const struct sse_input *cfg, struct sse_run *run);
unsigned oracle_output_start_stop_encoders_mutants(void);
void oracle_output_start_stop_encoders_mutant_run(unsigned index, const struct sse_input *cfg, struct sse_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_start_stop_encoders_layout(size_t *out)
{
	out[0] = sizeof(struct sse_input);
	out[1] = sizeof(struct sse_run);
	out[2] = sizeof(struct sse_fns);
}

/* One run of the function `cfg->fn` picks from `fns` (NULL: the
 * originals). */
void oracle_output_start_stop_encoders_run(const struct sse_fns *fns, const struct sse_input *cfg, struct sse_run *run)
{
	sse_run_one(fns ? fns : &sse_originals, cfg, run);
}

unsigned oracle_output_start_stop_encoders_mutants(void)
{
	return (unsigned)SSE_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_start_stop_encoders_mutant_run(unsigned index, const struct sse_input *cfg, struct sse_run *run)
{
	if (index >= SSE_MUTANTS)
		abort();
	current_shape = &shapes[index];
	sse_run_one(&sse_mutants, cfg, run);
	current_shape = NULL;
}
