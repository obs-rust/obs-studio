/* Tier 3 (#7077): the unchanged maybe_set_up_gpu_rescale() of
 * libobs/obs-encoder-gpu-rescale-setup.c.h, renamed oracle_*, against the
 * Rust export obs_encoder_set_up_gpu_rescale().
 *
 * Both run on the same real-layout encoder and fixture core: no media or
 * media on one of four videos (the canvas, a scaled one, one in another
 * format and one scaled in another format), a request for a size, a format,
 * both or neither with a disabled, bilinear or bicubic scale type, zero to
 * three core mixes (each on one of the videos, on the encoder's view or
 * another, with a bilinear or bicubic scale type, encoder-only or not), a
 * failing mix creation, and another encoder's mix of any kind added while
 * the new mix is created (the race of test_encoder_rescale_mix_race). The
 * export reaches it through the production adapter
 * (libobs/obs-encoder-gpu-rescale-setup-fields.c.h, compiled here under its
 * own names, the one definition of each step in the oracle library). The
 * GPU rescale decisions are the oracle's C originals. Every other call that
 * leaves the unit is a recording stand-in shared by both sides: the mixes
 * mutex's lock and unlock, get_mix_for_video() (which searches the list, as
 * the real one does), obs_encoder_set_video() (which sets the media),
 * obs_create_video_mix() (with the video info it is given) and
 * obs_free_video_mix(). After the call the log gets the media, the original
 * video, the lock state and every mix left with its references, view and
 * encoder-only flag. Planted mutants of the original run through the same
 * probe. Nothing is really created or freed: the stand-ins only record, and
 * the probe frees its own allocations. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define GS_TLS __declspec(thread)
#else
#define GS_TLS _Thread_local
#endif

#define GS_LOG_MAX 48
#define GS_MIXES_MAX 3
/* The script's mixes, the racer's and the new one. */
#define GS_ALL_MIXES (GS_MIXES_MAX + 2)
#define GS_VIDEOS 5

enum gs_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_GET_MIX,
	OP_SET_VIDEO,
	OP_CREATE_MIX,
	OP_CREATE_MIX_SIZE,
	OP_FREE_MIX,
	OP_STATE,
	OP_STATE_MIX,
};

/* The call as the Rust test passes it. media: 0 none, else 1 + the video.
 * request: bit 0 a scaled size, bit 1 another format. scale: 0 disabled, 1
 * bilinear, 2 bicubic. A mix kind: bits 0-1 its video, bit 2 another view,
 * bit 3 bicubic instead of bilinear, bit 4 encoder-only. racer: 0 none, else
 * 1 + the kind of the mix another encoder adds during the creation. */
struct gs_script {
	uint8_t media;
	uint8_t request;
	uint8_t scale;
	uint8_t create_fails;
	uint8_t racer;
	uint8_t mixes;
	uint8_t mix[GS_MIXES_MAX];
};

struct gs_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct gs_log {
	unsigned count;
	struct gs_entry entries[GS_LOG_MAX];
};

struct gs_run {
	struct gs_log *log;
	struct obs_encoder *encoder;
	/* The script's mixes, then the racer, then the new one. */
	struct obs_core_video_mix *mixes[GS_ALL_MIXES];
	bool create_fails;
	uint8_t racer;
	bool locked;
};

static GS_TLS struct gs_run *current_run;
static GS_TLS struct obs_core gs_core;

/* The videos: the canvas, scaled, another format, scaled in another format,
 * and the new mix's. */
static char gs_videos[GS_VIDEOS];
static struct video_output_info gs_infos[GS_VIDEOS];
static char gs_views[2];

static void record(unsigned op, int64_t a, int64_t b)
{
	struct gs_log *log = current_run->log;
	if (log->count < GS_LOG_MAX) {
		struct gs_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
	}
	log->count++;
}

static struct obs_core *gs_read_core(void)
{
	return &gs_core;
}

/* The video's index, 7 for NULL, 8 for anything else. */
static int64_t video_id(const video_t *video)
{
	if (!video)
		return 7;
	for (size_t i = 0; i < GS_VIDEOS; i++)
		if (video == (const video_t *)&gs_videos[i])
			return (int64_t)i;
	return 8;
}

