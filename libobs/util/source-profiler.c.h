/******************************************************************************
    Copyright (C) 2023 by Dennis Sädtler <dennis@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "build/libobs-ported-source-profiler.pch.h"

struct frame_sample {
	uint64_t tick;
	DARRAY(uint64_t) render_cpu;
	DARRAY(gs_timer_t *) render_timers;
	/* Each pass's time minus the sources rendered inside it (#5890) */
	DARRAY(uint64_t) render_self;
};

/* The rate limit of one late line (#5903): the collection that wrote the
 * last line, and the frames over the limit since then. */
struct late_state {
	bool written;
	uint64_t last;
	uint64_t missed;
};

#define LATE_WINDOW_SECONDS 60

/* Buffer frame data collection to give GPU time to finish rendering.
 * Set to the same as the rendering buffer (NUM_TEXTURES) */
#define FRAME_BUFFER_SIZE NUM_TEXTURES

struct source_samples {
	/* the pointer address of the source is the hashtable key */
	uintptr_t key;

	uint8_t frame_idx;
	struct frame_sample *frames[FRAME_BUFFER_SIZE];

	/* What a late line names, read at the first tick, while the source
	 * is alive (#5903) */
	char *name;
	char *plugin;
	/* video_tick and video_render */
	struct late_state late[2];
	/* The source's plugin in plugin_totals (#5936) */
	size_t plugin_slot;

	UT_hash_handle hh;
};

/* Basic fixed-size circular buffer to hold most recent N uint64_t values
 * (older items will be overwritten). */
struct ucirclebuf {
	size_t idx;
	size_t capacity;
	size_t num;

	uint64_t *array;
};

struct profiler_entry {
	/* the pointer address of the source is the hashtable key */
	uintptr_t key;

	/* Tick times for last N frames */
	struct ucirclebuf tick;
	/* Time of first render pass in a frame, for last N frames */
	struct ucirclebuf render_cpu;
	struct ucirclebuf render_gpu;
	/* Sum of all render passes in a frame, for last N frames */
	struct ucirclebuf render_cpu_sum;
	struct ucirclebuf render_gpu_sum;
	/* Timestamps of last N async frame submissions */
	struct ucirclebuf async_frame_ts;
	/* Timestamps of last N async frames rendered */
	struct ucirclebuf async_rendered_ts;

	UT_hash_handle hh;
};

/* Hashmaps */
struct source_samples *hm_samples = NULL;
struct profiler_entry *hm_entries = NULL;

/* GPU timer ranges (only required for DirectX) */
static uint8_t timer_idx = 0;
static gs_timer_range_t *timer_ranges[FRAME_BUFFER_SIZE] = {0};

static uint64_t profiler_samples = 0;
/* Sources can be rendered more than once per frame, to avoid reallocating
 * memory in the majority of cases, reserve at least two. */
static const size_t render_times_reservation = 2;

pthread_rwlock_t hm_rwlock = PTHREAD_RWLOCK_INITIALIZER;

/* One render slot per pass in progress, innermost last: the time of the
 * passes that ended inside it (#5890) */
static DARRAY(uint64_t) render_stack;

/* One frame in ns, the limit of a late line (0 before reset_video), the
 * window in frames, and the collections so far (#5903) */
static uint64_t frame_interval = 0;
static uint64_t late_window = 0;
static uint64_t collected = 0;

/* Each plugin's totals since the start or the last source_profiler_free()
 * (#5936): the self time of its sources' render passes and their ticks
 * summed over the frames, the highest render sum of one frame, and the
 * frames in which one of its sources was over one frame. A reset or a
 * disable drops the samples and entries, not these. */
struct plugin_total {
	char *plugin;
	uint64_t render_sum;
	uint64_t render_max;
	uint64_t tick_sum;
	uint64_t late_frames;
	/* A sample of the plugin was collected: it gets a line */
	bool seen;
	/* The sums of the frame being collected */
	uint64_t frame_render;
	bool frame_late;
};

static DARRAY(struct plugin_total) plugin_totals;
static uint64_t totals_frames = 0;
static void plugin_totals_write(void);

static bool sp_enabled = false;
static bool gpu_enabled = false;
/* These can be set from other threads, mark them volatile */
static volatile bool enable_next = false;
static volatile bool gpu_enable_next = false;

