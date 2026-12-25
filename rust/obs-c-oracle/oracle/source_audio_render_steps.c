/* Tier 3: the unchanged extracted obs_source_audio_render()
 * (libobs/obs-source-audio-render-steps.c.h: with custom_audio_render(),
 * audio_submix() and process_audio_source_tick()), renamed oracle_*,
 * against the Rust export, over the real source layout. The plan's
 * decisions it calls are the oracle's original C (source_audio_render.c).
 *
 * The production adapters the Rust export calls
 * (libobs/obs-source-audio-render-steps-fields.c.h) are compiled here under
 * their real names, the one definition of each in the test binaries. Both
 * they and the original go through the same recorders: audio_buf_mutex's
 * lock and unlock, every memset and memcpy, deque_peek_front(),
 * obs_source_apply_audio_volume() and obs_source_output_audio() log one
 * event each, and the plugin callbacks the source carries log theirs and
 * write a known pattern. With the clobber bits set, the recorders also
 * rewrite audio_mixers and audio_ts as they go, so a field read in another
 * place than the C's shows. The log is per thread. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"
#include "source_audio_buffers.h"

#define RS_EVENTS 128

enum rs_kind {
	RS_LOCK = 1,
	RS_UNLOCK,
	RS_OTHER_MUTEX,
	RS_MEMSET,
	RS_MEMCPY,
	RS_PEEK,
	RS_RENDER,
	RS_RENDER_BUFS,
	RS_MIX,
	RS_MIX_BUFS,
	RS_OUTPUT,
	RS_OUTPUT_BUFS,
	RS_VOLUME,
};

struct oracle_rs_event {
	uint32_t kind;
	uint64_t x[4];
};

struct oracle_rs_log {
	uint32_t events;
	struct oracle_rs_event event[RS_EVENTS];
};

/* What the callbacks return and how the recorders clobber: bit 0 the
 * callbacks set audio_mixers and audio_ts, bit 1 each memset and memcpy
 * rotates audio_mixers, bit 2 each lock flips audio_ts, bit 3 audio_mix
 * moves plane 0 to plane 1's buffer. */
struct oracle_rs_script {
	bool render_ok;
	uint64_t render_ts;
	bool mix_ok;
	uint64_t mix_ts;
	uint32_t clobber;
	uint32_t clob_mixers;
	uint64_t clob_ts;
};

static THREAD_LOCAL struct obs_source *rs_watched;
static THREAD_LOCAL struct oracle_rs_log rs_log;
static THREAD_LOCAL struct oracle_rs_script rs_script;
static THREAD_LOCAL uint32_t rs_calls;

#define RS_OUT_SAMPLES (AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS * MAX_AUDIO_MIXES)
#define RS_MIX_SAMPLES (AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS)

static void rs_record(uint32_t kind, uint64_t a, uint64_t b, uint64_t c, uint64_t d)
{
	if (rs_log.events >= RS_EVENTS)
		return;
	struct oracle_rs_event *e = &rs_log.event[rs_log.events++];
	e->kind = kind;
	e->x[0] = a;
	e->x[1] = b;
	e->x[2] = c;
	e->x[3] = d;
}

/* Where a pointer points: 1 the output buffers, 2 the mix buffer, each with
 * the float offset; 0 NULL; 3 anything else. */
static uint64_t rs_where(const void *p)
{
	if (!p)
		return 0;
	const char *c = p;
	if (rs_watched && rs_watched->audio_output_buf[0][0]) {
		const char *base = (const char *)rs_watched->audio_output_buf[0][0];
		if (c >= base && c < base + sizeof(float) * RS_OUT_SAMPLES)
			return (1ULL << 32) | (uint64_t)(c - base);
	}
	if (rs_watched && rs_watched->audio_mix_buf[0]) {
		const char *base = (const char *)rs_watched->audio_mix_buf[0];
		if (c >= base && c < base + sizeof(float) * RS_MIX_SAMPLES)
			return (2ULL << 32) | (uint64_t)(c - base);
	}
	return 3ULL << 32;
}

