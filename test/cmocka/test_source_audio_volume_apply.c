/* Characterize obs_source_apply_audio_volume() (#5915), the last step of a
 * source's audio render on the audio mix thread (apply_audio_volume() and
 * apply_audio_actions() before), through the real libobs (hybrid and the C
 * reference).
 *
 * It looks at the first queued audio action. When one is due in this tick
 * (its timestamp before audio_ts plus the tick's length), every action up
 * to the end of the tick is taken off the queue in order and applied to
 * the source's volume, mute, push-to-talk or push-to-mute flag; the tick
 * gets a volume per frame, the volume before each action up to its frame
 * (an action older than the tick counts from frame 0), and each of the
 * source's mixes is multiplied by it. Otherwise the volume is the source's
 * at audio_ts: exactly 1 leaves the buffers, 0 (muted, or a push key that
 * mutes) clears every mix, and anything else multiplies the mixes that are
 * both the source's and the tick's.
 *
 * The test sees one tick at a time. A composite child source with a custom
 * audio render callback is the only child of a composite parent on output
 * channel 0, so the mix thread renders the child, then the parent, in the
 * same tick. When a case is armed, the child's callback (on the mix thread,
 * before libobs applies the volume) sets the source's fields and its queue,
 * writes a known value to every frame of every mix and returns a fixed
 * audio_ts; the parent's callback then copies the child's buffers, fields
 * and queue. Neither returns audio otherwise, so nothing else changes the
 * child. The tick's mixers are the mixes with raw audio callbacks: 0, 2 and
 * 4. libobs clears a tick mix the source is not on after the callback, so
 * those start at 0, and leaves the mixes outside the tick as written.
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

#define CHILD_ID "test_source_audio_volume_apply_child"
#define PARENT_ID "test_source_audio_volume_apply_parent"

#define W 64
#define H 64
#define RATE 48000
#define CHANNELS 2
#define FRAMES AUDIO_OUTPUT_FRAMES
#define MSEC 1000000ULL
/* the child's audio timestamp in every case */
#define AUDIO_TS (10000ULL * MSEC)
/* a frame of the tick that is a multiple of 48 (a whole ms at RATE) */
#define AT_FRAME(f) (AUDIO_TS + (uint64_t)(f) * MSEC / 48)
/* conv_frames_to_time(RATE, FRAMES): the tick's length, rounded down */
#define TICK_NS 21333333ULL
#define TICK_MIXERS ((1u << 0) | (1u << 2) | (1u << 4))
#define ALL_MIXES 0x3fu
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

/* What libobs does with the buffers: nothing, clear every mix, multiply by
 * one volume, or apply the queued actions. */
enum path { SKIP, CLEAR, MULTIPLY, ACTIONS };

struct action_spec {
	enum audio_action_type type;
	float vol;
	bool set;
	uint64_t ts;
};

/* the volume from frame `start` on */
struct seg {
	size_t start;
	float vol;
};

struct vcase {
	const char *what;
	/* before */
	float volume;
	bool muted;
	bool ptm_enabled;
	bool ptm_pressed;
	bool ptt_enabled;
	bool ptt_pressed;
	uint32_t audio_mixers;
	size_t num_actions;
	struct action_spec actions[4];
	/* what happens */
	enum path path;
	float vol;
	size_t num_segs;
	struct seg segs[5];
	/* after */
	float volume_after;
	bool muted_after;
	bool ptm_after;
	bool ptt_after;
	uint64_t ptm_stop_after;
	uint64_t ptt_stop_after;
	/* the last `remaining` actions stay queued */
	size_t remaining;
};

#define VOL(t, v) {AUDIO_ACTION_VOL, (v), false, (t)}
#define MUTE(t, s) {AUDIO_ACTION_MUTE, 0.0f, (s), (t)}
#define PTT(t, s) {AUDIO_ACTION_PTT, 0.0f, (s), (t)}
#define PTM(t, s) {AUDIO_ACTION_PTM, 0.0f, (s), (t)}