void ucirclebuf_init(struct ucirclebuf *buf, size_t capacity);
void ucirclebuf_init(struct ucirclebuf *buf, size_t capacity)
{
	if (!capacity)
		return;

	memset(buf, 0, sizeof(struct ucirclebuf));
	buf->capacity = capacity;
	buf->array = bmalloc(sizeof(uint64_t) * capacity);
}

void ucirclebuf_free(struct ucirclebuf *buf);
void ucirclebuf_free(struct ucirclebuf *buf)
{
	bfree(buf->array);
	memset(buf, 0, sizeof(struct ucirclebuf));
}

void ucirclebuf_push(struct ucirclebuf *buf, uint64_t val);
void ucirclebuf_push(struct ucirclebuf *buf, uint64_t val)
{
	if (buf->num == buf->capacity) {
		buf->idx %= buf->capacity;
		buf->array[buf->idx++] = val;
		return;
	}

	buf->array[buf->idx++] = val;
	buf->num++;
}

static struct frame_sample *frame_sample_create(void)
{
	struct frame_sample *smp = bzalloc(sizeof(struct frame_sample));
	da_reserve(smp->render_cpu, render_times_reservation);
	da_reserve(smp->render_timers, render_times_reservation);
	da_reserve(smp->render_self, render_times_reservation);
	return smp;
}

static void frame_sample_destroy(struct frame_sample *sample)
{
	if (sample->render_timers.num) {
		gs_enter_context(obs->video.graphics);
		for (size_t i = 0; i < sample->render_timers.num; i++)
			gs_timer_destroy(sample->render_timers.array[i]);
		gs_leave_context();
	}

	da_free(sample->render_cpu);
	da_free(sample->render_timers);
	da_free(sample->render_self);
	bfree(sample);
}

struct source_samples *source_samples_create(const uintptr_t key);
struct source_samples *source_samples_create(const uintptr_t key)
{
	struct source_samples *smps = bzalloc(sizeof(struct source_samples));

	smps->key = key;
	for (size_t i = 0; i < FRAME_BUFFER_SIZE; i++)
		smps->frames[i] = frame_sample_create();

	return smps;
}

static void source_samples_destroy(struct source_samples *sample)
{
	for (size_t i = 0; i < FRAME_BUFFER_SIZE; i++)
		frame_sample_destroy(sample->frames[i]);

	bfree(sample->name);
	bfree(sample->plugin);
	bfree(sample);
}

static struct profiler_entry *entry_create(const uintptr_t key)
{
	struct profiler_entry *ent = bzalloc(sizeof(struct profiler_entry));
	ent->key = key;
	ucirclebuf_init(&ent->tick, profiler_samples);
	ucirclebuf_init(&ent->render_cpu, profiler_samples);
	ucirclebuf_init(&ent->render_gpu, profiler_samples);
	ucirclebuf_init(&ent->render_cpu_sum, profiler_samples);
	ucirclebuf_init(&ent->render_gpu_sum, profiler_samples);
	ucirclebuf_init(&ent->async_frame_ts, profiler_samples);
	ucirclebuf_init(&ent->async_rendered_ts, profiler_samples);
	return ent;
}

static void entry_destroy(struct profiler_entry *entry)
{
	ucirclebuf_free(&entry->tick);
	ucirclebuf_free(&entry->render_cpu);
	ucirclebuf_free(&entry->render_gpu);
	ucirclebuf_free(&entry->render_cpu_sum);
	ucirclebuf_free(&entry->render_gpu_sum);
	ucirclebuf_free(&entry->async_frame_ts);
	ucirclebuf_free(&entry->async_rendered_ts);
	bfree(entry);
}

static void reset_gpu_timers(void)
{
	gs_enter_context(obs->video.graphics);
	for (int i = 0; i < FRAME_BUFFER_SIZE; i++) {
		if (timer_ranges[i]) {
			gs_timer_range_destroy(timer_ranges[i]);
			timer_ranges[i] = NULL;
		}
	}
	gs_leave_context();
}