static uint64_t rs_hash(uint64_t h, uint64_t v)
{
	return (h ^ v) * 1099511628211ULL;
}

static void rs_rotate_mixers(void)
{
	if (rs_watched && (rs_script.clobber & 2)) {
		uint32_t m = rs_watched->audio_mixers;
		rs_watched->audio_mixers = ((m << 1) | (m >> 5)) & 0x3f;
		rs_watched->audio_mixers ^= 0x40;
	}
}

static int rs_mutex_lock(pthread_mutex_t *mutex)
{
	int ret = pthread_mutex_lock(mutex);
	bool mine = rs_watched && mutex == &rs_watched->audio_buf_mutex;
	rs_record(mine ? RS_LOCK : RS_OTHER_MUTEX, rs_watched ? rs_watched->audio_ts : 0, 0, 0, 0);
	if (mine && (rs_script.clobber & 4))
		rs_watched->audio_ts ^= rs_script.clob_ts;
	return ret;
}

static int rs_mutex_unlock(pthread_mutex_t *mutex)
{
	bool mine = rs_watched && mutex == &rs_watched->audio_buf_mutex;
	rs_record(mine ? RS_UNLOCK : RS_OTHER_MUTEX, rs_watched ? rs_watched->audio_pending : 0,
		  rs_watched ? rs_watched->audio_ts : 0, 0, 0);
	return pthread_mutex_unlock(mutex);
}

static void *rs_memset(void *dst, int value, size_t n)
{
	rs_record(RS_MEMSET, rs_where(dst), (uint64_t)value, n, 0);
	void *ret = memset(dst, value, n);
	rs_rotate_mixers();
	return ret;
}

static void *rs_memcpy(void *dst, const void *src, size_t n)
{
	rs_record(RS_MEMCPY, rs_where(dst), rs_where(src), n, 0);
	void *ret = memcpy(dst, src, n);
	rs_rotate_mixers();
	return ret;
}

static void rs_peek(struct deque *dq, void *data, size_t size)
{
	uint64_t channel = rs_watched ? (uint64_t)(dq - &rs_watched->audio_input_buf[0]) : 99;
	rs_record(RS_PEEK, channel, rs_where(data), size, dq->size);
	deque_peek_front(dq, data, size);
}

/* obs_source_apply_audio_volume(): the call, and a mark in mix 0, unless
 * clobber has 16: the caller runs the real step next. */
static void rs_apply_volume(obs_source_t *source, uint32_t mixers, size_t channels, size_t sample_rate)
{
	rs_record(RS_VOLUME, mixers, channels, sample_rate, source->audio_ts);
	if (source->audio_output_buf[0][0] && !(rs_script.clobber & 16))
		source->audio_output_buf[0][0][1] += 1000.0f;
}