static struct vcase cases[] = {
	/* no action due: the source's volume */
	{.what = "volume 1 skips", .volume = 1.0f, .audio_mixers = ALL_MIXES, .path = SKIP, .volume_after = 1.0f},
	{.what = "volume next to 1 snaps and skips",
	 .volume = 1.00005f,
	 .audio_mixers = ALL_MIXES,
	 .path = SKIP,
	 .volume_after = 1.00005f},
	{.what = "volume 0.5 multiplies the tick's mixes",
	 .volume = 0.5f,
	 .audio_mixers = ALL_MIXES,
	 .path = MULTIPLY,
	 .vol = 0.5f,
	 .volume_after = 0.5f},
	{.what = "volume 0.5 on mixes 0 and 1",
	 .volume = 0.5f,
	 .audio_mixers = 0x03u,
	 .path = MULTIPLY,
	 .vol = 0.5f,
	 .volume_after = 0.5f},
	{.what = "volume 2 on mixes 2 and 5",
	 .volume = 2.0f,
	 .audio_mixers = 0x24u,
	 .path = MULTIPLY,
	 .vol = 2.0f,
	 .volume_after = 2.0f},
	{.what = "volume 0.5 on no mix",
	 .volume = 0.5f,
	 .audio_mixers = 0,
	 .path = MULTIPLY,
	 .vol = 0.5f,
	 .volume_after = 0.5f},
	{.what = "muted clears every mix",
	 .volume = 0.5f,
	 .muted = true,
	 .audio_mixers = ALL_MIXES,
	 .path = CLEAR,
	 .volume_after = 0.5f,
	 .muted_after = true},
	{.what = "volume 0 clears every mix", .volume = 0.0f, .audio_mixers = 0x01u, .path = CLEAR},
	{.what = "push-to-talk released clears",
	 .volume = 1.0f,
	 .ptt_enabled = true,
	 .audio_mixers = ALL_MIXES,
	 .path = CLEAR,
	 .volume_after = 1.0f},
	{.what = "push-to-mute pressed clears",
	 .volume = 1.0f,
	 .ptm_enabled = true,
	 .ptm_pressed = true,
	 .audio_mixers = ALL_MIXES,
	 .path = CLEAR,
	 .volume_after = 1.0f,
	 .ptm_after = true,
	 .ptm_stop_after = AUDIO_TS},
	/* only the first action is checked, against the tick's end */
	{.what = "volume action at the tick's end is not due",
	 .volume = 1.0f,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 1,
	 .actions = {VOL(AUDIO_TS + TICK_NS, 0.5f)},
	 .path = SKIP,
	 .volume_after = 1.0f,
	 .remaining = 1},
	{.what = "volume action not due, volume 0.5 multiplies",
	 .volume = 0.5f,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 2,
	 .actions = {VOL(AUDIO_TS + 30 * MSEC, 0.25f), VOL(AUDIO_TS, 2.0f)},
	 .path = MULTIPLY,
	 .vol = 0.5f,
	 .volume_after = 0.5f,
	 .remaining = 2},
	{.what = "mute action not due, muted clears",
	 .volume = 1.0f,
	 .muted = true,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 1,
	 .actions = {MUTE(AUDIO_TS + 40 * MSEC, false)},
	 .path = CLEAR,
	 .volume_after = 1.0f,
	 .muted_after = true,
	 .remaining = 1},
	/* due: the actions of the tick, on the source's mixes */
	{.what = "volume action at frame 480",
	 .volume = 1.0f,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 1,
	 .actions = {VOL(AT_FRAME(480), 0.5f)},
	 .path = ACTIONS,
	 .num_segs = 2,
	 .segs = {{0, 1.0f}, {480, 0.5f}},
	 .volume_after = 0.5f},
	{.what = "volume action older than the tick",
	 .volume = 1.0f,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 1,
	 .actions = {VOL(AUDIO_TS - 5 * MSEC, 0.25f)},
	 .path = ACTIONS,
	 .num_segs = 1,
	 .segs = {{0, 0.25f}},
	 .volume_after = 0.25f},
	{.what = "mute action at frame 96",
	 .volume = 1.0f,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 1,
	 .actions = {MUTE(AT_FRAME(96), true)},
	 .path = ACTIONS,
	 .num_segs = 2,
	 .segs = {{0, 1.0f}, {96, 0.0f}},
	 .volume_after = 1.0f,
	 .muted_after = true},
	{.what = "unmute action at frame 480",
	 .volume = 0.5f,
	 .muted = true,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 1,
	 .actions = {MUTE(AT_FRAME(480), false)},
	 .path = ACTIONS,
	 .num_segs = 2,
	 .segs = {{0, 0.0f}, {480, 0.5f}},
	 .volume_after = 0.5f},
	{.what = "push-to-talk press at frame 240",
	 .volume = 1.0f,
	 .ptt_enabled = true,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 1,
	 .actions = {PTT(AT_FRAME(240), true)},
	 .path = ACTIONS,
	 .num_segs = 2,
	 .segs = {{0, 0.0f}, {240, 1.0f}},
	 .volume_after = 1.0f,
	 .ptt_after = true,
	 .ptt_stop_after = AT_FRAME(240)},
	{.what = "push-to-talk release at frame 96",
	 .volume = 1.0f,
	 .ptt_enabled = true,
	 .ptt_pressed = true,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 1,
	 .actions = {PTT(AT_FRAME(96), false)},
	 .path = ACTIONS,
	 .num_segs = 2,
	 .segs = {{0, 1.0f}, {96, 0.0f}},
	 .volume_after = 1.0f,
	 .ptt_stop_after = AUDIO_TS},
	{.what = "push-to-mute press at frame 480",
	 .volume = 0.5f,
	 .ptm_enabled = true,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 1,
	 .actions = {PTM(AT_FRAME(480), true)},
	 .path = ACTIONS,
	 .num_segs = 2,
	 .segs = {{0, 0.5f}, {480, 0.0f}},
	 .volume_after = 0.5f,
	 .ptm_after = true,
	 .ptm_stop_after = AT_FRAME(480)},
	{.what = "push-to-mute flag with the key off",
	 .volume = 0.5f,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 1,
	 .actions = {PTM(AT_FRAME(480), true)},
	 .path = ACTIONS,
	 .num_segs = 1,
	 .segs = {{0, 0.5f}},
	 .volume_after = 0.5f,
	 .ptm_after = true},
	{.what = "two actions in the tick, one after it",
	 .volume = 1.0f,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 3,
	 .actions = {VOL(AT_FRAME(96), 0.5f), VOL(AT_FRAME(960), 0.25f), VOL(AUDIO_TS + 30 * MSEC, 2.0f)},
	 .path = ACTIONS,
	 .num_segs = 3,
	 .segs = {{0, 1.0f}, {96, 0.5f}, {960, 0.25f}},
	 .volume_after = 0.25f,
	 .remaining = 1},
	{.what = "an action on the tick's last frame",
	 .volume = 1.0f,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 2,
	 .actions = {VOL(AUDIO_TS, 0.5f), VOL(AUDIO_TS + TICK_NS, 0.25f)},
	 .path = ACTIONS,
	 .num_segs = 2,
	 .segs = {{0, 0.5f}, {1023, 0.25f}},
	 .volume_after = 0.25f},
	{.what = "an older action after a later one",
	 .volume = 1.0f,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 2,
	 .actions = {VOL(AT_FRAME(480), 0.5f), VOL(AUDIO_TS - MSEC, 0.25f)},
	 .path = ACTIONS,
	 .num_segs = 2,
	 .segs = {{0, 1.0f}, {480, 0.25f}},
	 .volume_after = 0.25f},
	{.what = "mute, volume and unmute in one tick",
	 .volume = 1.0f,
	 .audio_mixers = ALL_MIXES,
	 .num_actions = 3,
	 .actions = {MUTE(AT_FRAME(96), true), VOL(AT_FRAME(480), 0.5f), MUTE(AT_FRAME(960), false)},
	 .path = ACTIONS,
	 .num_segs = 3,
	 .segs = {{0, 1.0f}, {96, 0.0f}, {960, 0.5f}},
	 .volume_after = 0.5f},
	{.what = "actions multiply the source's mixes, not the tick's",
	 .volume = 1.0f,
	 .audio_mixers = 0x12u,
	 .num_actions = 1,
	 .actions = {VOL(AT_FRAME(480), 0.5f)},
	 .path = ACTIONS,
	 .num_segs = 2,
	 .segs = {{0, 1.0f}, {480, 0.5f}},
	 .volume_after = 0.5f},
	{.what = "actions on a source on no mix",
	 .volume = 1.0f,
	 .audio_mixers = 0,
	 .num_actions = 1,
	 .actions = {VOL(AT_FRAME(480), 0.5f)},
	 .path = ACTIONS,
	 .num_segs = 2,
	 .segs = {{0, 1.0f}, {480, 0.5f}},
	 .volume_after = 0.5f},
};

