/* Characterize obs_source_audio_render() (#5923) and its three steps,
 * custom_audio_render(), audio_submix() and process_audio_source_tick(),
 * through the real libobs (hybrid and the C reference): what the audio mix
 * thread does for each source on every tick.
 *
 * - A source with an audio_render callback (a custom render): the mixes in
 *   both its audio_mixers and the tick's mixers are cleared before the
 *   callback, which gets the output buffers; a failed callback leaves the
 *   source pending with audio_ts 0, a callback with no timestamp stops there,
 *   and otherwise a tick mix the source is not on is cleared after it and
 *   the volume is applied.
 * - A source with an audio_mix callback: its mix buffer is cleared and the
 *   callback runs; when it succeeds, the block goes to
 *   obs_source_output_audio() (seen here through an audio capture callback).
 *   Then the tick below runs.
 * - Every other source (the tick): pending with no timestamp or less input
 *   than the tick; otherwise the input is peeked into mix 0, mixes 1 to 5
 *   copy it when in both masks and are cleared otherwise, mix 0 is cleared
 *   when not in both masks, and the volume is applied. A submix source
 *   (OBS_SOURCE_SUBMIX) fills mix 1 from bit 0 of its mixers and stops
 *   there, without the volume.
 *
 * The test sees one tick at a time. Three children (a custom render, an
 * audio_mix source without OBS_SOURCE_SUBMIX, which takes the tick, and a
 * submix source) sit under a composite parent on output channel 0, so the
 * mix thread renders them, then the parent, in each tick. When a case is
 * armed, the parent's callback first writes a sentinel to every buffer of
 * the case's child and sets its audio_mixers and audio_pending; in the next
 * tick the child's callback records what it was handed and sets the case's
 * fields and input, and the parent's callback copies what libobs left. The
 * tick's mixers are the mixes with raw audio callbacks: 0, 2 and 4. The
 * timestamps are far ahead of the clock, so nothing else in the tick
 * touches the children before the parent looks.
 *
 * Mixing needs core video, so the cases run (under xvfb-run) on Linux and
 * skip without a display. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs-internal.h>
#include <util/platform.h>
#include <util/threading.h>

#define CUSTOM_ID "test_source_audio_render_entry_custom"
#define TICK_ID "test_source_audio_render_entry_tick"
#define SUBMIX_ID "test_source_audio_render_entry_submix"
#define PARENT_ID "test_source_audio_render_entry_parent"

#define W 64
#define H 64
#define RATE 48000
#define CHANNELS 2
/* channels looked at: one past the tick's, which nothing but a clear of
 * every channel touches */
#define SEEN 3
#define FRAMES AUDIO_OUTPUT_FRAMES
/* far ahead of the clock */
#define TS (1ULL << 62)
#define TICK_MIXERS ((1u << 0) | (1u << 2) | (1u << 4))
#define ALL_MIXES 0x3fu
#define SENTINEL (-7.0f)
#define WAIT_MS 10000

static bool obs_up;

static void quiet_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (level > LOG_WARNING)
		return;
	vfprintf(stderr, format, args);
	fputc('\n', stderr);
}

/* ------------------------------------------------------------------------ */
/* the cases */

enum kind { CUSTOM, TICK, SUBMIX };

struct rcase {
	const char *what;
	enum kind kind;
	uint32_t audio_mixers;
	float volume;
	bool muted;
	/* the callback's result and timestamp (audio_ts for the tick) */
	bool success;
	uint64_t ts;
	/* frames of input queued for the tick */
	size_t input_frames;
	/* after */
	bool pending;
};