/* obs_source_output_audio(): every field of the block, and its planes. */
static void rs_output_audio(obs_source_t *source, const struct obs_source_audio *audio)
{
	(void)source;
	rs_record(RS_OUTPUT, audio->frames | ((uint64_t)audio->format << 32), (uint64_t)audio->speakers,
		  audio->samples_per_sec, audio->timestamp);
	uint64_t h = 14695981039346656037ULL;
	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		h = rs_hash(h, rs_where(audio->data[i]));
	rs_record(RS_OUTPUT_BUFS, h, 0, 0, 0);
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#pragma push_macro("memset")
#pragma push_macro("memcpy")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef memset
#undef memcpy
#define pthread_mutex_lock rs_mutex_lock
#define pthread_mutex_unlock rs_mutex_unlock
#define memset rs_memset
#define memcpy rs_memcpy
#define deque_peek_front rs_peek
#define obs_source_apply_audio_volume rs_apply_volume
#define obs_source_output_audio rs_output_audio

#define obs_source_audio_render oracle_obs_source_audio_render
#define obs_source_audio_render_route oracle_obs_source_audio_render_route
#define obs_source_audio_render_custom_clear_before oracle_obs_source_audio_render_custom_clear_before
#define obs_source_audio_render_custom_ts oracle_obs_source_audio_render_custom_ts
#define obs_source_audio_render_custom_pending oracle_obs_source_audio_render_custom_pending
#define obs_source_audio_render_custom_unmixed oracle_obs_source_audio_render_custom_unmixed
#define obs_source_audio_render_custom_in_tick oracle_obs_source_audio_render_custom_in_tick
#define obs_source_audio_render_custom_clear_after oracle_obs_source_audio_render_custom_clear_after
#define obs_source_audio_render_tick_unset oracle_obs_source_audio_render_tick_unset
#define obs_source_audio_render_tick_short oracle_obs_source_audio_render_tick_short
#define obs_source_audio_render_tick_stop oracle_obs_source_audio_render_tick_stop
#define obs_source_audio_render_tick_copy oracle_obs_source_audio_render_tick_copy
#define obs_source_audio_render_tick_volume oracle_obs_source_audio_render_tick_volume
#define obs_source_audio_render_tick_clear_main oracle_obs_source_audio_render_tick_clear_main

void oracle_obs_source_audio_render(obs_source_t *source, uint32_t mixers, size_t channels, size_t sample_rate,
				    size_t size);
/* The route as its enum's underlying int: the rename above also renames the
 * enum's tag. */
unsigned oracle_obs_source_audio_render_route(bool has_buffer, bool custom, bool has_data);
bool oracle_obs_source_audio_render_custom_clear_before(uint32_t audio_mixers, uint32_t mixers, size_t mix);
uint64_t oracle_obs_source_audio_render_custom_ts(bool success, uint64_t ts);
bool oracle_obs_source_audio_render_custom_pending(bool success);
bool oracle_obs_source_audio_render_custom_unmixed(uint64_t audio_ts, uint32_t mixers);
bool oracle_obs_source_audio_render_custom_in_tick(uint32_t mixers, size_t mix);
bool oracle_obs_source_audio_render_custom_clear_after(uint32_t audio_mixers, size_t mix);
bool oracle_obs_source_audio_render_tick_unset(uint64_t audio_ts);
bool oracle_obs_source_audio_render_tick_short(size_t input_size, size_t size);
bool oracle_obs_source_audio_render_tick_stop(bool submix, size_t mix);
bool oracle_obs_source_audio_render_tick_copy(bool submix, uint32_t audio_mixers, uint32_t mixers, size_t mix);
bool oracle_obs_source_audio_render_tick_volume(bool submix);
bool oracle_obs_source_audio_render_tick_clear_main(uint32_t audio_mixers, uint32_t mixers);

#include "source-audio-render-steps.inc"

#undef obs_source_audio_render_tick_clear_main
#undef obs_source_audio_render_tick_volume
#undef obs_source_audio_render_tick_copy
#undef obs_source_audio_render_tick_stop
#undef obs_source_audio_render_tick_short
#undef obs_source_audio_render_tick_unset
#undef obs_source_audio_render_custom_clear_after
#undef obs_source_audio_render_custom_in_tick
#undef obs_source_audio_render_custom_unmixed
#undef obs_source_audio_render_custom_pending
#undef obs_source_audio_render_custom_ts
#undef obs_source_audio_render_custom_clear_before
#undef obs_source_audio_render_route
#undef obs_source_audio_render

#include "source-audio-render-steps-fields.inc"

#undef obs_source_output_audio
#undef obs_source_apply_audio_volume
#undef deque_peek_front
#undef memcpy
#undef memset
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("memcpy")
#pragma pop_macro("memset")
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* ------------------------------------------------------------------------ */
/* the callbacks */

static float rs_pattern(uint32_t call, size_t mix, size_t ch, size_t i)
{
	return (float)(call * 100000 + mix * 10000 + ch * 1000 + (i % 1000)) + 0.25f;
}

static void rs_clobber_fields(obs_source_t *source)
{
	if (rs_script.clobber & 1) {
		source->audio_mixers = rs_script.clob_mixers;
		source->audio_ts = rs_script.clob_ts;
	}
}

static bool rs_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
		      size_t channels, size_t sample_rate)
{
	obs_source_t *source = rs_watched;
	uint32_t call = ++rs_calls;
	rs_record(RS_RENDER, mixers, channels, sample_rate, (uint64_t)(uintptr_t)data);
	uint64_t h = 14695981039346656037ULL;
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < channels && ch < MAX_AUDIO_CHANNELS; ch++) {
			h = rs_hash(h, rs_where(audio->output[mix].data[ch]));
			float *out = audio->output[mix].data[ch];
			for (size_t i = 0; i < AUDIO_OUTPUT_FRAMES; i += 7)
				out[i] = rs_pattern(call, mix, ch, i);
		}
	}
	rs_record(RS_RENDER_BUFS, h, 0, 0, 0);
	if (source)
		rs_clobber_fields(source);
	*ts_out = rs_script.render_ts;
	return rs_script.render_ok;
}