static void profiler_shutdown(void)
{
	da_free(render_stack);

	struct source_samples *smp, *tmp;
	HASH_ITER (hh, hm_samples, smp, tmp) {
		HASH_DEL(hm_samples, smp);
		source_samples_destroy(smp);
	}

	pthread_rwlock_wrlock(&hm_rwlock);
	struct profiler_entry *ent, *etmp;
	HASH_ITER (hh, hm_entries, ent, etmp) {
		HASH_DEL(hm_entries, ent);
		entry_destroy(ent);
	}
	pthread_rwlock_unlock(&hm_rwlock);

	reset_gpu_timers();
}

/* At obs_shutdown(), while the graphics context still exists (#5892): the
 * plugin totals block (#5936), then everything is freed. */
void source_profiler_free(void)
{
	plugin_totals_write();
	sp_enabled = false;
	gpu_enabled = false;
	enable_next = false;
	gpu_enable_next = false;
	profiler_shutdown();
}

/* RED stubs (#5939) */
bool source_profiler_run_start(bool gpu, uint32_t seconds)
{
	UNUSED_PARAMETER(gpu);
	UNUSED_PARAMETER(seconds);
	return false;
}

void source_profiler_run_stop(void) {}

char *source_profiler_run_status_json(void)
{
	return bstrdup("");
}

char *source_profiler_run_results_json(void)
{
	return bstrdup("");
}

void source_profiler_enable(bool enable)
{
	enable_next = enable;
}

void source_profiler_gpu_enable(bool enable)
{
	gpu_enable_next = enable && enable_next;
}

void source_profiler_reset_video(struct obs_video_info *ovi)
{
	double fps = ceil((double)ovi->fps_num / (double)ovi->fps_den);
	profiler_samples = (uint64_t)(fps * 5);

	if (ovi->fps_num && ovi->fps_den) {
		frame_interval = util_mul_div64(1000000000ULL, ovi->fps_den, ovi->fps_num);
		late_window = (uint64_t)LATE_WINDOW_SECONDS * ovi->fps_num / ovi->fps_den;
		if (!late_window)
			late_window = 1;
	} else {
		frame_interval = late_window = 0;
	}

	/* This is fine because the video thread won't be running at this point */
	profiler_shutdown();
}

void source_profiler_render_begin(void)
{
	if (!gpu_enabled)
		return;

	gs_enter_context(obs->video.graphics);
	if (!timer_ranges[timer_idx])
		timer_ranges[timer_idx] = gs_timer_range_create();

	gs_timer_range_begin(timer_ranges[timer_idx]);
	gs_leave_context();
}

void source_profiler_render_end(void)
{
	if (!gpu_enabled || !timer_ranges[timer_idx])
		return;

	gs_enter_context(obs->video.graphics);
	gs_timer_range_end(timer_ranges[timer_idx]);
	gs_leave_context();
}

void source_profiler_frame_begin(void)
{
	if (!sp_enabled && enable_next)
		sp_enabled = true;

	/* A pass that never ended must not charge the next frame */
	da_clear(render_stack);

	if (!gpu_enabled && sp_enabled && gpu_enable_next) {
		gpu_enabled = true;
	} else if (gpu_enabled) {
		/* Advance timer idx if gpu sp_enabled */
		timer_idx = (uint8_t)((timer_idx + 1) % FRAME_BUFFER_SIZE);
	}
}

static inline bool is_async_video_source(const struct obs_source *source)
{
	return (source->info.output_flags & OBS_SOURCE_ASYNC_VIDEO) == OBS_SOURCE_ASYNC_VIDEO;
}

/* The slot of a source's plugin, found once when its samples are created,
 * so a collection allocates nothing (#5936). */
static size_t plugin_slot(const char *plugin)
{
	const char *name = plugin ? plugin : "core";
	for (size_t i = 0; i < plugin_totals.num; i++) {
		if (strcmp(plugin_totals.array[i].plugin, name) == 0)
			return i;
	}
	struct plugin_total *total = da_push_back_new(plugin_totals);
	total->plugin = bstrdup(name);
	return plugin_totals.num - 1;
}

static void plugin_totals_add(size_t slot, const uint64_t times[2])
{
	if (slot >= plugin_totals.num)
		return;
	struct plugin_total *total = &plugin_totals.array[slot];
	total->seen = true;
	total->tick_sum += times[0];
	total->render_sum += times[1];
	total->frame_render += times[1];
	/* The same values and limit as the late line */
	if (frame_interval && (times[0] > frame_interval || times[1] > frame_interval))
		total->frame_late = true;
}