#define NUM_CASES (sizeof(cases) / sizeof(cases[0]))

/* The value the child writes to every frame of a mix's channel. */
static float base(size_t mix, size_t ch)
{
	return (float)(1 + 2 * mix + ch);
}

/* A mix's channel after the callback: libobs clears a tick mix the source
 * is not on. */
static float before_volume(uint32_t audio_mixers, size_t mix, size_t ch)
{
	uint32_t bit = 1u << mix;
	if ((TICK_MIXERS & bit) && !(audio_mixers & bit))
		return 0.0f;
	return base(mix, ch);
}

static float curve(const struct vcase *c, size_t frame)
{
	float vol = c->segs[0].vol;
	for (size_t i = 0; i < c->num_segs; i++) {
		if (c->segs[i].start <= frame)
			vol = c->segs[i].vol;
	}
	return vol;
}

static float expected(const struct vcase *c, size_t mix, size_t ch, size_t frame)
{
	uint32_t bit = 1u << mix;
	float before = before_volume(c->audio_mixers, mix, ch);

	switch (c->path) {
	case SKIP:
		return before;
	case CLEAR:
		return 0.0f;
	case MULTIPLY:
		return (c->audio_mixers & TICK_MIXERS & bit) ? before * c->vol : before;
	case ACTIONS:
	default:
		return (c->audio_mixers & bit) ? before * curve(c, frame) : before;
	}
}