static bool rs_mix(void *data, uint64_t *ts_out, struct audio_output_data *audio, size_t channels, size_t sample_rate)
{
	obs_source_t *source = rs_watched;
	uint32_t call = ++rs_calls;
	rs_record(RS_MIX, channels, sample_rate, (uint64_t)(uintptr_t)data, 0);
	uint64_t h = 14695981039346656037ULL;
	for (size_t ch = 0; ch < channels && ch < MAX_AUDIO_CHANNELS; ch++) {
		h = rs_hash(h, rs_where(audio->data[ch]));
		for (size_t i = 0; i < AUDIO_OUTPUT_FRAMES; i += 5)
			audio->data[ch][i] = rs_pattern(call, 9, ch, i);
	}
	rs_record(RS_MIX_BUFS, h, 0, 0, 0);
	if ((rs_script.clobber & 8) && channels > 1)
		audio->data[0] = audio->data[1];
	if (source)
		rs_clobber_fields(source);
	*ts_out = rs_script.mix_ts;
	return rs_script.mix_ok;
}

/* ------------------------------------------------------------------------ */
/* the fixtures */

/* The source's fields; the input is `input_bytes` of a pattern in every
 * channel, after `input_skip` bytes pushed and taken (so the deque can
 * wrap). Mirrored by the parity test. */
struct oracle_rs_fields {
	uint64_t audio_ts;
	uint32_t audio_mixers;
	uint32_t output_flags;
	size_t input_bytes;
	size_t input_skip;
	bool has_output;
	bool has_mix_buf;
	bool audio_render;
	bool audio_mix;
	bool has_data;
	bool audio_pending;
};

/* A zeroed source of the real layout, set to `f`, with its buffers (as
 * allocate_audio_output_buffer() and allocate_audio_mix_buffer() lay them
 * out) filled from `seed`. */
struct obs_source *oracle_rs_source_new(const struct oracle_rs_fields *f, uint32_t seed);
struct obs_source *oracle_rs_source_new(const struct oracle_rs_fields *f, uint32_t seed)
{
	struct obs_source *source = bzalloc(sizeof(struct obs_source));
	uint32_t x = seed * 2654435761u + 1;