static void plugin_totals_end_frame(bool collected_any)
{
	if (collected_any)
		totals_frames++;
	for (size_t i = 0; i < plugin_totals.num; i++) {
		struct plugin_total *total = &plugin_totals.array[i];
		if (total->frame_render > total->render_max)
			total->render_max = total->frame_render;
		if (total->frame_late)
			total->late_frames++;
		total->frame_render = 0;
		total->frame_late = false;
	}
}

static void plugin_totals_clear(void)
{
	for (size_t i = 0; i < plugin_totals.num; i++)
		bfree(plugin_totals.array[i].plugin);
	da_free(plugin_totals);
	totals_frames = 0;
}

/* Highest render sum first, then by name */
static bool plugin_total_before(const struct plugin_total *a, const struct plugin_total *b)
{
	if (a->render_sum != b->render_sum)
		return a->render_sum > b->render_sum;
	return strcmp(a->plugin, b->plugin) < 0;
}

/* Milliseconds with two decimals, rounded down */
#define TOTALS_MS(ns) ((ns) / 10000) / 100, ((ns) / 10000) % 100

/* The totals block, one blog() per line, then the totals are cleared. */
static void plugin_totals_write(void)
{
	if (!totals_frames) {
		plugin_totals_clear();
		return;
	}

	DARRAY(const struct plugin_total *) order = {0};
	for (size_t i = 0; i < plugin_totals.num; i++) {
		const struct plugin_total *total = &plugin_totals.array[i];
		if (!total->seen)
			continue;
		size_t at = order.num;
		while (at > 0 && plugin_total_before(total, order.array[at - 1]))
			at--;
		da_insert(order, at, &total);
	}

	char line[512];
	snprintf(line, sizeof(line), "Source profiler: plugin totals over %" PRIu64 " profiled frame%s (CPU time)",
		 totals_frames, totals_frames == 1 ? "" : "s");
	blog(LOG_INFO, "%s", line);
	for (size_t i = 0; i < order.num; i++) {
		const struct plugin_total *total = order.array[i];
		const uint64_t render = total->render_sum / totals_frames;
		const uint64_t tick = total->tick_sum / totals_frames;
		snprintf(line, sizeof(line),
			 "  %s: render %" PRIu64 ".%02" PRIu64 " ms per frame (max %" PRIu64 ".%02" PRIu64
			 " ms), tick %" PRIu64 ".%02" PRIu64 " ms per frame, %" PRIu64 " late frame%s",
			 total->plugin, TOTALS_MS(render), TOTALS_MS(total->render_max), TOTALS_MS(tick),
			 total->late_frames, total->late_frames == 1 ? "" : "s");
		blog(LOG_INFO, "%s", line);
	}
	da_free(order);
	plugin_totals_clear();
}

#undef TOTALS_MS

/* The late line (#5903), in tenths of a millisecond rounded down */
static char *late_line(const struct source_samples *smps, const char *phase, uint64_t ns, uint64_t missed)
{
	const uint64_t took = ns / 100000, limit = frame_interval / 100000;
	char more[64] = "";

	if (missed == 1)
		snprintf(more, sizeof(more), " (1 more time since the last line)");
	else if (missed)
		snprintf(more, sizeof(more), " (%" PRIu64 " more times since the last line)", missed);

#define LATE_LINE_ARGS                                                                                          \
	"Source '%s' (plugin: %s) took %" PRIu64 ".%" PRIu64 " ms in %s (limit %" PRIu64 ".%" PRIu64 " ms)%s", \
		smps->name ? smps->name : "", smps->plugin ? smps->plugin : "core", took / 10, took % 10, phase,   \
		limit / 10, limit % 10, more
	const int len = snprintf(NULL, 0, LATE_LINE_ARGS);
	if (len < 0)
		return NULL;
	char *line = bmalloc((size_t)len + 1);
	snprintf(line, (size_t)len + 1, LATE_LINE_ARGS);
#undef LATE_LINE_ARGS
	return line;
}

static const char *late_phases[2] = {"video_tick", "video_render"};

struct late_lines {
	DARRAY(char *) lines;
};