static struct rcase cases[] = {
	/* custom render */
	{.what = "custom: failed callback is pending",
	 .kind = CUSTOM,
	 .audio_mixers = ALL_MIXES,
	 .volume = 0.5f,
	 .success = false,
	 .ts = TS,
	 .pending = true},
	{.what = "custom: failed callback on no mix", .kind = CUSTOM, .volume = 1.0f, .ts = TS, .pending = true},
	{.what = "custom: no timestamp stops after the callback",
	 .kind = CUSTOM,
	 .audio_mixers = 0x01u,
	 .volume = 0.5f,
	 .success = true,
	 .ts = 0},
	{.what = "custom: tick mixes off the source are cleared after",
	 .kind = CUSTOM,
	 .audio_mixers = 0x01u,
	 .volume = 1.0f,
	 .success = true,
	 .ts = TS},
	{.what = "custom: volume 0.5 on every mix",
	 .kind = CUSTOM,
	 .audio_mixers = ALL_MIXES,
	 .volume = 0.5f,
	 .success = true,
	 .ts = TS},
	{.what = "custom: volume 0.5 on mixes 2 and 4",
	 .kind = CUSTOM,
	 .audio_mixers = 0x14u,
	 .volume = 0.5f,
	 .success = true,
	 .ts = TS},
	{.what = "custom: muted clears every mix",
	 .kind = CUSTOM,
	 .audio_mixers = ALL_MIXES,
	 .volume = 1.0f,
	 .muted = true,
	 .success = true,
	 .ts = TS},
	{.what = "custom: on no mix", .kind = CUSTOM, .volume = 2.0f, .success = true, .ts = TS},
	/* the tick, after an audio_mix callback that fails */
	{.what = "tick: no timestamp is pending",
	 .kind = TICK,
	 .audio_mixers = ALL_MIXES,
	 .volume = 1.0f,
	 .ts = 0,
	 .input_frames = FRAMES,
	 .pending = true},
	{.what = "tick: short input is pending",
	 .kind = TICK,
	 .audio_mixers = ALL_MIXES,
	 .volume = 1.0f,
	 .ts = TS,
	 .input_frames = FRAMES - 1,
	 .pending = true},
	{.what = "tick: no input is pending",
	 .kind = TICK,
	 .audio_mixers = ALL_MIXES,
	 .volume = 1.0f,
	 .ts = TS,
	 .input_frames = 0,
	 .pending = true},
	{.what = "tick: a tick of input on every mix",
	 .kind = TICK,
	 .audio_mixers = ALL_MIXES,
	 .volume = 1.0f,
	 .ts = TS,
	 .input_frames = FRAMES},
	{.what = "tick: two ticks of input on mixes 0 and 1",
	 .kind = TICK,
	 .audio_mixers = 0x03u,
	 .volume = 1.0f,
	 .ts = TS,
	 .input_frames = 2 * FRAMES},
	{.what = "tick: mixes 2 and 4 clear mix 0",
	 .kind = TICK,
	 .audio_mixers = 0x14u,
	 .volume = 1.0f,
	 .ts = TS,
	 .input_frames = FRAMES},
	{.what = "tick: volume 0.5",
	 .kind = TICK,
	 .audio_mixers = ALL_MIXES,
	 .volume = 0.5f,
	 .ts = TS,
	 .input_frames = FRAMES},
	{.what = "tick: muted clears every mix",
	 .kind = TICK,
	 .audio_mixers = 0x01u,
	 .volume = 1.0f,
	 .muted = true,
	 .ts = TS,
	 .input_frames = FRAMES},
	{.what = "tick: on no mix", .kind = TICK, .volume = 0.5f, .ts = TS, .input_frames = FRAMES},
	/* a submix source */
	{.what = "submix: no timestamp is pending",
	 .kind = SUBMIX,
	 .audio_mixers = ALL_MIXES,
	 .volume = 1.0f,
	 .ts = 0,
	 .input_frames = FRAMES,
	 .pending = true},
	{.what = "submix: short input is pending",
	 .kind = SUBMIX,
	 .audio_mixers = ALL_MIXES,
	 .volume = 1.0f,
	 .ts = TS,
	 .input_frames = FRAMES - 1,
	 .pending = true},
	{.what = "submix: mix 1 copies, no volume",
	 .kind = SUBMIX,
	 .audio_mixers = ALL_MIXES,
	 .volume = 0.5f,
	 .ts = TS,
	 .input_frames = FRAMES},
	{.what = "submix: off mix 0 clears mix 1",
	 .kind = SUBMIX,
	 .audio_mixers = 0x02u,
	 .volume = 1.0f,
	 .ts = TS,
	 .input_frames = FRAMES},
	{.what = "submix: on no mix keeps mix 0",
	 .kind = SUBMIX,
	 .volume = 1.0f,
	 .muted = true,
	 .ts = TS,
	 .input_frames = 2 * FRAMES},
	{.what = "submix: a successful callback outputs its block",
	 .kind = SUBMIX,
	 .audio_mixers = ALL_MIXES,
	 .volume = 1.0f,
	 .success = true,
	 .ts = TS,
	 .input_frames = 0},
};

