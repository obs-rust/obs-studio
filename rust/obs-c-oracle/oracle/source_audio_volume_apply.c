/* Tier 3: the unchanged extracted obs_source_apply_audio_volume()
 * (libobs/obs-source-audio-volume-apply.c.h: apply_audio_volume() and
 * apply_audio_actions() with their helpers), renamed oracle_*, against the
 * Rust export, over the real source layout. Every libobs function it calls
 * is the oracle's original C too: get_source_volume() (source_muted_volume.c),
 * the volume decisions (source_volume.c), the placement steps
 * (source_audio_place.c) and the multiply kernels (source_volume_mul.c).
 *
 * The production adapters the Rust export calls
 * (libobs/obs-source-audio-volume-apply-fields.c.h) are compiled here under
 * their real names, the one definition of each in the test binaries. Both
 * they and the original lock audio_actions_mutex through a recording
 * pthread_mutex_lock() and pthread_mutex_unlock(), which log each lock and
 * unlock of the watched source's mutex with the queue's length. The log is
 * per thread. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define AVAP_EVENTS 64

/* What the mutex saw: kind 1 a lock, 2 an unlock, 3 either on another
 * mutex; queue the watched source's queue length at that moment. */
struct oracle_avap_log {
	uint32_t events;
	uint32_t kind[AVAP_EVENTS];
	uint64_t queue[AVAP_EVENTS];
};

static THREAD_LOCAL struct obs_source *avap_watched;
static THREAD_LOCAL struct oracle_avap_log avap_log;

static void avap_record(pthread_mutex_t *mutex, uint32_t kind)
{
	if (avap_log.events >= AVAP_EVENTS)
		return;
	bool mine = avap_watched && mutex == &avap_watched->audio_actions_mutex;
	avap_log.kind[avap_log.events] = mine ? kind : 3;
	avap_log.queue[avap_log.events] = avap_watched ? avap_watched->audio_actions.num : 0;
	avap_log.events++;
}

static int avap_mutex_lock(pthread_mutex_t *mutex)
{
	int ret = pthread_mutex_lock(mutex);
	avap_record(mutex, 1);
	return ret;
}

static int avap_mutex_unlock(pthread_mutex_t *mutex)
{
	avap_record(mutex, 2);
	return pthread_mutex_unlock(mutex);
}

/* winpthreads defines these as macros. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock avap_mutex_lock
#define pthread_mutex_unlock avap_mutex_unlock

#define obs_source_apply_audio_volume oracle_obs_source_apply_audio_volume
#define get_source_volume oracle_get_source_volume
#define obs_source_volume_action_due oracle_obs_source_volume_action_due
#define obs_source_volume_step oracle_obs_source_volume_step
#define obs_source_volume_mixes oracle_obs_source_volume_mixes
#define obs_source_volume_mul_block oracle_obs_source_volume_mul_block
#define obs_source_volume_mul_data oracle_obs_source_volume_mul_data
#define obs_source_audio_place_older oracle_obs_source_audio_place_older
#define obs_source_audio_place_action_frame oracle_obs_source_audio_place_action_frame
#define obs_source_audio_place_action_stops oracle_obs_source_audio_place_action_stops
#define obs_source_audio_place_fill_end oracle_obs_source_audio_place_fill_end
#define obs_source_audio_place_mix_on oracle_obs_source_audio_place_mix_on

void oracle_obs_source_apply_audio_volume(obs_source_t *source, uint32_t mixers, size_t channels, size_t sample_rate);
float oracle_get_source_volume(obs_source_t *source, uint64_t os_time);
bool oracle_obs_source_volume_action_due(uint64_t action_ts, uint64_t audio_ts, uint64_t duration);
enum obs_source_volume_op oracle_obs_source_volume_step(float vol, uint32_t mixers);
bool oracle_obs_source_volume_mixes(uint32_t audio_mixers, uint32_t mixers, size_t mix);
void oracle_obs_source_volume_mul_block(float *out, size_t count, float vol);
void oracle_obs_source_volume_mul_data(float *out, const float *vol_data, size_t count);
bool oracle_obs_source_audio_place_older(uint64_t timestamp, uint64_t audio_ts);
size_t oracle_obs_source_audio_place_action_frame(uint64_t timestamp, uint64_t audio_ts, size_t sample_rate);
bool oracle_obs_source_audio_place_action_stops(size_t frame);
size_t oracle_obs_source_audio_place_fill_end(size_t frame_num, size_t new_frame_num);
bool oracle_obs_source_audio_place_mix_on(uint32_t audio_mixers, size_t mix);

#include "source-audio-volume-apply.inc"

#undef obs_source_audio_place_mix_on
#undef obs_source_audio_place_fill_end
#undef obs_source_audio_place_action_stops
#undef obs_source_audio_place_action_frame
#undef obs_source_audio_place_older
#undef obs_source_volume_mul_data
#undef obs_source_volume_mul_block
#undef obs_source_volume_mixes
#undef obs_source_volume_step
#undef obs_source_volume_action_due
#undef get_source_volume
#undef obs_source_apply_audio_volume

#include "source-audio-volume-apply-fields.inc"

#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* The fields the step reads and writes; index 0 is push-to-mute, 1
 * push-to-talk. Mirrored by the parity test. */