static int64_t view_id(const struct obs_view *view)
{
	if (!view)
		return 7;
	for (size_t i = 0; i < 2; i++)
		if (view == (const struct obs_view *)&gs_views[i])
			return (int64_t)i;
	return 8;
}

static int64_t mix_index(const struct obs_core_video_mix *mix)
{
	if (!mix)
		return -2;
	for (size_t i = 0; i < GS_ALL_MIXES; i++)
		if (current_run->mixes[i] == mix)
			return (int64_t)i;
	return -1;
}

static int64_t lock_bits(void)
{
	return current_run->locked ? 1 : 0;
}

static int gs_mutex_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex == &gs_core.video.mixes_mutex, lock_bits());
	current_run->locked = true;
	return 0;
}

static int gs_mutex_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex == &gs_core.video.mixes_mutex, lock_bits());
	current_run->locked = false;
	return 0;
}

static const struct video_output_info *gs_video_info(const video_t *video)
{
	int64_t id = video_id(video);
	return id < GS_VIDEOS ? &gs_infos[id] : NULL;
}

/* As the real one: the first mix rendering the video, under the mutex
 * (recorded as the lock state it is called in). */
static struct obs_core_video_mix *gs_get_mix(video_t *video)
{
	struct obs_core_video_mix *result = NULL;
	for (size_t i = 0; i < gs_core.video.mixes.num; i++) {
		if (gs_core.video.mixes.array[i]->video == video) {
			result = gs_core.video.mixes.array[i];
			break;
		}
	}
	record(OP_GET_MIX, video_id(video) | mix_index(result) << 4, lock_bits());
	return result;
}

static void gs_set_video(obs_encoder_t *encoder, video_t *video)
{
	record(OP_SET_VIDEO, (encoder == current_run->encoder) | video_id(video) << 1,
	       lock_bits() | video_id(encoder->media) << 4);
	encoder->media = video;
}

static void fill_mix(struct obs_core_video_mix *mix, uint8_t kind, uint32_t fps)
{
	mix->video = (video_t *)&gs_videos[kind & 3];
	mix->view = (struct obs_view *)&gs_views[(kind >> 2) & 1];
	mix->ovi.scale_type = (kind & 8) ? OBS_SCALE_BICUBIC : OBS_SCALE_BILINEAR;
	mix->ovi.fps_num = fps;
	mix->ovi.fps_den = 1;
	mix->ovi.output_width = gs_infos[kind & 3].width;
	mix->ovi.output_height = gs_infos[kind & 3].height;
	mix->ovi.output_format = gs_infos[kind & 3].format;
	mix->encoder_only_mix = (kind & 16) != 0;
	mix->encoder_refs = 1;
}

static struct obs_core_video_mix *gs_create_mix(struct obs_video_info *ovi)
{
	record(OP_CREATE_MIX,
	       (int64_t)ovi->fps_num | (int64_t)ovi->output_format << 8 | (int64_t)ovi->colorspace << 16 |
		       (int64_t)ovi->range << 24 | (int64_t)ovi->scale_type << 32 | (int64_t)ovi->gpu_conversion << 40,
	       lock_bits() | (int64_t)gs_core.video.mixes.num << 4);
	record(OP_CREATE_MIX_SIZE, (int64_t)ovi->output_width | (int64_t)ovi->output_height << 16,
	       (int64_t)ovi->base_width | (int64_t)ovi->base_height << 16);
	if (current_run->racer) {
		struct obs_core_video_mix *racer = current_run->mixes[GS_MIXES_MAX];
		fill_mix(racer, (uint8_t)(current_run->racer - 1), 90);
		gs_core.video.mixes.array[gs_core.video.mixes.num++] = racer;
	}
	if (current_run->create_fails)
		return NULL;
	struct obs_core_video_mix *mix = current_run->mixes[GS_MIXES_MAX + 1];
	mix->video = (video_t *)&gs_videos[4];
	mix->ovi = *ovi;
	return mix;
}