static void check_late(struct source_samples *smps, const uint64_t times[2], struct late_lines *out)
{
	if (!frame_interval)
		return;

	for (size_t i = 0; i < 2; i++) {
		struct late_state *state = &smps->late[i];

		if (times[i] <= frame_interval)
			continue;
		if (state->written && collected - state->last < late_window) {
			state->missed++;
			continue;
		}

		char *line = late_line(smps, late_phases[i], times[i], state->missed);
		if (line)
			da_push_back(out->lines, &line);
		state->written = true;
		state->last = collected;
		state->missed = 0;
	}
}

static const char *source_profiler_frame_collect_name = "source_profiler_frame_collect";
void source_profiler_frame_collect(void)
{
	if (!sp_enabled)
		return;

	profile_start(source_profiler_frame_collect_name);
	bool gpu_disjoint = false;
	bool gpu_ready = false;
	uint64_t freq = 0;

	if (gpu_enabled) {
		uint8_t timer_range_idx = (uint8_t)((timer_idx + 1) % FRAME_BUFFER_SIZE);

		if (timer_ranges[timer_range_idx]) {
			gpu_ready = true;
			gs_enter_context(obs->video.graphics);
			gs_timer_range_get_data(timer_ranges[timer_range_idx], &gpu_disjoint, &freq);
		}

		if (gpu_disjoint) {
			blog(LOG_WARNING, "GPU Timers were disjoint, discarding samples.");
		}
	}

	/* Written after the lock is released and the context is left: blog()
	 * runs the frontend's log handler */
	struct late_lines late = {0};
	bool collected_any = false;
	collected++;

	pthread_rwlock_wrlock(&hm_rwlock);

	struct source_samples *smps = hm_samples;
	while (smps) {
		/* processing is delayed by FRAME_BUFFER_SIZE - 1 frames */
		uint8_t frame_idx = (uint8_t)((smps->frame_idx + 1) % FRAME_BUFFER_SIZE);
		struct frame_sample *smp = smps->frames[frame_idx];

		if (!smp->tick) {
			/* No data yet */
			smps = smps->hh.next;
			continue;
		}

		uint64_t late_times[2] = {smp->tick, 0};
		for (size_t idx = 0; idx < smp->render_self.num; idx++)
			late_times[1] += smp->render_self.array[idx];
		da_clear(smp->render_self);
		plugin_totals_add(smps->plugin_slot, late_times);
		collected_any = true;

		struct profiler_entry *ent;
		HASH_FIND_PTR(hm_entries, &smps->key, ent);
		if (!ent) {
			ent = entry_create(smps->key);
			HASH_ADD_PTR(hm_entries, key, ent);
		}

		ucirclebuf_push(&ent->tick, smp->tick);

		if (smp->render_cpu.num) {
			uint64_t sum = 0;
			for (size_t idx = 0; idx < smp->render_cpu.num; idx++) {
				sum += smp->render_cpu.array[idx];
			}
			ucirclebuf_push(&ent->render_cpu, smp->render_cpu.array[0]);
			ucirclebuf_push(&ent->render_cpu_sum, sum);
			da_clear(smp->render_cpu);
		} else {
			ucirclebuf_push(&ent->render_cpu, 0);
			ucirclebuf_push(&ent->render_cpu_sum, 0);
		}

		/* Note that we still check this even if GPU profiling has been
		 * disabled to destroy leftover timers. */
		if (smp->render_timers.num) {
			uint64_t sum = 0, first = 0, ticks = 0;

			for (size_t i = 0; i < smp->render_timers.num; i++) {
				gs_timer_t *timer = smp->render_timers.array[i];

				if (gpu_ready && !gpu_disjoint && gs_timer_get_data(timer, &ticks)) {
					/* Convert ticks to ns */
					sum += util_mul_div64(ticks, 1000000000ULL, freq);
					if (!first)
						first = sum;
				}

				gs_timer_destroy(timer);
			}

			if (first) {
				ucirclebuf_push(&ent->render_gpu, first);
				ucirclebuf_push(&ent->render_gpu_sum, sum);
			}
			da_clear(smp->render_timers);
		} else {
			ucirclebuf_push(&ent->render_gpu, 0);
			ucirclebuf_push(&ent->render_gpu_sum, 0);
		}

		const obs_source_t *src = *(const obs_source_t *const *)smps->hh.key;
		if (is_async_video_source(src)) {
			uint64_t ts = obs_source_get_last_async_ts(src);
			ucirclebuf_push(&ent->async_rendered_ts, ts);
		}

		check_late(smps, late_times, &late);

		smps = smps->hh.next;
	}
	plugin_totals_end_frame(collected_any);

	pthread_rwlock_unlock(&hm_rwlock);

	if (gpu_enabled && gpu_ready)
		gs_leave_context();

	for (size_t i = 0; i < late.lines.num; i++) {
		blog(LOG_WARNING, "%s", late.lines.array[i]);
		bfree(late.lines.array[i]);
	}
	da_free(late.lines);

	/* Apply updated states for next frame */
	if (!enable_next) {
		sp_enabled = gpu_enabled = false;
		profiler_shutdown();
	} else if (!gpu_enable_next) {
		gpu_enabled = false;
		reset_gpu_timers();
	}

	profile_end(source_profiler_frame_collect_name);
}