/* ------------------------------------------------------------------------ */
/* the tick */

enum state { IDLE, ARMED, RENDERED, DONE };

struct snapshot {
	float buf[MAX_AUDIO_MIXES][CHANNELS][FRAMES];
	float volume;
	bool muted;
	bool ptm_pressed;
	bool ptt_pressed;
	uint64_t ptm_stop;
	uint64_t ptt_stop;
	size_t num_actions;
	uint64_t action_ts[8];
	uint32_t mixers;
	size_t channels;
	size_t sample_rate;
};

static struct {
	pthread_mutex_t mutex;
	enum state state;
	const struct vcase *c;
	struct snapshot snap;
} run;

static obs_source_t *child;
static obs_source_t *parent;

/* On the mix thread, in the child's callback: the case's fields and queue. */
static void set_up(obs_source_t *source, const struct vcase *c)
{
	source->volume = c->volume;
	source->muted = c->muted;
	source->push_to_mute_enabled = c->ptm_enabled;
	source->push_to_mute_pressed = c->ptm_pressed;
	source->push_to_talk_enabled = c->ptt_enabled;
	source->push_to_talk_pressed = c->ptt_pressed;
	source->push_to_mute_delay = 0;
	source->push_to_talk_delay = 0;
	source->push_to_mute_stop_time = 0;
	source->push_to_talk_stop_time = 0;
	source->audio_mixers = c->audio_mixers;

	pthread_mutex_lock(&source->audio_actions_mutex);
	da_resize(source->audio_actions, 0);
	for (size_t i = 0; i < c->num_actions; i++) {
		struct audio_action action = {.timestamp = c->actions[i].ts, .type = c->actions[i].type};
		if (action.type == AUDIO_ACTION_VOL)
			action.vol = c->actions[i].vol;
		else
			action.set = c->actions[i].set;
		da_push_back(source->audio_actions, &action);
	}
	pthread_mutex_unlock(&source->audio_actions_mutex);
}

static const char *child_name(void *unused)
{
	(void)unused;
	return "audio volume apply child";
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

static bool child_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
			 size_t channels, size_t sample_rate)
{
	obs_source_t *source = data;

	pthread_mutex_lock(&run.mutex);
	const struct vcase *c = run.state == ARMED ? run.c : NULL;
	if (c) {
		run.state = RENDERED;
		run.snap.mixers = mixers;
		run.snap.channels = channels;
		run.snap.sample_rate = sample_rate;
	}
	pthread_mutex_unlock(&run.mutex);

	if (!c)
		return false;

	set_up(source, c);
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < channels && ch < CHANNELS; ch++) {
			float *out = audio->output[mix].data[ch];
			for (size_t i = 0; i < FRAMES; i++)
				out[i] = base(mix, ch);
		}
	}
	*ts_out = AUDIO_TS;
	return true;
}

static struct obs_source_info child_info = {
	.id = CHILD_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_COMPOSITE,
	.get_name = child_name,
	.create = child_create,
	.destroy = child_destroy,
	.audio_render = child_render,
};