#define NUM_CASES (sizeof(cases) / sizeof(cases[0]))

static bool on(uint32_t mask, size_t mix)
{
	return (mask & (1u << mix)) != 0;
}

/* What a custom render's callback writes. */
static float base(size_t mix, size_t ch)
{
	return (float)(1 + 2 * mix + ch);
}

/* The queued input, and what an audio_mix callback outputs. */
static float ramp(size_t ch, size_t frame)
{
	return (float)(100 + 10000 * ch + frame);
}

static float block(size_t ch, size_t frame)
{
	return (float)(-50 - 1000 * (int)ch - (int)frame);
}

/* What a custom render's callback finds in a mix: cleared when in both
 * masks. */
static float custom_entry(const struct rcase *c, size_t mix, size_t ch)
{
	if (ch < CHANNELS && on(c->audio_mixers & TICK_MIXERS, mix))
		return 0.0f;
	return SENTINEL;
}

static float custom_after(const struct rcase *c, size_t mix, size_t ch)
{
	if (ch >= CHANNELS)
		return c->success && c->ts && c->muted ? 0.0f : SENTINEL;
	float v = base(mix, ch);
	if (!c->success || !c->ts)
		return v;
	if (on(TICK_MIXERS, mix) && !on(c->audio_mixers, mix))
		v = 0.0f;
	if (c->muted || c->volume == 0.0f)
		return 0.0f;
	if (c->volume != 1.0f && on(c->audio_mixers & TICK_MIXERS, mix))
		v *= c->volume;
	return v;
}

static float tick_after(const struct rcase *c, size_t mix, size_t ch, size_t frame)
{
	if (c->pending)
		return SENTINEL;
	if (ch >= CHANNELS)
		return c->muted && c->kind == TICK ? 0.0f : SENTINEL;

	if (c->kind == SUBMIX) {
		if (mix == 0)
			return ramp(ch, frame);
		if (mix == 1)
			return on(c->audio_mixers, 0) ? ramp(ch, frame) : 0.0f;
		return SENTINEL;
	}

	bool both = on(c->audio_mixers & TICK_MIXERS, mix);
	float v = both ? ramp(ch, frame) : 0.0f;
	if (c->muted || c->volume == 0.0f)
		return 0.0f;
	if (c->volume != 1.0f && both)
		v *= c->volume;
	return v;
}

/* ------------------------------------------------------------------------ */
/* the tick */

enum state { IDLE, ARMED, PRIMED, RENDERED, DONE };

struct snapshot {
	/* the callback */
	bool called;
	bool buffers_ok;
	uint32_t mixers;
	size_t channels;
	size_t sample_rate;
	float entry[MAX_AUDIO_MIXES][SEEN];
	float mix_entry[SEEN];
	/* the capture */
	size_t captures;
	uint32_t capture_frames;
	float captured[CHANNELS][FRAMES];
	/* after */
	float buf[MAX_AUDIO_MIXES][SEEN][FRAMES];
	bool pending;
	uint64_t audio_ts;
	size_t input_size;
};