static void gs_free_mix(struct obs_core_video_mix *mix)
{
	record(OP_FREE_MIX, mix_index(mix), lock_bits() | (int64_t)gs_core.video.mixes.num << 4);
}

bool oracle_obs_encoder_gpu_rescale_wanted(bool has_media, const struct obs_encoder_gpu_rescale_request *request);
struct obs_encoder_gpu_rescale_output
oracle_obs_encoder_gpu_rescale_target(const struct obs_encoder_gpu_rescale_request *request,
				      const struct obs_encoder_gpu_rescale_output *video);
bool oracle_obs_encoder_gpu_rescale_matches(bool same_view, int mix_scale_type,
					    const struct obs_encoder_gpu_rescale_output *mix, int scale_type,
					    const struct obs_encoder_gpu_rescale_output *target);

/* The build maps pthread_* to oracle_* on the command line for the
 * w32-pthreads targets. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock gs_mutex_lock
#define pthread_mutex_unlock gs_mutex_unlock
#define obs (gs_read_core())
#define get_mix_for_video gs_get_mix
#define video_output_get_info gs_video_info
#define obs_encoder_set_video gs_set_video
#define obs_create_video_mix gs_create_mix
#define obs_free_video_mix gs_free_mix
#define obs_encoder_gpu_rescale_wanted oracle_obs_encoder_gpu_rescale_wanted
#define obs_encoder_gpu_rescale_target oracle_obs_encoder_gpu_rescale_target
#define obs_encoder_gpu_rescale_matches oracle_obs_encoder_gpu_rescale_matches

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-encoder-gpu-rescale-setup-fields.c.h"

/* The original. */
#define maybe_set_up_gpu_rescale oracle_maybe_set_up_gpu_rescale
#include "libobs/obs-encoder-gpu-rescale-setup.c.h"
#undef maybe_set_up_gpu_rescale

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool always_store;
	bool never_store;
	bool no_first_lock;
	bool skip_first_search;
	bool no_first_ref;
	bool last_match_wins;
	bool ignore_view;
	bool no_second_search;
	bool no_second_ref;
	bool keeps_raced_mix;
	bool free_after_unlock;
	bool no_new_video;
	bool no_gpu_conversion;
	bool no_new_view;
	bool new_refs_zero;
};

static GS_TLS const struct mutant_shape *current_shape;

static bool mutant_search(struct obs_encoder *encoder, struct obs_core_video_mix *current_mix,
			  const struct obs_encoder_gpu_rescale_output *target, bool second)
{
	const struct mutant_shape *m = current_shape;
	struct obs_core_video_mix *found = NULL;
	for (size_t i = 0; i < obs->video.mixes.num; i++) {
		struct obs_core_video_mix *current = obs->video.mixes.array[i];
		const struct video_output_info *voi = video_output_get_info(current->video);
		const struct obs_encoder_gpu_rescale_output output = gpu_rescale_output(voi);
		if (!obs_encoder_gpu_rescale_matches(m->ignore_view || current_mix->view == current->view,
						     (int)current->ovi.scale_type, &output,
						     (int)encoder->gpu_scale_type, target))
			continue;
		found = current;
		if (!m->last_match_wins)
			break;
	}
	if (!found)
		return false;
	if (!(second ? m->no_second_ref : m->no_first_ref))
		found->encoder_refs += 1;
	obs_encoder_set_video(encoder, found->video);
	return true;
}