/* On the mix thread, after the child in the same tick. */
static void take_snapshot(obs_source_t *source, struct snapshot *snap)
{
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < CHANNELS; ch++)
			memcpy(snap->buf[mix][ch], source->audio_output_buf[mix][ch], sizeof(snap->buf[mix][ch]));
	}
	snap->volume = source->volume;
	snap->muted = source->muted;
	snap->ptm_pressed = source->push_to_mute_pressed;
	snap->ptt_pressed = source->push_to_talk_pressed;
	snap->ptm_stop = source->push_to_mute_stop_time;
	snap->ptt_stop = source->push_to_talk_stop_time;

	pthread_mutex_lock(&source->audio_actions_mutex);
	snap->num_actions = source->audio_actions.num;
	for (size_t i = 0; i < source->audio_actions.num && i < 8; i++)
		snap->action_ts[i] = source->audio_actions.array[i].timestamp;
	pthread_mutex_unlock(&source->audio_actions_mutex);
}

static const char *parent_name(void *unused)
{
	(void)unused;
	return "audio volume apply parent";
}

static void *parent_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void parent_destroy(void *data)
{
	(void)data;
}

static void parent_enum(void *data, obs_source_enum_proc_t enum_callback, void *param)
{
	if (child)
		enum_callback(data, child, param);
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
	if (run.state == RENDERED) {
		take_snapshot(child, &run.snap);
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
	.create = parent_create,
	.destroy = parent_destroy,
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

static bool check_case(const struct vcase *c, const struct snapshot *snap)
{
	bool ok = true;
	size_t bad = 0;

	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < CHANNELS; ch++) {
			for (size_t i = 0; i < FRAMES; i++) {
				float want = expected(c, mix, ch, i);
				float got = snap->buf[mix][ch][i];
				if (got != want) {
					if (bad++ < 4)
						fprintf(stderr,
							"%s: mix %zu channel %zu frame %zu is %g, expected %g\n",
							c->what, mix, ch, i, (double)got, (double)want);
					ok = false;
				}
			}
		}
	}
	if (bad > 4)
		fprintf(stderr, "%s: %zu samples differ\n", c->what, bad);

	if (snap->volume != c->volume_after) {
		fprintf(stderr, "%s: volume %g, expected %g\n", c->what, (double)snap->volume, (double)c->volume_after);
		ok = false;
	}
	if (snap->muted != c->muted_after || snap->ptm_pressed != c->ptm_after || snap->ptt_pressed != c->ptt_after) {
		fprintf(stderr, "%s: muted %d push-to-mute %d push-to-talk %d, expected %d %d %d\n", c->what,
			snap->muted, snap->ptm_pressed, snap->ptt_pressed, c->muted_after, c->ptm_after, c->ptt_after);
		ok = false;
	}
	if (snap->ptm_stop != c->ptm_stop_after || snap->ptt_stop != c->ptt_stop_after) {
		fprintf(stderr, "%s: stop times %llu %llu, expected %llu %llu\n", c->what,
			(unsigned long long)snap->ptm_stop, (unsigned long long)snap->ptt_stop,
			(unsigned long long)c->ptm_stop_after, (unsigned long long)c->ptt_stop_after);
		ok = false;
	}
	if (snap->num_actions != c->remaining) {
		fprintf(stderr, "%s: %zu actions left, expected %zu\n", c->what, snap->num_actions, c->remaining);
		ok = false;
	} else {
		for (size_t i = 0; i < c->remaining; i++) {
			uint64_t want = c->actions[c->num_actions - c->remaining + i].ts;
			if (snap->action_ts[i] != want) {
				fprintf(stderr, "%s: action %zu left at %llu, expected %llu\n", c->what, i,
					(unsigned long long)snap->action_ts[i], (unsigned long long)want);
				ok = false;
			}
		}
	}
	return ok;
}

static void run_case(void **state)
{
	const struct vcase *c = *state;
	if (!obs_up)
		skip();

	pthread_mutex_lock(&run.mutex);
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
	assert_int_equal(snap->mixers, TICK_MIXERS);
	assert_int_equal(snap->channels, CHANNELS);
	assert_int_equal(snap->sample_rate, RATE);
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

	obs_register_source(&child_info);
	obs_register_source(&parent_info);
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		if (TICK_MIXERS & (1u << mix))
			obs_add_raw_audio_callback(mix, NULL, raw_audio, NULL);
	}

	child = obs_source_create_private(CHILD_ID, "audio volume apply child", NULL);
	assert_non_null(child);
	parent = obs_source_create_private(PARENT_ID, "audio volume apply parent", NULL);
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
		obs_source_release(parent);
		obs_source_release(child);
		parent = NULL;
		child = NULL;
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
	return cmocka_run_group_tests_name("test_source_audio_volume_apply", tests, group_setup, group_teardown);
}