static struct {
	pthread_mutex_t mutex;
	enum state state;
	const struct rcase *c;
	struct snapshot snap;
} run;

static obs_source_t *children[3];
static obs_source_t *parent;

/* The case armed for `kind` once primed, else NULL; marks it rendered. */
static const struct rcase *take_case(enum kind kind)
{
	const struct rcase *c = NULL;
	pthread_mutex_lock(&run.mutex);
	if (run.state == PRIMED && run.c->kind == kind) {
		c = run.c;
		run.state = RENDERED;
	}
	pthread_mutex_unlock(&run.mutex);
	return c;
}

static const char *child_name(void *unused)
{
	(void)unused;
	return "audio render entry child";
}

static void *child_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void child_destroy(void *data)
{
	(void)data;
}

static bool custom_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
			  size_t channels, size_t sample_rate)
{
	obs_source_t *source = data;
	const struct rcase *c = take_case(CUSTOM);
	if (!c)
		return false;

	struct snapshot *snap = &run.snap;
	snap->called = true;
	snap->mixers = mixers;
	snap->channels = channels;
	snap->sample_rate = sample_rate;
	snap->buffers_ok = true;
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < channels; ch++) {
			if (audio->output[mix].data[ch] != source->audio_output_buf[mix][ch])
				snap->buffers_ok = false;
		}
		for (size_t ch = 0; ch < SEEN; ch++)
			snap->entry[mix][ch] = source->audio_output_buf[mix][ch][FRAMES - 1];
	}

	source->volume = c->volume;
	source->muted = c->muted;
	source->audio_mixers = c->audio_mixers;
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < channels && ch < CHANNELS; ch++) {
			float *out = audio->output[mix].data[ch];
			for (size_t i = 0; i < FRAMES; i++)
				out[i] = base(mix, ch);
		}
	}
	*ts_out = c->ts;
	return c->success;
}

/* The fields and the input the tick reads. */
static void set_up_tick(obs_source_t *source, const struct rcase *c)
{
	source->volume = c->volume;
	source->muted = c->muted;
	source->audio_mixers = c->audio_mixers;

	pthread_mutex_lock(&source->audio_buf_mutex);
	source->audio_ts = c->ts;
	for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++) {
		struct deque *dq = &source->audio_input_buf[ch];
		if (dq->size)
			deque_pop_front(dq, NULL, dq->size);
		if (ch >= CHANNELS)
			continue;
		for (size_t i = 0; i < c->input_frames; i++) {
			float v = ramp(ch, i);
			deque_push_back(dq, &v, sizeof(v));
		}
	}
	pthread_mutex_unlock(&source->audio_buf_mutex);
}

static bool mix_callback(enum kind kind, void *data, uint64_t *ts_out, struct audio_output_data *audio, size_t channels,
			 size_t sample_rate)
{
	obs_source_t *source = data;
	const struct rcase *c = take_case(kind);
	if (!c)
		return false;

	struct snapshot *snap = &run.snap;
	snap->called = true;
	snap->channels = channels;
	snap->sample_rate = sample_rate;
	snap->buffers_ok = true;
	for (size_t ch = 0; ch < channels; ch++) {
		if (audio->data[ch] != source->audio_mix_buf[ch])
			snap->buffers_ok = false;
	}
	for (size_t ch = 0; ch < SEEN; ch++)
		snap->mix_entry[ch] = source->audio_mix_buf[ch][FRAMES - 1];

	set_up_tick(source, c);
	if (c->success) {
		for (size_t ch = 0; ch < channels && ch < CHANNELS; ch++) {
			for (size_t i = 0; i < FRAMES; i++)
				audio->data[ch][i] = block(ch, i);
		}
	}
	*ts_out = c->ts;
	return c->success;
}