void source_profiler_async_frame_received(obs_source_t *source)
{
	if (!sp_enabled)
		return;

	uint64_t ts = os_gettime_ns();

	pthread_rwlock_wrlock(&hm_rwlock);

	struct profiler_entry *ent;
	HASH_FIND_PTR(hm_entries, &source, ent);
	if (ent)
		ucirclebuf_push(&ent->async_frame_ts, ts);

	pthread_rwlock_unlock(&hm_rwlock);
}

uint64_t source_profiler_source_tick_start(void)
{
	if (!sp_enabled)
		return 0;

	return os_gettime_ns();
}

void source_profiler_source_tick_end(obs_source_t *source, uint64_t start)
{
	if (!sp_enabled)
		return;

	const uint64_t delta = os_gettime_ns() - start;

	struct source_samples *smp = NULL;
	HASH_FIND_PTR(hm_samples, &source, smp);
	if (!smp) {
		smp = source_samples_create((uintptr_t)source);
		smp->name = bstrdup(obs_source_get_name(source));
		smp->plugin = bstrdup(obs_source_get_owner_mod_name(source));
		smp->plugin_slot = plugin_slot(smp->plugin);
		HASH_ADD_PTR(hm_samples, key, smp);
	} else {
		/* Advance index here since tick happens first and only once
		 * at the start of each frame. */
		smp->frame_idx = (uint8_t)((smp->frame_idx + 1) % FRAME_BUFFER_SIZE);
	}

	smp->frames[smp->frame_idx]->tick = delta;
}

uint64_t source_profiler_source_render_begin(gs_timer_t **timer)
{
	if (!sp_enabled)
		return 0;

	if (gpu_enabled) {
		*timer = gs_timer_create();
		gs_timer_begin(*timer);
	} else {
		*timer = NULL;
	}

	const uint64_t children = 0;
	da_push_back(render_stack, &children);
	return os_gettime_ns();
}

void source_profiler_source_render_end(obs_source_t *source, uint64_t start, gs_timer_t *timer)
{
	if (!sp_enabled)
		return;
	if (timer)
		gs_timer_end(timer);

	const uint64_t delta = os_gettime_ns() - start;

	uint64_t children = 0;
	if (render_stack.num) {
		children = render_stack.array[render_stack.num - 1];
		da_pop_back(render_stack);
	}
	if (render_stack.num)
		render_stack.array[render_stack.num - 1] += delta;
	const uint64_t own = delta > children ? delta - children : 0;

	struct source_samples *smp;
	HASH_FIND_PTR(hm_samples, &source, smp);

	if (smp) {
		da_push_back(smp->frames[smp->frame_idx]->render_cpu, &delta);
		da_push_back(smp->frames[smp->frame_idx]->render_self, &own);
		if (timer) {
			da_push_back(smp->frames[smp->frame_idx]->render_timers, &timer);
		}
	} else if (timer) {
		gs_timer_destroy(timer);
	}
}

static void task_delete_source(void *key)
{
	struct source_samples *smp;
	HASH_FIND_PTR(hm_samples, &key, smp);
	if (smp) {
		HASH_DEL(hm_samples, smp);
		source_samples_destroy(smp);
	}

	pthread_rwlock_rdlock(&hm_rwlock);
	struct profiler_entry *ent = NULL;
	HASH_FIND_PTR(hm_entries, &key, ent);
	if (ent) {
		HASH_DEL(hm_entries, ent);
		entry_destroy(ent);
	}
	pthread_rwlock_unlock(&hm_rwlock);
}