struct oracle_avap_fields {
	uint64_t audio_ts;
	uint64_t delay[2];
	uint64_t stop[2];
	uint32_t audio_mixers;
	float volume;
	bool enabled;
	bool muted;
	bool key_enabled[2];
	bool pressed[2];
	/* a custom audio_render callback: the full clear path (#3194) */
	bool custom;
};

/* A non-NULL callback: the apply step only checks whether one exists. */
static bool avap_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
			      size_t channels, size_t sample_rate)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(ts_out);
	UNUSED_PARAMETER(audio);
	UNUSED_PARAMETER(mixers);
	UNUSED_PARAMETER(channels);
	UNUSED_PARAMETER(sample_rate);
	return false;
}

/* One queued action: `vol` for AUDIO_ACTION_VOL and any unknown type, `set`
 * for the other three. */
struct oracle_avap_action {
	uint64_t timestamp;
	int type;
	float vol;
	bool set;
};

#define AVAP_SAMPLES (AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS * MAX_AUDIO_MIXES)

/* A zeroed source of the real layout with its output buffers (as
 * allocate_audio_output_buffer() lays them out) and its actions mutex. */
struct obs_source *oracle_avap_source_new(void);
struct obs_source *oracle_avap_source_new(void)
{
	struct obs_source *source = bzalloc(sizeof(struct obs_source));
	float *ptr = bzalloc(sizeof(float) * AVAP_SAMPLES);
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		size_t mix_pos = mix * AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS;
		for (size_t i = 0; i < MAX_AUDIO_CHANNELS; i++)
			source->audio_output_buf[mix][i] = ptr + mix_pos + AUDIO_OUTPUT_FRAMES * i;
	}
	pthread_mutex_init(&source->audio_actions_mutex, NULL);
	return source;
}

void oracle_avap_source_free(struct obs_source *source);
void oracle_avap_source_free(struct obs_source *source)
{
	if (avap_watched == source)
		avap_watched = NULL;
	da_free(source->audio_actions);
	pthread_mutex_destroy(&source->audio_actions_mutex);
	bfree(source->audio_output_buf[0][0]);
	bfree(source);
}

size_t oracle_avap_samples(void);
size_t oracle_avap_samples(void)
{
	return AVAP_SAMPLES;
}

/* Sets the fields, the queue and every sample of the output buffers. */
void oracle_avap_set(struct obs_source *source, const struct oracle_avap_fields *f,
		     const struct oracle_avap_action *actions, size_t num_actions, const float *samples);
void oracle_avap_set(struct obs_source *source, const struct oracle_avap_fields *f,
		     const struct oracle_avap_action *actions, size_t num_actions, const float *samples)
{
	source->audio_ts = f->audio_ts;
	source->push_to_mute_delay = f->delay[0];
	source->push_to_talk_delay = f->delay[1];
	source->push_to_mute_stop_time = f->stop[0];
	source->push_to_talk_stop_time = f->stop[1];
	source->audio_mixers = f->audio_mixers;
	source->volume = f->volume;
	source->enabled = f->enabled;
	source->muted = f->muted;
	source->push_to_mute_enabled = f->key_enabled[0];
	source->push_to_talk_enabled = f->key_enabled[1];
	source->push_to_mute_pressed = f->pressed[0];
	source->push_to_talk_pressed = f->pressed[1];
	source->info.audio_render = f->custom ? avap_audio_render : NULL;

	da_resize(source->audio_actions, 0);
	for (size_t i = 0; i < num_actions; i++) {
		struct audio_action action;
		memset(&action, 0, sizeof(action));
		action.timestamp = actions[i].timestamp;
		action.type = (enum audio_action_type)actions[i].type;
		switch (action.type) {
		case AUDIO_ACTION_MUTE:
		case AUDIO_ACTION_PTT:
		case AUDIO_ACTION_PTM:
			action.set = actions[i].set;
			break;
		case AUDIO_ACTION_VOL:
		default:
			action.vol = actions[i].vol;
			break;
		}
		da_push_back(source->audio_actions, &action);
	}

	memcpy(source->audio_output_buf[0][0], samples, sizeof(float) * AVAP_SAMPLES);
}