	if (f->has_output) {
		float *ptr = bmalloc(sizeof(float) * RS_OUT_SAMPLES);
		for (size_t i = 0; i < RS_OUT_SAMPLES; i++) {
			x = x * 1664525u + 1013904223u;
			ptr[i] = (float)(x >> 16) - 32768.0f;
		}
		for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
			size_t mix_pos = mix * AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS;
			for (size_t i = 0; i < MAX_AUDIO_CHANNELS; i++)
				source->audio_output_buf[mix][i] = ptr + mix_pos + AUDIO_OUTPUT_FRAMES * i;
		}
	}
	if (f->has_mix_buf) {
		float *ptr = bmalloc(sizeof(float) * RS_MIX_SAMPLES);
		for (size_t i = 0; i < RS_MIX_SAMPLES; i++) {
			x = x * 1664525u + 1013904223u;
			ptr[i] = (float)(x >> 16) + 0.5f;
		}
		for (size_t i = 0; i < MAX_AUDIO_CHANNELS; i++)
			source->audio_mix_buf[i] = ptr + AUDIO_OUTPUT_FRAMES * i;
	}
	for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++) {
		uint8_t byte = 0;
		for (size_t i = 0; i < f->input_skip; i++)
			deque_push_back(&source->audio_input_buf[ch], &byte, 1);
		deque_pop_front(&source->audio_input_buf[ch], NULL, f->input_skip);
		for (size_t i = 0; i < f->input_bytes; i++) {
			byte = (uint8_t)(seed + 31 * ch + 7 * i);
			deque_push_back(&source->audio_input_buf[ch], &byte, 1);
		}
	}

	source->audio_ts = f->audio_ts;
	source->audio_mixers = f->audio_mixers;
	source->audio_pending = f->audio_pending;
	source->info.output_flags = f->output_flags;
	source->info.audio_render = f->audio_render ? rs_render : NULL;
	source->info.audio_mix = f->audio_mix ? rs_mix : NULL;
	source->context.data = f->has_data ? (void *)(uintptr_t)0x5a5a0 : NULL;
	pthread_mutex_init(&source->audio_buf_mutex, NULL);
	pthread_mutex_init(&source->audio_actions_mutex, NULL);
	return source;
}

void oracle_rs_source_free(struct obs_source *source);
void oracle_rs_source_free(struct obs_source *source)
{
	if (rs_watched == source)
		rs_watched = NULL;
	for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++)
		deque_free(&source->audio_input_buf[ch]);
	pthread_mutex_destroy(&source->audio_buf_mutex);
	pthread_mutex_destroy(&source->audio_actions_mutex);
	da_free(source->audio_actions);
	bfree(source->audio_output_buf[0][0]);
	bfree(source->audio_mix_buf[0]);
	bfree(source);
}

size_t oracle_rs_out_samples(void);
size_t oracle_rs_out_samples(void)
{
	return RS_OUT_SAMPLES;
}

size_t oracle_rs_mix_samples(void);
size_t oracle_rs_mix_samples(void)
{
	return RS_MIX_SAMPLES;
}

/* The fields back, and the buffers when the source has them. */
void oracle_rs_get(const struct obs_source *source, struct oracle_rs_fields *f, float *out, float *mix);
void oracle_rs_get(const struct obs_source *source, struct oracle_rs_fields *f, float *out, float *mix)
{
	f->audio_ts = source->audio_ts;
	f->audio_mixers = source->audio_mixers;
	f->audio_pending = source->audio_pending;
	f->input_bytes = source->audio_input_buf[0].size;
	if (source->audio_output_buf[0][0])
		memcpy(out, source->audio_output_buf[0][0], sizeof(float) * RS_OUT_SAMPLES);
	if (source->audio_mix_buf[0])
		memcpy(mix, source->audio_mix_buf[0], sizeof(float) * RS_MIX_SAMPLES);
}

/* Whether the two sources are byte for byte the same outside their own
 * allocations: the buffer pointers, the deques and the mutexes are taken from
 * `a`, and the deques' positions and queued bytes must match. */