void source_profiler_remove_source(obs_source_t *source)
{
	if (!sp_enabled)
		return;
	/* Schedule deletion task on graphics thread */
	obs_queue_task(OBS_TASK_GRAPHICS, task_delete_source, source, false);
}

static inline void calculate_tick(struct profiler_entry *ent, struct profiler_result *result)
{
	size_t idx = 0;
	uint64_t sum = 0;

	for (; idx < ent->tick.num; idx++) {
		const uint64_t delta = ent->tick.array[idx];
		if (delta > result->tick_max)
			result->tick_max = delta;

		sum += delta;
	}

	if (idx)
		result->tick_avg = sum / idx;
}

static inline void calculate_render(struct profiler_entry *ent, struct profiler_result *result)
{
	size_t idx;
	uint64_t sum = 0, sum_sum = 0;

	for (idx = 0; idx < ent->render_cpu.num; idx++) {
		const uint64_t delta = ent->render_cpu.array[idx];
		if (delta > result->render_max)
			result->render_max = delta;

		sum += delta;
		sum_sum += ent->render_cpu_sum.array[idx];
	}

	if (idx) {
		result->render_avg = sum / idx;
		result->render_sum = sum_sum / idx;
	}

	if (!gpu_enabled)
		return;

	sum = sum_sum = 0;
	for (idx = 0; idx < ent->render_gpu.num; idx++) {
		const uint64_t delta = ent->render_gpu.array[idx];
		if (delta > result->render_gpu_max)
			result->render_gpu_max = delta;

		sum += delta;
		sum_sum += ent->render_gpu_sum.array[idx];
	}

	if (idx) {
		result->render_gpu_avg = sum / idx;
		result->render_gpu_sum = sum_sum / idx;
	}
}

static inline void calculate_fps(const struct ucirclebuf *frames, double *avg, uint64_t *best, uint64_t *worst)
{
	uint64_t deltas = 0, delta_sum = 0, best_delta = 0, worst_delta = 0;

	for (size_t idx = 0; idx < frames->num; idx++) {
		const uint64_t ts = frames->array[idx];
		if (!ts)
			break;

		size_t prev_idx = idx ? idx - 1 : frames->num - 1;
		const uint64_t prev_ts = frames->array[prev_idx];
		if (!prev_ts || prev_ts >= ts)
			continue;

		uint64_t delta = (ts - prev_ts);
		if (delta < best_delta || !best_delta)
			best_delta = delta;
		if (delta > worst_delta)
			worst_delta = delta;

		delta_sum += delta;
		deltas++;
	}

	if (deltas && delta_sum) {
		*avg = 1.0E9 / ((double)delta_sum / (double)deltas);
		*best = best_delta;
		*worst = worst_delta;
	}
}

bool source_profiler_fill_result(obs_source_t *source, struct profiler_result *result)
{
	if (!sp_enabled || !result)
		return false;

	memset(result, 0, sizeof(struct profiler_result));

	pthread_rwlock_rdlock(&hm_rwlock);

	struct profiler_entry *ent = NULL;
	HASH_FIND_PTR(hm_entries, &source, ent);
	if (ent) {
		calculate_tick(ent, result);
		calculate_render(ent, result);

		if (is_async_video_source(source)) {
			calculate_fps(&ent->async_frame_ts, &result->async_input, &result->async_input_best,
				      &result->async_input_worst);
			calculate_fps(&ent->async_rendered_ts, &result->async_rendered, &result->async_rendered_best,
				      &result->async_rendered_worst);
		}
	}

	pthread_rwlock_unlock(&hm_rwlock);

	return !!ent;
}

profiler_result_t *source_profiler_get_result(obs_source_t *source)
{
	profiler_result_t *ret = bmalloc(sizeof(profiler_result_t));
	if (!source_profiler_fill_result(source, ret)) {
		bfree(ret);
		return NULL;
	}
	return ret;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef FRAME_BUFFER_SIZE
#undef LATE_WINDOW_SECONDS