/* Reads the fields, up to `cap` queued actions (returns the count) and
 * every sample back. */
size_t oracle_avap_get(const struct obs_source *source, struct oracle_avap_fields *f,
		       struct oracle_avap_action *actions, size_t cap, float *samples);
size_t oracle_avap_get(const struct obs_source *source, struct oracle_avap_fields *f,
		       struct oracle_avap_action *actions, size_t cap, float *samples)
{
	f->audio_ts = source->audio_ts;
	f->delay[0] = source->push_to_mute_delay;
	f->delay[1] = source->push_to_talk_delay;
	f->stop[0] = source->push_to_mute_stop_time;
	f->stop[1] = source->push_to_talk_stop_time;
	f->audio_mixers = source->audio_mixers;
	f->volume = source->volume;
	f->enabled = source->enabled;
	f->muted = source->muted;
	f->key_enabled[0] = source->push_to_mute_enabled;
	f->key_enabled[1] = source->push_to_talk_enabled;
	f->pressed[0] = source->push_to_mute_pressed;
	f->pressed[1] = source->push_to_talk_pressed;
	f->custom = source->info.audio_render != NULL;

	for (size_t i = 0; i < source->audio_actions.num && i < cap; i++) {
		const struct audio_action *action = &source->audio_actions.array[i];
		actions[i].timestamp = action->timestamp;
		actions[i].type = (int)action->type;
		actions[i].vol = 0.0f;
		actions[i].set = false;
		switch (action->type) {
		case AUDIO_ACTION_MUTE:
		case AUDIO_ACTION_PTT:
		case AUDIO_ACTION_PTM:
			actions[i].set = action->set;
			break;
		case AUDIO_ACTION_VOL:
		default:
			actions[i].vol = action->vol;
			break;
		}
	}

	memcpy(samples, source->audio_output_buf[0][0], sizeof(float) * AVAP_SAMPLES);
	return source->audio_actions.num;
}

/* Whether the two sources are byte for byte the same outside their own
 * allocations: the buffer pointers, the queue's array and capacity and the
 * mutex are taken from `a`. */
bool oracle_avap_same(const struct obs_source *a, const struct obs_source *b);
bool oracle_avap_same(const struct obs_source *a, const struct obs_source *b)
{
	struct obs_source *x = bmemdup(a, sizeof(*a));
	struct obs_source *y = bmemdup(b, sizeof(*b));
	memcpy(y->audio_output_buf, x->audio_output_buf, sizeof(x->audio_output_buf));
	y->audio_actions.array = x->audio_actions.array;
	y->audio_actions.capacity = x->audio_actions.capacity;
	memcpy(&y->audio_actions_mutex, &x->audio_actions_mutex, sizeof(x->audio_actions_mutex));
	bool same = memcmp(x, y, sizeof(*x)) == 0;
	bfree(x);
	bfree(y);
	return same;
}

/* Watch `source`'s mutex on this thread and clear the log. */
void oracle_avap_watch(struct obs_source *source);
void oracle_avap_watch(struct obs_source *source)
{
	avap_watched = source;
	memset(&avap_log, 0, sizeof(avap_log));
}

/* This thread's log since the last watch; clears it. */
void oracle_avap_log(struct oracle_avap_log *out);
void oracle_avap_log(struct oracle_avap_log *out)
{
	*out = avap_log;
	memset(&avap_log, 0, sizeof(avap_log));
}

/* The original, as the C reference runs it. */
void oracle_avap_apply(struct obs_source *source, uint32_t mixers, size_t channels, size_t sample_rate);
void oracle_avap_apply(struct obs_source *source, uint32_t mixers, size_t channels, size_t sample_rate)
{
	oracle_obs_source_apply_audio_volume(source, mixers, channels, sample_rate);
}