bool oracle_rs_same(const struct obs_source *a, const struct obs_source *b);
bool oracle_rs_same(const struct obs_source *a, const struct obs_source *b)
{
	for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++) {
		const struct deque *x = &a->audio_input_buf[ch];
		const struct deque *y = &b->audio_input_buf[ch];
		if (x->size != y->size || x->start_pos != y->start_pos || x->end_pos != y->end_pos ||
		    x->capacity != y->capacity)
			return false;
		if (!x->size)
			continue;
		/* the bytes queued, not the unwritten rest of the allocation */
		uint8_t *bx = bmalloc(x->size);
		uint8_t *by = bmalloc(y->size);
		struct deque cx = *x;
		struct deque cy = *y;
		deque_peek_front(&cx, bx, x->size);
		deque_peek_front(&cy, by, y->size);
		bool same = memcmp(bx, by, x->size) == 0;
		bfree(bx);
		bfree(by);
		if (!same)
			return false;
	}
	struct obs_source *x = bmemdup(a, sizeof(*a));
	struct obs_source *y = bmemdup(b, sizeof(*b));
	memcpy(y->audio_output_buf, x->audio_output_buf, sizeof(x->audio_output_buf));
	memcpy(y->audio_mix_buf, x->audio_mix_buf, sizeof(x->audio_mix_buf));
	memcpy(y->audio_input_buf, x->audio_input_buf, sizeof(x->audio_input_buf));
	memcpy(&y->audio_buf_mutex, &x->audio_buf_mutex, sizeof(x->audio_buf_mutex));
	memcpy(&y->audio_actions_mutex, &x->audio_actions_mutex, sizeof(x->audio_actions_mutex));
	bool same = memcmp(x, y, sizeof(*x)) == 0;
	bfree(x);
	bfree(y);
	return same;
}

/* What a tick with the real volume step reads besides the fields (#3194):
 * the mixers, the volume and the mute of an enabled source. */
void oracle_rs_set_volume(struct obs_source *source, uint32_t audio_mixers, float volume, bool muted);
void oracle_rs_set_volume(struct obs_source *source, uint32_t audio_mixers, float volume, bool muted)
{
	source->enabled = true;
	source->audio_mixers = audio_mixers;
	source->volume = volume;
	source->muted = muted;
}

/* Queues a volume change due at audio_ts. */
void oracle_rs_queue_volume(struct obs_source *source, float volume);
void oracle_rs_queue_volume(struct obs_source *source, float volume)
{
	struct audio_action action = {.timestamp = source->audio_ts, .type = AUDIO_ACTION_VOL, .vol = volume};
	da_push_back(source->audio_actions, &action);
}

/* Nothing is known to be zero: the next full clear covers everything, as the
 * original's memset does. */
void oracle_rs_forget_zero(struct obs_source *source);
void oracle_rs_forget_zero(struct obs_source *source)
{
	obs_source_audio_zero_forget(source);
}

/* Whether the source's entry says that a plugin has its buffers. */
bool oracle_rs_shared(const struct obs_source *source);
bool oracle_rs_shared(const struct obs_source *source)
{
	return os_atomic_load_bool(obs_source_audio_shared_entry(source));
}

/* The output buffers' samples, to write to. */
float *oracle_rs_out(struct obs_source *source);
float *oracle_rs_out(struct obs_source *source)
{
	return source->audio_output_buf[0][0];
}

/* Watch `source` on this thread with `script`, and clear the log. */
static const struct oracle_audio_buffers_hooks rs_audio_hooks = {
	.lock = rs_mutex_lock,
	.unlock = rs_mutex_unlock,
};

void oracle_rs_watch(struct obs_source *source, const struct oracle_rs_script *script);
void oracle_rs_watch(struct obs_source *source, const struct oracle_rs_script *script)
{
	oracle_audio_buffers_set_hooks(source ? &rs_audio_hooks : NULL);
	rs_watched = source;
	if (script)
		rs_script = *script;
	else
		memset(&rs_script, 0, sizeof(rs_script));
	rs_calls = 0;
	memset(&rs_log, 0, sizeof(rs_log));
}

/* This thread's log since the last watch; clears it. */
void oracle_rs_log(struct oracle_rs_log *out);
void oracle_rs_log(struct oracle_rs_log *out)
{
	*out = rs_log;
	memset(&rs_log, 0, sizeof(rs_log));
}

/* The original, as the C reference runs it. */
void oracle_rs_render(struct obs_source *source, uint32_t mixers, size_t channels, size_t sample_rate, size_t size);
void oracle_rs_render(struct obs_source *source, uint32_t mixers, size_t channels, size_t sample_rate, size_t size)
{
	oracle_obs_source_audio_render(source, mixers, channels, sample_rate, size);
}