static void mutant_set_up(struct obs_encoder *encoder)
{
	const struct mutant_shape *m = current_shape;
	struct obs_core_video_mix *mix, *current_mix;
	bool create_mix = true;
	struct obs_video_info ovi;
	const struct video_output_info *info;

	const struct obs_encoder_gpu_rescale_request request = {
		.scale_type = (int)encoder->gpu_scale_type,
		.scaled_width = encoder->scaled_width,
		.scaled_height = encoder->scaled_height,
		.format = (int)encoder->preferred_format,
		.colorspace = (int)encoder->preferred_space,
		.range = (int)encoder->preferred_range,
	};
	if (!obs_encoder_gpu_rescale_wanted(encoder->media != NULL, &request))
		return;

	info = video_output_get_info(encoder->media);
	const struct obs_encoder_gpu_rescale_output video = gpu_rescale_output(info);
	const struct obs_encoder_gpu_rescale_output target = obs_encoder_gpu_rescale_target(&request, &video);

	current_mix = get_mix_for_video(encoder->media);
	if (!current_mix)
		return;

	if (m->always_store || (!m->never_store && !current_mix->encoder_only_mix))
		encoder->original_video = encoder->media;

	if (!m->no_first_lock)
		pthread_mutex_lock(&obs->video.mixes_mutex);
	if (!m->skip_first_search && mutant_search(encoder, current_mix, &target, false))
		create_mix = false;
	if (!m->no_first_lock)
		pthread_mutex_unlock(&obs->video.mixes_mutex);

	if (!create_mix)
		return;

	ovi = current_mix->ovi;
	ovi.output_format = (enum video_format)target.format;
	ovi.colorspace = (enum video_colorspace)target.colorspace;
	ovi.range = (enum video_range_type)target.range;
	ovi.output_height = target.height;
	ovi.output_width = target.width;
	ovi.scale_type = encoder->gpu_scale_type;
	ovi.gpu_conversion = !m->no_gpu_conversion;

	mix = obs_create_video_mix(&ovi);
	if (!mix)
		return;

	mix->encoder_only_mix = true;
	mix->encoder_refs = m->new_refs_zero ? 0 : 1;
	if (!m->no_new_view)
		mix->view = current_mix->view;

	pthread_mutex_lock(&obs->video.mixes_mutex);
	if (!m->no_second_search && mutant_search(encoder, current_mix, &target, true))
		create_mix = false;

	if (!create_mix) {
		if (!m->keeps_raced_mix && !m->free_after_unlock)
			obs_free_video_mix(mix);
	} else {
		da_push_back(obs->video.mixes, &mix);
		if (!m->no_new_video)
			obs_encoder_set_video(encoder, mix->video);
	}
	pthread_mutex_unlock(&obs->video.mixes_mutex);
	if (!create_mix && m->free_after_unlock)
		obs_free_video_mix(mix);
}

#undef obs_encoder_gpu_rescale_matches
#undef obs_encoder_gpu_rescale_target
#undef obs_encoder_gpu_rescale_wanted
#undef obs_free_video_mix
#undef obs_create_video_mix
#undef obs_encoder_set_video
#undef video_output_get_info
#undef get_mix_for_video
#undef obs
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

#define GS_MUTANTS 15

static const struct mutant_shape shapes[GS_MUTANTS] = {
	{.always_store = true},      {.never_store = true},       {.no_first_lock = true},
	{.skip_first_search = true}, {.no_first_ref = true},      {.last_match_wins = true},
	{.ignore_view = true},       {.no_second_search = true},  {.no_second_ref = true},
	{.keeps_raced_mix = true},   {.free_after_unlock = true}, {.no_new_video = true},
	{.no_gpu_conversion = true}, {.no_new_view = true},       {.new_refs_zero = true},
};

typedef void (*set_up_fn)(obs_encoder_t *encoder);

static void set_infos(void)
{
	for (size_t i = 0; i < GS_VIDEOS; i++) {
		bool scaled = (i & 1) != 0;
		bool other_format = (i & 2) != 0;
		gs_infos[i].width = scaled ? 1280 : 1920;
		gs_infos[i].height = scaled ? 720 : 1080;
		gs_infos[i].format = other_format ? VIDEO_FORMAT_I444 : VIDEO_FORMAT_NV12;
		gs_infos[i].colorspace = VIDEO_CS_709;
		gs_infos[i].range = VIDEO_RANGE_PARTIAL;
	}
	gs_infos[4].width = 640;
	gs_infos[4].height = 360;
}