static bool tick_mix(void *data, uint64_t *ts_out, struct audio_output_data *audio, size_t channels, size_t sample_rate)
{
	return mix_callback(TICK, data, ts_out, audio, channels, sample_rate);
}

static bool submix_mix(void *data, uint64_t *ts_out, struct audio_output_data *audio, size_t channels,
		       size_t sample_rate)
{
	return mix_callback(SUBMIX, data, ts_out, audio, channels, sample_rate);
}

static void capture(void *param, obs_source_t *source, const struct audio_data *audio_data, bool muted)
{
	(void)param;
	(void)source;
	(void)muted;
	pthread_mutex_lock(&run.mutex);
	if (run.state == RENDERED && run.c->kind == SUBMIX) {
		struct snapshot *snap = &run.snap;
		if (snap->captures++ == 0) {
			snap->capture_frames = audio_data->frames;
			for (size_t ch = 0; ch < CHANNELS; ch++) {
				if (audio_data->data[ch] && audio_data->frames >= FRAMES)
					memcpy(snap->captured[ch], audio_data->data[ch], sizeof(snap->captured[ch]));
			}
		}
	}
	pthread_mutex_unlock(&run.mutex);
}

static struct obs_source_info custom_info = {
	.id = CUSTOM_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_COMPOSITE,
	.get_name = child_name,
	.create = child_create,
	.destroy = child_destroy,
	.audio_render = custom_render,
};

static struct obs_source_info tick_info = {
	.id = TICK_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = child_name,
	.create = child_create,
	.destroy = child_destroy,
	.audio_mix = tick_mix,
};

static struct obs_source_info submix_info = {
	.id = SUBMIX_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO | OBS_SOURCE_SUBMIX,
	.get_name = child_name,
	.create = child_create,
	.destroy = child_destroy,
	.audio_mix = submix_mix,
};

/* On the mix thread, in the parent's callback: the sentinel in every
 * buffer of the case's child, its mixers, and audio_pending the other way
 * round from what the case expects. */
static void prime(obs_source_t *source, const struct rcase *c)
{
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++) {
			for (size_t i = 0; i < FRAMES; i++)
				source->audio_output_buf[mix][ch][i] = SENTINEL;
		}
	}
	if (source->audio_mix_buf[0]) {
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++) {
			for (size_t i = 0; i < FRAMES; i++)
				source->audio_mix_buf[ch][i] = SENTINEL;
		}
	}
	source->audio_mixers = c->audio_mixers;
	pthread_mutex_lock(&source->audio_buf_mutex);
	source->audio_pending = !c->pending;
	pthread_mutex_unlock(&source->audio_buf_mutex);
}

static void take_snapshot(obs_source_t *source, struct snapshot *snap)
{
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < SEEN; ch++)
			memcpy(snap->buf[mix][ch], source->audio_output_buf[mix][ch], sizeof(snap->buf[mix][ch]));
	}
	pthread_mutex_lock(&source->audio_buf_mutex);
	snap->pending = source->audio_pending;
	snap->audio_ts = source->audio_ts;
	snap->input_size = source->audio_input_buf[0].size;
	pthread_mutex_unlock(&source->audio_buf_mutex);
}

static const char *parent_name(void *unused)
{
	(void)unused;
	return "audio render entry parent";
}

static void parent_enum(void *data, obs_source_enum_proc_t enum_callback, void *param)
{
	for (size_t i = 0; i < 3; i++) {
		if (children[i])
			enum_callback(data, children[i], param);
	}
}

static bool parent_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
			  size_t channels, size_t sample_rate)
{
	(void)data;
	(void)ts_out;
	(void)audio;
	(void)mixers;
	(void)channels;
	(void)sample_rate;

	pthread_mutex_lock(&run.mutex);
	if (run.state == ARMED) {
		prime(children[run.c->kind], run.c);
		run.state = PRIMED;
	} else if (run.state == RENDERED) {
		take_snapshot(children[run.c->kind], &run.snap);
		run.state = DONE;
	}
	pthread_mutex_unlock(&run.mutex);
	return false;
}

static struct obs_source_info parent_info = {
	.id = PARENT_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_COMPOSITE,
	.get_name = parent_name,
	.create = child_create,
	.destroy = child_destroy,
	.enum_active_sources = parent_enum,
	.audio_render = parent_render,
};

static void raw_audio(void *param, size_t mix_idx, struct audio_data *data)
{
	(void)param;
	(void)mix_idx;
	(void)data;
}

/* ------------------------------------------------------------------------ */

static bool check(bool ok, const struct rcase *c, const char *what)
{
	if (!ok)
		fprintf(stderr, "%s: %s\n", c->what, what);
	return ok;
}

static bool check_buffers(const struct rcase *c, const struct snapshot *snap)
{
	size_t bad = 0;
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < SEEN; ch++) {
			for (size_t i = 0; i < FRAMES; i++) {
				float want = c->kind == CUSTOM ? custom_after(c, mix, ch) : tick_after(c, mix, ch, i);
				float got = snap->buf[mix][ch][i];
				if (got != want && bad++ < 4)
					fprintf(stderr, "%s: mix %zu channel %zu frame %zu is %g, expected %g\n",
						c->what, mix, ch, i, (double)got, (double)want);
			}
		}
	}
	if (bad > 4)
		fprintf(stderr, "%s: %zu samples differ\n", c->what, bad);
	return bad == 0;
}

static bool check_case(const struct rcase *c, const struct snapshot *snap)
{
	bool ok = true;

	ok &= check(snap->called, c, "the callback did not run");
	ok &= check(snap->buffers_ok, c, "the callback got other buffers");
	ok &= check(snap->channels == CHANNELS && snap->sample_rate == RATE, c, "channels or sample rate");

	if (c->kind == CUSTOM) {
		ok &= check(snap->mixers == TICK_MIXERS, c, "the callback's mixers");
		for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
			for (size_t ch = 0; ch < SEEN; ch++) {
				if (snap->entry[mix][ch] != custom_entry(c, mix, ch)) {
					fprintf(stderr, "%s: mix %zu channel %zu at the callback is %g, expected %g\n",
						c->what, mix, ch, (double)snap->entry[mix][ch],
						(double)custom_entry(c, mix, ch));
					ok = false;
				}
			}
		}
		ok &= check(snap->pending == !c->success, c, "audio_pending");
		ok &= check(snap->audio_ts == (c->success ? c->ts : 0), c, "audio_ts");
		ok &= check_buffers(c, snap);
		return ok;
	}

	/* the mix buffer is cleared for the tick's channels before audio_mix */
	for (size_t ch = 0; ch < SEEN; ch++) {
		float want = ch < CHANNELS ? 0.0f : SENTINEL;
		if (snap->mix_entry[ch] != want) {
			fprintf(stderr, "%s: mix buffer channel %zu at the callback is %g, expected %g\n", c->what, ch,
				(double)snap->mix_entry[ch], (double)want);
			ok = false;
		}
	}

	if (c->success) {
		/* the block goes to obs_source_output_audio() */
		ok &= check(snap->captures == 1, c, "the block was not output once");
		ok &= check(snap->capture_frames == FRAMES, c, "the output's frames");
		for (size_t ch = 0; ch < CHANNELS; ch++) {
			for (size_t i = 0; i < FRAMES; i++) {
				if (snap->captured[ch][i] != block(ch, i)) {
					fprintf(stderr, "%s: output channel %zu frame %zu is %g, expected %g\n",
						c->what, ch, i, (double)snap->captured[ch][i], (double)block(ch, i));
					ok = false;
					break;
				}
			}
		}
		return ok;
	}

	ok &= check(snap->captures == 0, c, "a failed audio_mix output audio");
	ok &= check(snap->pending == c->pending, c, "audio_pending");
	ok &= check(snap->audio_ts == c->ts, c, "audio_ts");
	/* the tick peeks; it does not take the input */
	ok &= check(snap->input_size == c->input_frames * sizeof(float), c, "the input left");
	ok &= check_buffers(c, snap);
	return ok;
}