static void run(struct gs_log *log, set_up_fn fn, const struct gs_script *s)
{
	set_infos();
	struct gs_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->encoder = calloc(1, sizeof(struct obs_encoder));
	if (!state->encoder)
		abort();
	for (size_t i = 0; i < GS_ALL_MIXES; i++) {
		state->mixes[i] = calloc(1, sizeof(struct obs_core_video_mix));
		if (!state->mixes[i])
			abort();
	}
	state->log = log;
	state->create_fails = s->create_fails != 0;
	state->racer = s->racer;
	current_run = state;

	memset(&gs_core, 0, sizeof(gs_core));
	size_t mixes = s->mixes < GS_MIXES_MAX ? s->mixes : GS_MIXES_MAX;
	/* Room for every mix, so no push reallocates. */
	struct obs_core_video_mix **mix_array = calloc(GS_ALL_MIXES + 1, sizeof(*mix_array));
	if (!mix_array)
		abort();
	for (size_t i = 0; i < mixes; i++) {
		fill_mix(state->mixes[i], s->mix[i], 30 + (uint32_t)i);
		state->mixes[i]->ovi.base_width = 1920;
		state->mixes[i]->ovi.base_height = 1080 + (uint32_t)i;
		mix_array[i] = state->mixes[i];
	}
	gs_core.video.mixes.array = mix_array;
	gs_core.video.mixes.num = mixes;
	gs_core.video.mixes.capacity = GS_ALL_MIXES + 1;

	struct obs_encoder *encoder = state->encoder;
	encoder->media = s->media ? (video_t *)&gs_videos[(s->media - 1) & 3] : NULL;
	encoder->original_video = (video_t *)&gs_videos[4];
	encoder->gpu_scale_type = s->scale == 0   ? OBS_SCALE_DISABLE
				  : s->scale == 1 ? OBS_SCALE_BILINEAR
						  : OBS_SCALE_BICUBIC;
	encoder->scaled_width = (s->request & 1) ? 1280 : 0;
	encoder->scaled_height = (s->request & 1) ? 720 : 0;
	encoder->preferred_format = (s->request & 2) ? VIDEO_FORMAT_I444 : VIDEO_FORMAT_NONE;
	encoder->preferred_space = VIDEO_CS_DEFAULT;
	encoder->preferred_range = VIDEO_RANGE_DEFAULT;

	fn(encoder);

	record(OP_STATE, video_id(encoder->media) | video_id(encoder->original_video) << 4,
	       lock_bits() | (int64_t)gs_core.video.mixes.num << 4);
	for (size_t i = 0; i < gs_core.video.mixes.num && i < GS_ALL_MIXES + 1; i++) {
		const struct obs_core_video_mix *mix = gs_core.video.mixes.array[i];
		record(OP_STATE_MIX, mix_index(mix) | view_id(mix->view) << 4 | (int64_t)mix->encoder_only_mix << 8,
		       mix->encoder_refs);
	}

	current_run = NULL;
	free(mix_array);
	memset(&gs_core, 0, sizeof(gs_core));
	for (size_t i = 0; i < GS_ALL_MIXES; i++)
		free(state->mixes[i]);
	free(state->encoder);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct gs_log *x, const struct gs_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < GS_LOG_MAX ? x->count : GS_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct gs_entry *a = &x->entries[i];
		const struct gs_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(set_up_fn expected, set_up_fn actual, const struct gs_script *s)
{
	struct gs_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > GS_LOG_MAX || logs[1].count > GS_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_gpu_rescale_setup_probe(set_up_fn actual, const struct gs_script *script);
unsigned oracle_encoder_gpu_rescale_setup_mutants(void);
unsigned oracle_encoder_gpu_rescale_setup_mutant_probe(unsigned index, const struct gs_script *script);
size_t oracle_encoder_gpu_rescale_setup_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_encoder_gpu_rescale_setup_script_size(void)
{
	return sizeof(struct gs_script);
}

/* The original against the Rust export `actual`. */
unsigned oracle_encoder_gpu_rescale_setup_probe(set_up_fn actual, const struct gs_script *script)
{
	return compare(oracle_maybe_set_up_gpu_rescale, actual, script);
}

unsigned oracle_encoder_gpu_rescale_setup_mutants(void)
{
	return GS_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_gpu_rescale_setup_mutant_probe(unsigned index, const struct gs_script *script)
{
	if (index >= GS_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_maybe_set_up_gpu_rescale, mutant_set_up, script);
	current_shape = NULL;
	return result;
}