static void run_case(void **state)
{
	const struct rcase *c = *state;
	if (!obs_up)
		skip();

	pthread_mutex_lock(&run.mutex);
	memset(&run.snap, 0, sizeof(run.snap));
	run.c = c;
	run.state = ARMED;
	pthread_mutex_unlock(&run.mutex);

	bool done = false;
	for (int waited = 0; waited < WAIT_MS && !done; waited += 5) {
		os_sleep_ms(5);
		pthread_mutex_lock(&run.mutex);
		done = run.state == DONE;
		pthread_mutex_unlock(&run.mutex);
	}

	pthread_mutex_lock(&run.mutex);
	run.state = IDLE;
	run.c = NULL;
	struct snapshot *snap = &run.snap;
	pthread_mutex_unlock(&run.mutex);

	if (!done) {
		fprintf(stderr, "%s: the mix thread did not render the case in %d ms\n", c->what, WAIT_MS);
		fail();
	}
	/* the mix thread no longer writes the snapshot */
	if (!check_case(c, snap))
		fail();
}

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	pthread_mutex_init(&run.mutex, NULL);

	const char *display = getenv("DISPLAY");
	if (!display || !*display) {
		fprintf(stderr, "skipped: no display\n");
		return 0;
	}
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed\n");
		return 0;
	}
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = W,
		.base_height = H,
		.output_width = W,
		.output_height = H,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed\n");
		obs_shutdown();
		return 0;
	}
	struct obs_audio_info oai = {.samples_per_sec = RATE, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "skipped: obs_reset_audio failed\n");
		obs_shutdown();
		return 0;
	}

	obs_register_source(&custom_info);
	obs_register_source(&tick_info);
	obs_register_source(&submix_info);
	obs_register_source(&parent_info);
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		if (TICK_MIXERS & (1u << mix))
			obs_add_raw_audio_callback(mix, NULL, raw_audio, NULL);
	}

	children[CUSTOM] = obs_source_create_private(CUSTOM_ID, "audio render entry custom", NULL);
	children[TICK] = obs_source_create_private(TICK_ID, "audio render entry tick", NULL);
	children[SUBMIX] = obs_source_create_private(SUBMIX_ID, "audio render entry submix", NULL);
	for (size_t i = 0; i < 3; i++)
		assert_non_null(children[i]);
	obs_source_add_audio_capture_callback(children[SUBMIX], capture, NULL);
	parent = obs_source_create_private(PARENT_ID, "audio render entry parent", NULL);
	assert_non_null(parent);
	obs_set_output_source(0, parent);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_set_output_source(0, NULL);
		/* the mix thread is done with them */
		os_sleep_ms(100);
		obs_source_remove_audio_capture_callback(children[SUBMIX], capture, NULL);
		obs_source_release(parent);
		parent = NULL;
		for (size_t i = 0; i < 3; i++) {
			obs_source_release(children[i]);
			children[i] = NULL;
		}
		for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
			if (TICK_MIXERS & (1u << mix))
				obs_remove_raw_audio_callback(mix, raw_audio, NULL);
		}
		obs_shutdown();
		obs_up = false;
	}
	pthread_mutex_destroy(&run.mutex);
	return 0;
}

int main(void)
{
	struct CMUnitTest tests[NUM_CASES];
	for (size_t i = 0; i < NUM_CASES; i++) {
		struct CMUnitTest t = cmocka_unit_test_prestate(run_case, &cases[i]);
		t.name = cases[i].what;
		tests[i] = t;
	}
	return cmocka_run_group_tests_name("test_source_audio_render_entry", tests, group_setup, group_teardown);
}
