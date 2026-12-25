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
	/* An async video source's frame queue counters after this frame's
	 * tick, with its last drawn frame's timestamp (#5992) */
	bool has_queue;
	struct obs_source_async_counters queue;
	uint64_t queue_drawn;
	/* A source with audio's audio counters after this frame's tick (#5996) */
	bool has_audio;
	struct obs_source_audio_counters audio;
	/* A filter with filter_audio's audio filter counters after this
	 * frame's tick (#6015) */
	bool has_audio_filter;
	struct obs_source_audio_filter_counters audio_filter;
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
	/* The frame queue counters of the last collected frame, or of the
	 * first tick: what the next collection takes its differences from
	 * (#5992) */
	bool has_queue_last;
	struct obs_source_async_counters queue_last;
	uint64_t queue_last_drawn;
	/* The audio counters of the last collected frame, or of the first
	 * tick (#5996) */
	bool has_audio_last;
	struct obs_source_audio_counters audio_last;
	/* The audio filter counters of the last collected frame, or of the
	 * first tick (#6015) */
	bool has_audio_filter_last;
	struct obs_source_audio_filter_counters audio_filter_last;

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

/* A render pass in progress, innermost last: the time of the passes that
 * ended inside it (#5890), and its entry in the frame's gpu_passes when it
 * has a GPU timer (#5957) */
#define NO_PASS SIZE_MAX
struct render_slot {
	uint64_t children;
	size_t pass;
};
static DARRAY(struct render_slot) render_stack;

/* A render pass with a GPU timer, in the frame it was drawn (#5957) */
struct gpu_pass {
	uintptr_t source;
	gs_timer_t *timer;
	/* The pass drawn around it in the same frame, or NO_PASS */
	size_t parent;
	/* Its timer may not be read: the pass did not end, or its timer was
	 * destroyed (a source without samples, a removed source) */
	bool dropped;
	/* Its timer in ns, read at collection */
	bool has_ns;
	uint64_t ns;
	/* The timers of the passes drawn directly inside it, and whether one
	 * of them has no value */
	uint64_t inner_ns;
	bool inner_missing;
};

/* The passes of the frame being drawn (pass_idx) and of the frame being
 * collected (#5957) */
static DARRAY(struct gpu_pass) gpu_passes[FRAME_BUFFER_SIZE];
static uint8_t pass_idx = 0;

/* The collected frame's GPU self time per source (#5957): the sum over its
 * passes; not valid when one of them has no value */
struct source_gpu {
	uintptr_t source;
	bool valid;
	uint64_t ns;
};
static DARRAY(struct source_gpu) gpu_sources;

/* One frame in ns, the limit of a late line (0 before reset_video), the
 * window in frames, and the collections so far (#5903) */
static uint64_t frame_interval = 0;
static uint64_t late_window = 0;
static uint64_t collected = 0;

/* GPU memory (#6087): bytes and resources live now (an active run) or at
 * the end; the highest live bytes; the creates and destroys */
struct gpu_total {
	uint64_t bytes;
	uint64_t peak_bytes;
	uint64_t resources;
	uint64_t creates;
	uint64_t destroys;
};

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
	/* GPU self time (#5957): the frames with a value, their sum and the
	 * highest one */
	uint64_t gpu_frames;
	uint64_t gpu_sum;
	uint64_t gpu_max;
	/* The frame queue (#5992): an async video source was collected, its
	 * highest queue, and the dropped and refused frames */
	bool has_queue;
	uint64_t queue_max;
	uint64_t queue_dropped;
	uint64_t queue_refused;
	/* The audio queue (#5996), in ns: a source with audio was collected,
	 * its highest buffered audio, and the buffering added, the audio
	 * dropped and the restarts */
	bool has_audio;
	uint64_t audio_queued_max;
	uint64_t audio_buffering;
	uint64_t audio_dropped;
	uint64_t audio_restarts;
	/* The audio filter time (#6015): a filter with filter_audio was
	 * collected, the ns and the calls summed, the slowest call */
	bool has_audio_filter;
	uint64_t audio_filter_ns;
	uint64_t audio_filter_calls;
	uint64_t audio_filter_max_ns;
	/* The time in its encoders' encode calls (#6046): an encoder had
	 * calls, the ns and the calls summed, the slowest call */
	bool has_encode;
	uint64_t encode_ns;
	uint64_t encode_calls;
	uint64_t encode_max_ns;
	/* The time in its outputs' data calls (#6057), as the encoder time */
	bool has_output;
	uint64_t output_ns;
	uint64_t output_calls;
	uint64_t output_max_ns;
	/* The time in its objects' update and get_properties calls (#6085):
	 * the ns and the calls summed, the slowest call; a callback with
	 * calls has fields */
	uint64_t update_ns;
	uint64_t update_calls;
	uint64_t update_max_ns;
	uint64_t properties_ns;
	uint64_t properties_calls;
	uint64_t properties_max_ns;
	/* The GPU memory of its sources, or of libobs for core (#6087) */
	bool has_gpu_memory;
	struct gpu_total gpu_memory;
	/* A sample of the plugin was collected, one of its encoders or
	 * outputs had calls, or one of its objects had a settings call: it
	 * gets a line */
	bool seen;
	/* The sums of the frame being collected */
	uint64_t frame_render;
	bool frame_late;
	uint64_t frame_gpu;
	bool frame_any;
	bool frame_gpu_missing;
};

/* A set of plugin totals: the session's (#5936) and a run's (#5939) */
struct totals_set {
	DARRAY(struct plugin_total) slots;
	uint64_t frames;
};

static struct totals_set session_totals;
static void plugin_totals_write(void);

/* A source's totals in a run (#5939), with the name it was profiled with */
struct run_source {
	char *name;
	char *plugin;
	uint64_t render_sum;
	uint64_t render_max;
	uint64_t tick_sum;
	uint64_t late_frames;
	/* GPU self time (#5957), as in plugin_total */
	uint64_t gpu_frames;
	uint64_t gpu_sum;
	uint64_t gpu_max;
	/* The frame queue (#5992): the frames it was collected in, the queued
	 * frames summed and the highest, and the frames output, drawn, dropped
	 * and refused */
	bool has_queue;
	uint64_t queue_frames;
	uint64_t queue_sum;
	uint64_t queue_max;
	uint64_t queue_received;
	uint64_t queue_rendered;
	uint64_t queue_dropped;
	uint64_t queue_refused;
	/* The audio queue (#5996), in ns: the frames it was collected in, the
	 * buffered audio summed and the highest, and the rest as in
	 * plugin_total */
	bool has_audio;
	uint64_t audio_frames;
	uint64_t audio_queued_sum;
	uint64_t audio_queued_max;
	uint64_t audio_buffering;
	uint64_t audio_dropped;
	uint64_t audio_restarts;
	/* The audio filter time (#6015), as in plugin_total */
	bool has_audio_filter;
	uint64_t audio_filter_ns;
	uint64_t audio_filter_calls;
	uint64_t audio_filter_max_ns;
	/* The source was removed during the run */
	bool removed;
};

/* The run slot of each source that has samples and is not removed */
struct run_handle {
	uintptr_t key;
	size_t idx;
	UT_hash_handle hh;
};

/* The active or last run (#5939). Other threads start, stop and read it,
 * so it is under run_mutex. */
static pthread_mutex_t run_mutex = PTHREAD_MUTEX_INITIALIZER;
static bool run_is_active = false;
static bool run_with_gpu = false;
/* Profiled frames that end a timed run; 0 runs until stopped */
static uint64_t run_target = 0;
/* The frame rate at the run's start, for the fps of a frame queue (#5992) */
static uint64_t run_fps_num = 0;
static uint64_t run_fps_den = 0;
static struct totals_set run_totals;
static DARRAY(struct run_source) run_sources;
static struct run_handle *run_handles = NULL;

/* A list of objects whose calls the profiler counts: encoders (#6046) and
 * outputs (#6057). The kind picks the plugin total the calls add to. */
enum call_kind {
	CALL_ENCODER,
	CALL_OUTPUT,
};

/* An object as obs_encoder_profiler_enum() or obs_output_profiler_enum()
 * reported it at this collection, its strings copied: the list is read
 * before any lock. flag is the kind's flag (an encoder: video; an output:
 * encoded). */
struct call_item {
	uint64_t serial;
	struct dstr name;
	struct dstr plugin;
	bool has_plugin;
	bool flag;
	uint32_t ns;
	uint32_t calls;
	uint32_t max_ns;
};

/* An object as the profiler knows it: its label and flag from the
 * collection that first saw it, its plugin's slot, its totals at the last
 * read, and the collection that last saw it. */
struct call_state {
	uint64_t serial;
	char *name;
	char *plugin;
	bool flag;
	size_t plugin_slot;
	uint32_t last_ns;
	uint32_t last_calls;
	uint64_t seen;
	UT_hash_handle hh;
};

/* An object with calls in a run, with the name and plugin it had when the
 * run first saw a call */
struct run_call {
	char *name;
	char *plugin;
	bool flag;
	uint64_t ns;
	uint64_t calls;
	uint64_t max_ns;
	/* The object was destroyed during the run */
	bool removed;
};

/* The run row of each object that is not destroyed, by serial number */
struct run_call_handle {
	uint64_t serial;
	size_t idx;
	UT_hash_handle hh;
};

/* One list: the collection's read (kept so a collection allocates only when
 * the list grows; only the collection uses it), the states, and the run's
 * rows (under run_mutex) */
struct call_list {
	enum call_kind kind;
	DARRAY(struct call_item) items;
	size_t num;
	struct call_state *states;
	DARRAY(struct run_call) run_rows;
	struct run_call_handle *run_handles;
};

static struct call_list encoder_calls = {.kind = CALL_ENCODER};
static struct call_list output_calls = {.kind = CALL_OUTPUT};

/* One settings callback's calls (#6085): the ns summed, the calls, the
 * slowest call */
struct settings_time {
	uint64_t ns;
	uint64_t calls;
	uint64_t max_ns;
};

/* A plugin's settings calls (#6085). They come from any thread, so they are
 * kept apart from the collection's totals (the video thread's), under
 * run_mutex, and merged into the plugin lists when those are written. */
struct settings_plugin {
	char *plugin;
	struct settings_time update;
	struct settings_time properties;
};

/* An object with settings calls in a run (#6085), by kind, name and plugin */
struct run_settings {
	enum source_profiler_settings_object object;
	char *name;
	char *plugin;
	struct settings_time update;
	struct settings_time properties;
};

/* The session's and the run's plugins, and the run's objects, under
 * run_mutex */
static DARRAY(struct settings_plugin) settings_session;
static DARRAY(struct settings_plugin) settings_run;
static DARRAY(struct run_settings) run_settings_rows;
static void run_clear(void);
static void call_states_clear(struct call_list *list);
static void call_items_free(struct call_list *list);
static void run_log_ended(const char *how, uint64_t frames);
static void gpu_clear(void);

/* What the setting asks for (source_profiler_enable and _gpu_enable), and
 * what an active run asks for (#5939). The profiler is on while either
 * asks. */
static volatile bool setting_enable = false;
static volatile bool setting_gpu = false;
static volatile bool run_active = false;
static volatile bool run_gpu = false;
/* The frame rate of the last reset_video, for a timed run */
static uint32_t video_fps_num = 0;
static uint32_t video_fps_den = 0;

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
	for (size_t i = 0; i < FRAME_BUFFER_SIZE; i++)
		da_free(gpu_passes[i]);
	da_free(gpu_sources);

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

	/* A new start reads each encoder's and output's counters as its start
	 * (#6046, #6057) */
	call_states_clear(&encoder_calls);
	call_items_free(&encoder_calls);
	call_states_clear(&output_calls);
	call_items_free(&output_calls);

	reset_gpu_timers();
}

/* At obs_shutdown(), while the graphics context still exists (#5892): the
 * plugin totals block (#5936), then everything is freed. */
void source_profiler_free(void)
{
	pthread_mutex_lock(&run_mutex);
	const bool was_active = run_is_active;
	const uint64_t frames = run_totals.frames;
	pthread_mutex_unlock(&run_mutex);
	if (was_active)
		run_log_ended("stopped at shutdown", frames);
	plugin_totals_write();
	gpu_clear();
	/* A run ends, and its strings are freed (#5939) */
	pthread_mutex_lock(&run_mutex);
	run_clear();
	run_is_active = false;
	run_with_gpu = false;
	run_target = 0;
	run_fps_num = run_fps_den = 0;
	pthread_mutex_unlock(&run_mutex);
	setting_enable = setting_gpu = run_active = run_gpu = false;
	sp_enabled = false;
	gpu_enabled = false;
	enable_next = false;
	gpu_enable_next = false;
	profiler_shutdown();
}

static void update_next(void);

void source_profiler_enable(bool enable)
{
	setting_enable = enable;
	update_next();
}

void source_profiler_gpu_enable(bool enable)
{
	setting_gpu = enable && setting_enable;
	update_next();
}

void source_profiler_reset_video(struct obs_video_info *ovi)
{
	double fps = ceil((double)ovi->fps_num / (double)ovi->fps_den);
	profiler_samples = (uint64_t)(fps * 5);
	video_fps_num = ovi->fps_num;
	video_fps_den = ovi->fps_den;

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

bool source_profiler_measures_filters(void)
{
	return os_atomic_load_bool(&enable_next);
}

static void settings_time_add(struct settings_time *time, uint64_t ns)
{
	time->ns += ns;
	time->calls++;
	if (ns > time->max_ns)
		time->max_ns = ns;
}

/* The plugin's entry in a list of settings_plugin, created at its first
 * call (#6085) */
static struct settings_plugin *settings_plugin_slot(void *plugins_darray, const char *plugin)
{
	DARRAY(struct settings_plugin) *plugins = plugins_darray;
	for (size_t i = 0; i < plugins->num; i++) {
		if (strcmp(plugins->array[i].plugin, plugin) == 0)
			return &plugins->array[i];
	}
	struct settings_plugin *slot = da_push_back_new(*plugins);
	slot->plugin = bstrdup(plugin);
	return slot;
}

/* One update or get_properties call of an object took ns (#6085). While the
 * profiler measures, it goes to the plugin's session totals and to the
 * active run. Any thread. */
void source_profiler_settings_call(enum source_profiler_settings_call call, enum source_profiler_settings_object object,
				   const char *name, const char *plugin, uint64_t ns)
{
	if (!source_profiler_measures_filters())
		return;
	const char *mod = plugin ? plugin : "core";
	const char *label = name ? name : "";
	const bool update = call == SOURCE_PROFILER_SETTINGS_UPDATE;

	pthread_mutex_lock(&run_mutex);
	struct settings_plugin *total = settings_plugin_slot(&settings_session, mod);
	settings_time_add(update ? &total->update : &total->properties, ns);
	if (run_is_active) {
		total = settings_plugin_slot(&settings_run, mod);
		settings_time_add(update ? &total->update : &total->properties, ns);
		struct run_settings *row = NULL;
		for (size_t i = 0; i < run_settings_rows.num && !row; i++) {
			struct run_settings *r = &run_settings_rows.array[i];
			if (r->object == object && strcmp(r->name, label) == 0 && strcmp(r->plugin, mod) == 0)
				row = r;
		}
		if (!row) {
			row = da_push_back_new(run_settings_rows);
			row->object = object;
			row->name = bstrdup(label);
			row->plugin = bstrdup(mod);
		}
		settings_time_add(update ? &row->update : &row->properties, ns);
	}
	pthread_mutex_unlock(&run_mutex);
}

/* GPU memory (#6087). The table of live GPU resources runs from startup to
 * source_profiler_free(): each resource's owner (a source, or libobs as
 * core) and size, each owner's and plugin's live value, the session's
 * totals and a run's. In its own lock: gs_* creates and destroys come from
 * any thread and never wait on the collection. */
struct gpu_live {
	uint64_t bytes;
	uint64_t resources;
};

/* The source (or libobs, is_source false) that made GPU resources. It stays
 * while it has live resources, also after the source is gone. Owner 0 is
 * libobs. */
struct gpu_owner {
	uint64_t id;
	bool is_source;
	char *name;
	char *plugin;
	struct gpu_live live;
	bool gone;
	UT_hash_handle hh;
};

struct gpu_resource {
	uintptr_t key;
	uint64_t owner;
	uint64_t bytes;
	UT_hash_handle hh;
};

/* The owner of each source that is alive */
struct gpu_source {
	uintptr_t key;
	uint64_t owner;
	UT_hash_handle hh;
};

/* A plugin's live value, session totals and run totals */
struct gpu_plugin {
	char *plugin;
	struct gpu_live live;
	bool has_session;
	struct gpu_total session;
	bool has_run;
	struct gpu_total run;
};

/* A source's row in a run */
struct gpu_run_row {
	uint64_t owner;
	char *name;
	char *plugin;
	struct gpu_total total;
	bool removed;
};

#define GPU_CORE_OWNER 0

static pthread_mutex_t gpu_mutex = PTHREAD_MUTEX_INITIALIZER;
static struct gpu_owner *gpu_owners = NULL;
static struct gpu_resource *gpu_resources = NULL;
static struct gpu_source *gpu_sources_alive = NULL;
static uint64_t gpu_next_owner = GPU_CORE_OWNER + 1;
static DARRAY(struct gpu_plugin) gpu_plugins;
static bool gpu_run_is_active = false;
static DARRAY(struct gpu_run_row) gpu_run_rows;

static void gpu_live_add(struct gpu_live *live, uint64_t bytes, bool created)
{
	if (created) {
		live->bytes = bytes > UINT64_MAX - live->bytes ? UINT64_MAX : live->bytes + bytes;
		if (live->resources != UINT64_MAX)
			live->resources++;
	} else {
		live->bytes = bytes > live->bytes ? 0 : live->bytes - bytes;
		if (live->resources)
			live->resources--;
	}
}

/* A total that starts from a live value: no calls yet */
static struct gpu_total gpu_total_start(struct gpu_live live)
{
	return (struct gpu_total){.bytes = live.bytes, .peak_bytes = live.bytes, .resources = live.resources};
}

/* Moves a total to the live value after one create or destroy */
static void gpu_total_change(struct gpu_total *total, struct gpu_live live, bool created)
{
	total->bytes = live.bytes;
	total->resources = live.resources;
	if (live.bytes > total->peak_bytes)
		total->peak_bytes = live.bytes;
	if (created) {
		if (total->creates != UINT64_MAX)
			total->creates++;
	} else if (total->destroys != UINT64_MAX) {
		total->destroys++;
	}
}

static struct gpu_plugin *gpu_plugin_slot(const char *plugin)
{
	for (size_t i = 0; i < gpu_plugins.num; i++) {
		if (strcmp(gpu_plugins.array[i].plugin, plugin) == 0)
			return &gpu_plugins.array[i];
	}
	struct gpu_plugin *slot = da_push_back_new(gpu_plugins);
	slot->plugin = bstrdup(plugin);
	return slot;
}

static struct gpu_owner *gpu_owner_find(uint64_t id)
{
	struct gpu_owner *owner = NULL;
	HASH_FIND(hh, gpu_owners, &id, sizeof(id), owner);
	return owner;
}

/* The owner of a create: the source's, made at its first resource */
static struct gpu_owner *gpu_owner_for(const void *source, const char *name, const char *plugin)
{
	if (!source) {
		struct gpu_owner *core = gpu_owner_find(GPU_CORE_OWNER);
		if (!core) {
			core = bzalloc(sizeof(*core));
			core->id = GPU_CORE_OWNER;
			core->name = bstrdup("");
			core->plugin = bstrdup("core");
			HASH_ADD(hh, gpu_owners, id, sizeof(core->id), core);
		}
		return core;
	}
	const uintptr_t key = (uintptr_t)source;
	struct gpu_source *alive = NULL;
	HASH_FIND(hh, gpu_sources_alive, &key, sizeof(key), alive);
	if (alive)
		return gpu_owner_find(alive->owner);

	struct gpu_owner *owner = bzalloc(sizeof(*owner));
	owner->id = gpu_next_owner++;
	if (gpu_next_owner == GPU_CORE_OWNER)
		gpu_next_owner++;
	owner->is_source = true;
	owner->name = bstrdup(name ? name : "");
	owner->plugin = bstrdup(plugin ? plugin : "core");
	HASH_ADD(hh, gpu_owners, id, sizeof(owner->id), owner);
	alive = bzalloc(sizeof(*alive));
	alive->key = key;
	alive->owner = owner->id;
	HASH_ADD(hh, gpu_sources_alive, key, sizeof(alive->key), alive);
	return owner;
}

static void gpu_owner_free(struct gpu_owner *owner)
{
	HASH_DEL(gpu_owners, owner);
	bfree(owner->name);
	bfree(owner->plugin);
	bfree(owner);
}

/* Forgets a gone owner without live resources */
static void gpu_owner_drop_if_done(struct gpu_owner *owner)
{
	if (owner && owner->gone && !owner->live.resources)
		gpu_owner_free(owner);
}

/* One create or destroy of bytes for an owner: its live value, its
 * plugin's, the session totals and the run, under gpu_mutex */
static void gpu_change(struct gpu_owner *owner, uint64_t bytes, bool created)
{
	gpu_live_add(&owner->live, bytes, created);
	struct gpu_plugin *plugin = gpu_plugin_slot(owner->plugin);
	gpu_live_add(&plugin->live, bytes, created);
	plugin->has_session = true;
	gpu_total_change(&plugin->session, plugin->live, created);
	if (!gpu_run_is_active)
		return;
	plugin->has_run = true;
	gpu_total_change(&plugin->run, plugin->live, created);
	if (!owner->is_source)
		return;
	struct gpu_run_row *row = NULL;
	for (size_t i = 0; i < gpu_run_rows.num && !row; i++) {
		if (gpu_run_rows.array[i].owner == owner->id)
			row = &gpu_run_rows.array[i];
	}
	if (!row) {
		row = da_push_back_new(gpu_run_rows);
		row->owner = owner->id;
		row->name = bstrdup(owner->name);
		row->plugin = bstrdup(owner->plugin);
		row->removed = owner->gone;
	}
	gpu_total_change(&row->total, owner->live, created);
}

static void gpu_destroy_locked(uintptr_t key)
{
	struct gpu_resource *resource = NULL;
	HASH_FIND(hh, gpu_resources, &key, sizeof(key), resource);
	if (!resource)
		return;
	HASH_DEL(gpu_resources, resource);
	struct gpu_owner *owner = gpu_owner_find(resource->owner);
	if (owner) {
		gpu_change(owner, resource->bytes, false);
		gpu_owner_drop_if_done(owner);
	}
	bfree(resource);
}

/* libobs made the GPU resource `resource` of `bytes` for the source `owner`
 * (named `name`, of the plugin `plugin`), or for itself with `owner` NULL.
 * Always counted, so a run sees the resources made before it; a resource
 * that is still live (its destroy was missed) is replaced. Any thread. */
void source_profiler_gpu_create(const void *resource, const void *owner, const char *name, const char *plugin,
				uint64_t bytes)
{
	const uintptr_t key = (uintptr_t)resource;
	pthread_mutex_lock(&gpu_mutex);
	gpu_destroy_locked(key);
	struct gpu_owner *o = gpu_owner_for(owner, name, plugin);
	struct gpu_resource *r = bzalloc(sizeof(*r));
	r->key = key;
	r->owner = o->id;
	r->bytes = bytes;
	HASH_ADD(hh, gpu_resources, key, sizeof(r->key), r);
	gpu_change(o, bytes, true);
	pthread_mutex_unlock(&gpu_mutex);
}

/* libobs destroyed `resource`: credited to its owner at create. An unknown
 * resource is ignored. Any thread. */
void source_profiler_gpu_destroy(const void *resource)
{
	pthread_mutex_lock(&gpu_mutex);
	gpu_destroy_locked((uintptr_t)resource);
	pthread_mutex_unlock(&gpu_mutex);
}

/* The source is destroyed: its live resources stay with it, marked removed
 * (a leak), and a new source at the same address is a new owner. */
void source_profiler_gpu_owner_gone(const void *source)
{
	const uintptr_t key = (uintptr_t)source;
	pthread_mutex_lock(&gpu_mutex);
	struct gpu_source *alive = NULL;
	HASH_FIND(hh, gpu_sources_alive, &key, sizeof(key), alive);
	if (alive) {
		const uint64_t id = alive->owner;
		HASH_DEL(gpu_sources_alive, alive);
		bfree(alive);
		struct gpu_owner *owner = gpu_owner_find(id);
		if (owner)
			owner->gone = true;
		for (size_t i = 0; i < gpu_run_rows.num; i++) {
			if (gpu_run_rows.array[i].owner == id)
				gpu_run_rows.array[i].removed = true;
		}
		gpu_owner_drop_if_done(owner);
	}
	pthread_mutex_unlock(&gpu_mutex);
}

/* The run's rows and plugin totals, under gpu_mutex */
static void gpu_run_clear(void)
{
	for (size_t i = 0; i < gpu_run_rows.num; i++) {
		bfree(gpu_run_rows.array[i].name);
		bfree(gpu_run_rows.array[i].plugin);
	}
	da_free(gpu_run_rows);
	for (size_t i = 0; i < gpu_plugins.num; i++) {
		gpu_plugins.array[i].has_run = false;
		memset(&gpu_plugins.array[i].run, 0, sizeof(gpu_plugins.array[i].run));
	}
}

/* A run starts from what is live now */
static void gpu_run_start(void)
{
	pthread_mutex_lock(&gpu_mutex);
	gpu_run_clear();
	gpu_run_is_active = true;
	struct gpu_owner *owner, *tmp;
	HASH_ITER (hh, gpu_owners, owner, tmp) {
		if (!owner->is_source || !owner->live.resources)
			continue;
		struct gpu_run_row *row = da_push_back_new(gpu_run_rows);
		row->owner = owner->id;
		row->name = bstrdup(owner->name);
		row->plugin = bstrdup(owner->plugin);
		row->total = gpu_total_start(owner->live);
		row->removed = owner->gone;
	}
	for (size_t i = 0; i < gpu_plugins.num; i++) {
		struct gpu_plugin *plugin = &gpu_plugins.array[i];
		if (!plugin->live.resources)
			continue;
		plugin->has_run = true;
		plugin->run = gpu_total_start(plugin->live);
	}
	pthread_mutex_unlock(&gpu_mutex);
}

static void gpu_run_end(void)
{
	pthread_mutex_lock(&gpu_mutex);
	gpu_run_is_active = false;
	pthread_mutex_unlock(&gpu_mutex);
}

/* Everything: the table, the owners, the plugins and the run, at
 * source_profiler_free() (libobs frees its own resources later in
 * shutdown; the next startup starts a new table) */
static void gpu_clear(void)
{
	pthread_mutex_lock(&gpu_mutex);
	gpu_run_clear();
	gpu_run_is_active = false;
	struct gpu_resource *resource, *rtmp;
	HASH_ITER (hh, gpu_resources, resource, rtmp) {
		HASH_DEL(gpu_resources, resource);
		bfree(resource);
	}
	struct gpu_source *alive, *atmp;
	HASH_ITER (hh, gpu_sources_alive, alive, atmp) {
		HASH_DEL(gpu_sources_alive, alive);
		bfree(alive);
	}
	struct gpu_owner *owner, *otmp;
	HASH_ITER (hh, gpu_owners, owner, otmp) {
		gpu_owner_free(owner);
	}
	for (size_t i = 0; i < gpu_plugins.num; i++)
		bfree(gpu_plugins.array[i].plugin);
	da_free(gpu_plugins);
	gpu_next_owner = GPU_CORE_OWNER + 1;
	pthread_mutex_unlock(&gpu_mutex);
}

/* A merged set's slots with the GPU memory of each plugin (#6087), the
 * session's or the run's, under gpu_mutex: a plugin with GPU memory is
 * seen, also without sources. The slots borrow the strings. */
static void gpu_merge(struct totals_set *out, bool run)
{
	for (size_t i = 0; i < gpu_plugins.num; i++) {
		const struct gpu_plugin *gpu = &gpu_plugins.array[i];
		if (run ? !gpu->has_run : !gpu->has_session)
			continue;
		struct plugin_total *total = NULL;
		for (size_t j = 0; j < out->slots.num && !total; j++) {
			if (out->slots.array[j].seen && strcmp(out->slots.array[j].plugin, gpu->plugin) == 0)
				total = &out->slots.array[j];
		}
		if (!total) {
			total = da_push_back_new(out->slots);
			total->plugin = gpu->plugin;
		}
		total->seen = true;
		total->has_gpu_memory = true;
		total->gpu_memory = run ? gpu->run : gpu->session;
	}
}

/* Highest peak first, then by name and plugin */
static bool gpu_run_row_before(const struct gpu_run_row *a, const struct gpu_run_row *b)
{
	if (a->total.peak_bytes != b->total.peak_bytes)
		return a->total.peak_bytes > b->total.peak_bytes;
	const int name = strcmp(a->name, b->name);
	if (name)
		return name < 0;
	return strcmp(a->plugin, b->plugin) < 0;
}

void source_profiler_frame_begin(void)
{
	if (!sp_enabled && enable_next)
		sp_enabled = true;

	/* A pass that never ended must not charge the next frame */
	da_clear(render_stack);
	pass_idx = (uint8_t)((pass_idx + 1) % FRAME_BUFFER_SIZE);
	da_clear(gpu_passes[pass_idx]);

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

/* An input source with its own audio, not a scene or a transition that
 * mixes others' (#5996), nor a filter, whose audio waits in its source's
 * buffer (#6015) */
static inline bool is_audio_input_source(const struct obs_source *source)
{
	const uint32_t flags = source->info.output_flags;
	return source->info.type == OBS_SOURCE_TYPE_INPUT && (flags & OBS_SOURCE_AUDIO) != 0 &&
	       (flags & OBS_SOURCE_COMPOSITE) == 0;
}

/* The audio output's sample rate, 0 without one (#5996) */
static inline uint32_t audio_sample_rate(void)
{
	audio_t *audio = obs_get_audio();
	return audio ? audio_output_get_sample_rate(audio) : 0;
}

/* The slot of a source's plugin, found once when its samples are created,
 * so a collection allocates nothing (#5936). */
static size_t plugin_slot(const char *plugin)
{
	const char *name = plugin ? plugin : "core";
	for (size_t i = 0; i < session_totals.slots.num; i++) {
		if (strcmp(session_totals.slots.array[i].plugin, name) == 0)
			return i;
	}
	struct plugin_total *total = da_push_back_new(session_totals.slots);
	total->plugin = bstrdup(name);
	return session_totals.slots.num - 1;
}

/* The same values and limit as the late line */
static inline bool is_late(const uint64_t times[2])
{
	return frame_interval && (times[0] > frame_interval || times[1] > frame_interval);
}

static void plugin_totals_add(struct totals_set *set, size_t slot, const uint64_t times[2], bool late, bool has_gpu,
			      uint64_t gpu)
{
	if (slot >= set->slots.num)
		return;
	struct plugin_total *total = &set->slots.array[slot];
	total->seen = true;
	total->frame_any = true;
	total->tick_sum += times[0];
	total->render_sum += times[1];
	total->frame_render += times[1];
	if (late)
		total->frame_late = true;
	if (has_gpu)
		total->frame_gpu += gpu;
	else
		total->frame_gpu_missing = true;
}

/* One collected frame of an async video source's frame queue (#5992): the
 * frames queued, and the frames output, drawn, dropped and refused since
 * the frame before. */
struct queue_frame {
	uint64_t queued;
	uint64_t received;
	uint64_t rendered;
	uint64_t dropped;
	uint64_t refused;
};

/* The queue frame of a collected sample: the differences to the last one,
 * which it then replaces. The totals wrap at 2^32. False for a source
 * without a frame queue. */
static bool queue_frame_take(struct source_samples *smps, const struct frame_sample *smp, struct queue_frame *out)
{
	if (!smp->has_queue)
		return false;
	const struct obs_source_async_counters now = smp->queue;
	const struct obs_source_async_counters before = smps->has_queue_last ? smps->queue_last : now;
	const uint64_t drawn_before = smps->has_queue_last ? smps->queue_last_drawn : smp->queue_drawn;
	out->queued = now.queued;
	out->received = (uint32_t)(now.received - before.received);
	out->rendered = smp->queue_drawn != drawn_before;
	out->dropped = (uint32_t)(now.dropped - before.dropped);
	out->refused = (uint32_t)(now.refused - before.refused);
	smps->has_queue_last = true;
	smps->queue_last = now;
	smps->queue_last_drawn = smp->queue_drawn;
	return true;
}

/* One collected frame of a source's audio queue (#5996), in ns: the audio
 * buffered, and the buffering added, the audio dropped and the restarts
 * since the frame before. */
struct audio_frame {
	uint64_t queued;
	uint64_t buffering;
	uint64_t dropped;
	uint64_t restarts;
};

/* The audio frame of a collected sample: the differences to the last one,
 * which it then replaces, at the sample rate. The totals wrap at 2^32.
 * False for a source without audio. */
static bool audio_frame_take(struct source_samples *smps, const struct frame_sample *smp, struct audio_frame *out)
{
	if (!smp->has_audio)
		return false;
	const struct obs_source_audio_counters now = smp->audio;
	const struct obs_source_audio_counters before = smps->has_audio_last ? smps->audio_last : now;
	const uint64_t rate = now.sample_rate;
	out->queued = util_mul_div64(now.queued, 1000000000ULL, rate);
	out->buffering = (uint64_t)(uint32_t)(now.buffering_ms - before.buffering_ms) * 1000000ULL;
	out->dropped = util_mul_div64((uint32_t)(now.dropped - before.dropped), 1000000000ULL, rate);
	out->restarts = (uint32_t)(now.restarts - before.restarts);
	smps->has_audio_last = true;
	smps->audio_last = now;
	return true;
}

/* A plugin's audio queue: the highest buffered audio, the rest summed */
static void plugin_totals_add_audio(struct totals_set *set, size_t slot, const struct audio_frame *audio)
{
	if (!audio || slot >= set->slots.num)
		return;
	struct plugin_total *total = &set->slots.array[slot];
	total->has_audio = true;
	if (audio->queued > total->audio_queued_max)
		total->audio_queued_max = audio->queued;
	total->audio_buffering += audio->buffering;
	total->audio_dropped += audio->dropped;
	total->audio_restarts += audio->restarts;
}

/* One collected frame of a filter's audio filter time (#6015): the ns and
 * the calls since the frame before, and the slowest call since the read
 * before. */
struct audio_filter_frame {
	uint64_t ns;
	uint64_t calls;
	uint64_t max_ns;
};

/* The audio filter frame of a collected sample: the differences to the last
 * one, which it then replaces. The totals wrap at 2^32. False for a source
 * that is not a filter with filter_audio. */
static bool audio_filter_frame_take(struct source_samples *smps, const struct frame_sample *smp,
				    struct audio_filter_frame *out)
{
	if (!smp->has_audio_filter)
		return false;
	const struct obs_source_audio_filter_counters now = smp->audio_filter;
	const struct obs_source_audio_filter_counters before = smps->has_audio_filter_last ? smps->audio_filter_last
											   : now;
	out->ns = (uint32_t)(now.ns - before.ns);
	out->calls = (uint32_t)(now.calls - before.calls);
	out->max_ns = now.max_ns;
	smps->has_audio_filter_last = true;
	smps->audio_filter_last = now;
	return true;
}

/* A plugin's audio filter time: the ns and the calls summed, the slowest call */
static void plugin_totals_add_audio_filter(struct totals_set *set, size_t slot, const struct audio_filter_frame *filter)
{
	if (!filter || slot >= set->slots.num)
		return;
	struct plugin_total *total = &set->slots.array[slot];
	total->has_audio_filter = true;
	total->audio_filter_ns += filter->ns;
	total->audio_filter_calls += filter->calls;
	if (filter->max_ns > total->audio_filter_max_ns)
		total->audio_filter_max_ns = filter->max_ns;
}

/* A plugin's frame queue: the highest queue, the dropped and refused frames */
static void plugin_totals_add_queue(struct totals_set *set, size_t slot, const struct queue_frame *queue)
{
	if (!queue || slot >= set->slots.num)
		return;
	struct plugin_total *total = &set->slots.array[slot];
	total->has_queue = true;
	if (queue->queued > total->queue_max)
		total->queue_max = queue->queued;
	total->queue_dropped += queue->dropped;
	total->queue_refused += queue->refused;
}

static void plugin_totals_end_frame(struct totals_set *set, bool collected_any)
{
	if (collected_any)
		set->frames++;
	for (size_t i = 0; i < set->slots.num; i++) {
		struct plugin_total *total = &set->slots.array[i];
		if (total->frame_render > total->render_max)
			total->render_max = total->frame_render;
		if (total->frame_late)
			total->late_frames++;
		if (total->frame_any && !total->frame_gpu_missing) {
			total->gpu_frames++;
			total->gpu_sum += total->frame_gpu;
			if (total->frame_gpu > total->gpu_max)
				total->gpu_max = total->frame_gpu;
		}
		total->frame_render = 0;
		total->frame_late = false;
		total->frame_gpu = 0;
		total->frame_any = false;
		total->frame_gpu_missing = false;
	}
}

static void totals_set_clear(struct totals_set *set)
{
	for (size_t i = 0; i < set->slots.num; i++)
		bfree(set->slots.array[i].plugin);
	da_free(set->slots);
	set->frames = 0;
}

/* A list of settings_plugin, freed (#6085) */
static void settings_plugins_free(void *plugins_darray)
{
	DARRAY(struct settings_plugin) *plugins = plugins_darray;
	for (size_t i = 0; i < plugins->num; i++)
		bfree(plugins->array[i].plugin);
	da_free(*plugins);
}

/* The run's data, under run_mutex */
static void run_clear(void)
{
	totals_set_clear(&run_totals);
	for (size_t i = 0; i < run_sources.num; i++) {
		bfree(run_sources.array[i].name);
		bfree(run_sources.array[i].plugin);
	}
	da_free(run_sources);
	struct run_handle *handle, *tmp;
	HASH_ITER (hh, run_handles, handle, tmp) {
		HASH_DEL(run_handles, handle);
		bfree(handle);
	}
	struct call_list *lists[] = {&encoder_calls, &output_calls};
	for (size_t l = 0; l < sizeof(lists) / sizeof(*lists); l++) {
		struct call_list *list = lists[l];
		for (size_t i = 0; i < list->run_rows.num; i++) {
			bfree(list->run_rows.array[i].name);
			bfree(list->run_rows.array[i].plugin);
		}
		da_free(list->run_rows);
		struct run_call_handle *call, *ctmp;
		HASH_ITER (hh, list->run_handles, call, ctmp) {
			HASH_DEL(list->run_handles, call);
			bfree(call);
		}
	}
	settings_plugins_free(&settings_run);
	for (size_t i = 0; i < run_settings_rows.num; i++) {
		bfree(run_settings_rows.array[i].name);
		bfree(run_settings_rows.array[i].plugin);
	}
	da_free(run_settings_rows);
}

/* The session totals and the run (the oracle's reset calls this too) */
static inline void plugin_totals_clear(void)
{
	totals_set_clear(&session_totals);
	pthread_mutex_lock(&run_mutex);
	settings_plugins_free(&settings_session);
	run_clear();
	run_is_active = false;
	run_with_gpu = false;
	run_target = 0;
	run_fps_num = run_fps_den = 0;
	pthread_mutex_unlock(&run_mutex);
	gpu_clear();
}

/* The run's plugin slot of a session slot, under run_mutex */
static size_t run_plugin_slot(size_t slot)
{
	while (run_totals.slots.num < session_totals.slots.num) {
		const char *name = session_totals.slots.array[run_totals.slots.num].plugin;
		struct plugin_total *total = da_push_back_new(run_totals.slots);
		total->plugin = bstrdup(name);
	}
	return slot;
}

/* The run slot of a source, created at its first collected sample, under
 * run_mutex */
static size_t run_source_slot(const struct source_samples *smps)
{
	struct run_handle *handle = NULL;
	HASH_FIND(hh, run_handles, &smps->key, sizeof(uintptr_t), handle);
	if (handle)
		return handle->idx;

	struct run_source *src = da_push_back_new(run_sources);
	src->name = bstrdup(smps->name ? smps->name : "");
	src->plugin = bstrdup(smps->plugin ? smps->plugin : "core");
	handle = bzalloc(sizeof(*handle));
	handle->key = smps->key;
	handle->idx = run_sources.num - 1;
	HASH_ADD(hh, run_handles, key, sizeof(uintptr_t), handle);
	return handle->idx;
}

static void run_source_add_audio(size_t idx, const struct audio_frame *audio)
{
	if (!audio || idx >= run_sources.num)
		return;
	struct run_source *src = &run_sources.array[idx];
	src->has_audio = true;
	src->audio_frames++;
	src->audio_queued_sum += audio->queued;
	if (audio->queued > src->audio_queued_max)
		src->audio_queued_max = audio->queued;
	src->audio_buffering += audio->buffering;
	src->audio_dropped += audio->dropped;
	src->audio_restarts += audio->restarts;
}

static void run_source_add_audio_filter(size_t idx, const struct audio_filter_frame *filter)
{
	if (!filter || idx >= run_sources.num)
		return;
	struct run_source *src = &run_sources.array[idx];
	src->has_audio_filter = true;
	src->audio_filter_ns += filter->ns;
	src->audio_filter_calls += filter->calls;
	if (filter->max_ns > src->audio_filter_max_ns)
		src->audio_filter_max_ns = filter->max_ns;
}

static void run_source_add_queue(size_t idx, const struct queue_frame *queue)
{
	if (!queue || idx >= run_sources.num)
		return;
	struct run_source *src = &run_sources.array[idx];
	src->has_queue = true;
	src->queue_frames++;
	src->queue_sum += queue->queued;
	if (queue->queued > src->queue_max)
		src->queue_max = queue->queued;
	src->queue_received += queue->received;
	src->queue_rendered += queue->rendered;
	src->queue_dropped += queue->dropped;
	src->queue_refused += queue->refused;
}

static void run_source_add(size_t idx, const uint64_t times[2], bool late, bool has_gpu, uint64_t gpu)
{
	if (idx >= run_sources.num)
		return;
	struct run_source *src = &run_sources.array[idx];
	src->tick_sum += times[0];
	src->render_sum += times[1];
	if (times[1] > src->render_max)
		src->render_max = times[1];
	if (late)
		src->late_frames++;
	if (has_gpu) {
		src->gpu_frames++;
		src->gpu_sum += gpu;
		if (gpu > src->gpu_max)
			src->gpu_max = gpu;
	}
}

static void call_item_add(struct call_list *list, uint64_t serial, const char *name, const char *plugin, bool flag,
			  uint32_t ns, uint32_t calls, uint32_t max_ns)
{
	if (list->num == list->items.num)
		da_push_back_new(list->items);
	struct call_item *item = &list->items.array[list->num++];
	item->serial = serial;
	dstr_copy(&item->name, name ? name : "");
	item->has_plugin = plugin != NULL;
	dstr_copy(&item->plugin, plugin ? plugin : "");
	item->flag = flag;
	item->ns = ns;
	item->calls = calls;
	item->max_ns = max_ns;
}

static void encoder_list_add(void *param, const struct obs_encoder_profiler_info *info)
{
	call_item_add(param, info->serial, info->name, info->plugin, info->video, info->ns, info->calls, info->max_ns);
}

static void output_list_add(void *param, const struct obs_output_profiler_info *info)
{
	call_item_add(param, info->serial, info->name, info->plugin, info->encoded, info->ns, info->calls,
		      info->max_ns);
}

/* The encoder and output lists of a collection, read before any lock and
 * outside the graphics context: the walks take the lists' mutexes (#6046,
 * #6057). */
static void lists_read(void)
{
	encoder_calls.num = 0;
	obs_encoder_profiler_enum(encoder_list_add, &encoder_calls);
	output_calls.num = 0;
	obs_output_profiler_enum(output_list_add, &output_calls);
}

static void call_state_free(struct call_state *state)
{
	bfree(state->name);
	bfree(state->plugin);
	bfree(state);
}

static void call_states_clear(struct call_list *list)
{
	struct call_state *state, *tmp;
	HASH_ITER (hh, list->states, state, tmp) {
		HASH_DEL(list->states, state);
		call_state_free(state);
	}
}

static void call_items_free(struct call_list *list)
{
	for (size_t i = 0; i < list->items.num; i++) {
		dstr_free(&list->items.array[i].name);
		dstr_free(&list->items.array[i].plugin);
	}
	da_free(list->items);
	list->num = 0;
}

/* One collection's time of an object: the ns and the calls since the read
 * before, and the slowest call since then */
struct call_frame {
	uint64_t ns;
	uint64_t calls;
	uint64_t max_ns;
};

static void plugin_totals_add_calls(struct totals_set *set, size_t slot, enum call_kind kind,
				    const struct call_frame *f)
{
	if (slot >= set->slots.num)
		return;
	struct plugin_total *total = &set->slots.array[slot];
	total->seen = true;
	bool *has = kind == CALL_ENCODER ? &total->has_encode : &total->has_output;
	uint64_t *ns = kind == CALL_ENCODER ? &total->encode_ns : &total->output_ns;
	uint64_t *calls = kind == CALL_ENCODER ? &total->encode_calls : &total->output_calls;
	uint64_t *max_ns = kind == CALL_ENCODER ? &total->encode_max_ns : &total->output_max_ns;
	*has = true;
	*ns += f->ns;
	*calls += f->calls;
	if (f->max_ns > *max_ns)
		*max_ns = f->max_ns;
}

/* The run row of an object, created at its first call in the run, under
 * run_mutex */
static size_t run_call_slot(struct call_list *list, const struct call_state *state)
{
	struct run_call_handle *handle = NULL;
	HASH_FIND(hh, list->run_handles, &state->serial, sizeof(uint64_t), handle);
	if (handle)
		return handle->idx;

	struct run_call *row = da_push_back_new(list->run_rows);
	row->name = bstrdup(state->name);
	row->plugin = bstrdup(state->plugin ? state->plugin : "core");
	row->flag = state->flag;
	handle = bzalloc(sizeof(*handle));
	handle->serial = state->serial;
	handle->idx = list->run_rows.num - 1;
	HASH_ADD(hh, list->run_handles, serial, sizeof(uint64_t), handle);
	return handle->idx;
}

/* A destroyed object keeps its row, marked removed, under run_mutex */
static void run_call_remove(struct call_list *list, uint64_t serial)
{
	struct run_call_handle *handle = NULL;
	HASH_FIND(hh, list->run_handles, &serial, sizeof(uint64_t), handle);
	if (!handle)
		return;
	if (handle->idx < list->run_rows.num)
		list->run_rows.array[handle->idx].removed = true;
	HASH_DEL(list->run_handles, handle);
	bfree(handle);
}

/* Counts one list of one collection, under run_mutex: the differences to
 * each object's last read (the totals wrap at 2^32; an object's first read
 * is its start) go to its plugin's session totals and to the active run,
 * when it had calls. An object that left the list was destroyed: its run
 * row is marked removed, and its state goes. */
static void collect_calls(struct call_list *list)
{
	for (size_t i = 0; i < list->num; i++) {
		const struct call_item *item = &list->items.array[i];
		struct call_state *state = NULL;
		HASH_FIND(hh, list->states, &item->serial, sizeof(uint64_t), state);
		if (!state) {
			state = bzalloc(sizeof(*state));
			state->serial = item->serial;
			state->name = bstrdup(item->name.array ? item->name.array : "");
			state->plugin = item->has_plugin ? bstrdup(item->plugin.array ? item->plugin.array : "") : NULL;
			state->flag = item->flag;
			state->plugin_slot = plugin_slot(state->plugin);
			state->last_ns = item->ns;
			state->last_calls = item->calls;
			HASH_ADD(hh, list->states, serial, sizeof(uint64_t), state);
		}
		const struct call_frame f = {
			.ns = (uint32_t)(item->ns - state->last_ns),
			.calls = (uint32_t)(item->calls - state->last_calls),
			.max_ns = item->max_ns,
		};
		state->last_ns = item->ns;
		state->last_calls = item->calls;
		state->seen = collected;
		if (!f.calls)
			continue;
		plugin_totals_add_calls(&session_totals, state->plugin_slot, list->kind, &f);
		if (run_is_active) {
			plugin_totals_add_calls(&run_totals, run_plugin_slot(state->plugin_slot), list->kind, &f);
			const size_t idx = run_call_slot(list, state);
			if (idx < list->run_rows.num) {
				struct run_call *row = &list->run_rows.array[idx];
				row->ns += f.ns;
				row->calls += f.calls;
				if (f.max_ns > row->max_ns)
					row->max_ns = f.max_ns;
			}
		}
	}

	struct call_state *state, *tmp;
	HASH_ITER (hh, list->states, state, tmp) {
		if (state->seen == collected)
			continue;
		run_call_remove(list, state->serial);
		HASH_DEL(list->states, state);
		call_state_free(state);
	}
}

/* Highest render sum first, then by name */
static bool plugin_total_before(const struct plugin_total *a, const struct plugin_total *b)
{
	if (a->render_sum != b->render_sum)
		return a->render_sum > b->render_sum;
	return strcmp(a->plugin, b->plugin) < 0;
}

static bool run_source_before(const struct run_source *a, const struct run_source *b)
{
	if (a->render_sum != b->render_sum)
		return a->render_sum > b->render_sum;
	const int name = strcmp(a->name, b->name);
	if (name)
		return name < 0;
	return strcmp(a->plugin, b->plugin) < 0;
}

/* The plugins of a set that have a collected sample, in their order */
static void sorted_plugins(const struct totals_set *set, void *order_darray)
{
	DARRAY(const struct plugin_total *) *order = order_darray;
	for (size_t i = 0; i < set->slots.num; i++) {
		const struct plugin_total *total = &set->slots.array[i];
		if (!total->seen)
			continue;
		size_t at = order->num;
		while (at > 0 && plugin_total_before(total, order->array[at - 1]))
			at--;
		da_insert(*order, at, &total);
	}
}

/* A set's slots with a list of settings_plugin merged in by plugin
 * (#6085): a plugin with settings calls is seen, also without sources. The
 * slots borrow the strings; free them with da_free(out->slots). */
static void settings_merge(const struct totals_set *set, const void *plugins_darray, struct totals_set *out)
{
	const DARRAY(struct settings_plugin) *plugins = plugins_darray;
	out->frames = set->frames;
	da_copy(out->slots, set->slots);
	for (size_t i = 0; i < plugins->num; i++) {
		const struct settings_plugin *settings = &plugins->array[i];
		struct plugin_total *total = NULL;
		for (size_t j = 0; j < out->slots.num && !total; j++) {
			if (strcmp(out->slots.array[j].plugin, settings->plugin) == 0)
				total = &out->slots.array[j];
		}
		if (!total) {
			total = da_push_back_new(out->slots);
			total->plugin = settings->plugin;
		}
		total->seen = true;
		total->update_ns = settings->update.ns;
		total->update_calls = settings->update.calls;
		total->update_max_ns = settings->update.max_ns;
		total->properties_ns = settings->properties.ns;
		total->properties_calls = settings->properties.calls;
		total->properties_max_ns = settings->properties.max_ns;
	}
}

/* Milliseconds with two decimals, rounded down */
#define TOTALS_MS(ns) ((ns) / 10000) / 100, ((ns) / 10000) % 100

/* The settings part of a totals line (#6085): calls and the slowest call,
 * not per frame; each callback only when it had calls */
static void settings_part(char *out, size_t size, const struct plugin_total *total)
{
	out[0] = 0;
	char update[64] = "";
	char properties[64] = "";
	if (total->update_calls)
		snprintf(update, sizeof(update), "update %" PRIu64 " call%s, max %" PRIu64 ".%02" PRIu64 " ms",
			 total->update_calls, total->update_calls == 1 ? "" : "s", TOTALS_MS(total->update_max_ns));
	if (total->properties_calls)
		snprintf(properties, sizeof(properties),
			 "properties %" PRIu64 " call%s, max %" PRIu64 ".%02" PRIu64 " ms", total->properties_calls,
			 total->properties_calls == 1 ? "" : "s", TOTALS_MS(total->properties_max_ns));
	if (update[0] || properties[0])
		snprintf(out, size, ", settings: %s%s%s", update, update[0] && properties[0] ? "; " : "", properties);
}

/* Megabytes (1,000,000 bytes) with two decimals, rounded down */
#define TOTALS_MB(bytes) ((bytes) / 10000) / 100, ((bytes) / 10000) % 100

/* The GPU memory part of a totals line (#6087): the session peak, and the
 * resources of the plugin's sources that are still alive. libobs' own
 * (core) are freed later in shutdown and not reported. */
static void gpu_memory_part(char *out, size_t size, const struct plugin_total *total)
{
	out[0] = 0;
	if (!total->has_gpu_memory)
		return;
	const struct gpu_total *m = &total->gpu_memory;
	char leaked[80] = "";
	if (strcmp(total->plugin, "core") != 0 && m->resources)
		snprintf(leaked, sizeof(leaked), ", %" PRIu64 " resource%s (%" PRIu64 ".%02" PRIu64 " MB) not freed",
			 m->resources, m->resources == 1 ? "" : "s", TOTALS_MB(m->bytes));
	snprintf(out, size, ", gpu memory: peak %" PRIu64 ".%02" PRIu64 " MB%s", TOTALS_MB(m->peak_bytes), leaked);
}

#undef TOTALS_MB

/* The totals block, one blog() per line, then the totals are cleared. */
static void plugin_totals_write(void)
{
	/* The settings calls (#6085), taken under run_mutex: they come from
	 * any thread */
	DARRAY(struct settings_plugin) settings = {0};
	pthread_mutex_lock(&run_mutex);
	settings.da = settings_session.da;
	memset(&settings_session, 0, sizeof(settings_session));
	pthread_mutex_unlock(&run_mutex);

	const uint64_t frames = session_totals.frames;
	if (!frames) {
		settings_plugins_free(&settings);
		totals_set_clear(&session_totals);
		return;
	}

	struct totals_set merged = {0};
	settings_merge(&session_totals, &settings, &merged);
	/* The GPU memory (#6087): gpu_clear() frees it after this block */
	pthread_mutex_lock(&gpu_mutex);
	gpu_merge(&merged, false);
	pthread_mutex_unlock(&gpu_mutex);
	DARRAY(const struct plugin_total *) order = {0};
	sorted_plugins(&merged, &order);

	bool any_gpu = false;
	for (size_t i = 0; i < order.num; i++)
		any_gpu = any_gpu || order.array[i]->gpu_frames;

	char line[1408];
	snprintf(line, sizeof(line), "Source profiler: plugin totals over %" PRIu64 " profiled frame%s (CPU time%s)",
		 frames, frames == 1 ? "" : "s", any_gpu ? ", GPU time where measured" : "");
	blog(LOG_INFO, "%s", line);
	for (size_t i = 0; i < order.num; i++) {
		const struct plugin_total *total = order.array[i];
		const uint64_t render = total->render_sum / frames;
		const uint64_t tick = total->tick_sum / frames;
		/* GPU self time (#5957), over the frames that have a value */
		char gpu[160] = "";
		if (total->gpu_frames) {
			const uint64_t avg = total->gpu_sum / total->gpu_frames;
			snprintf(gpu, sizeof(gpu),
				 ", gpu render %" PRIu64 ".%02" PRIu64 " ms per frame (max %" PRIu64 ".%02" PRIu64
				 " ms) over %" PRIu64 " frame%s",
				 TOTALS_MS(avg), TOTALS_MS(total->gpu_max), total->gpu_frames,
				 total->gpu_frames == 1 ? "" : "s");
		}
		/* The frame queue (#5992), when a frame was dropped or refused */
		char queue[96] = "";
		if (total->has_queue && (total->queue_dropped || total->queue_refused))
			snprintf(queue, sizeof(queue), ", %" PRIu64 " dropped and %" PRIu64 " refused frames",
				 total->queue_dropped, total->queue_refused);
		/* The audio queue (#5996), when buffering was added, audio dropped
		 * or restarted */
		char audio[160] = "";
		if (total->has_audio && (total->audio_buffering || total->audio_dropped || total->audio_restarts))
			snprintf(audio, sizeof(audio),
				 ", audio: %" PRIu64 ".%02" PRIu64 " ms buffering added, %" PRIu64 ".%02" PRIu64
				 " ms dropped, %" PRIu64 " restart%s",
				 TOTALS_MS(total->audio_buffering), TOTALS_MS(total->audio_dropped),
				 total->audio_restarts, total->audio_restarts == 1 ? "" : "s");
		/* The audio filter time (#6015), when a filter had calls */
		char filters[96] = "";
		if (total->has_audio_filter && total->audio_filter_calls)
			snprintf(filters, sizeof(filters),
				 ", audio filters: %" PRIu64 ".%02" PRIu64 " ms per frame (max %" PRIu64 ".%02" PRIu64
				 " ms)",
				 TOTALS_MS(total->audio_filter_ns / frames), TOTALS_MS(total->audio_filter_max_ns));
		/* The encoder time (#6046), when an encoder had calls */
		char encoders[96] = "";
		if (total->has_encode && total->encode_calls)
			snprintf(encoders, sizeof(encoders),
				 ", encoders: %" PRIu64 ".%02" PRIu64 " ms per frame (max %" PRIu64 ".%02" PRIu64
				 " ms)",
				 TOTALS_MS(total->encode_ns / frames), TOTALS_MS(total->encode_max_ns));
		/* The output time (#6057), when an output had calls */
		char outputs[96] = "";
		if (total->has_output && total->output_calls)
			snprintf(outputs, sizeof(outputs),
				 ", outputs: %" PRIu64 ".%02" PRIu64 " ms per frame (max %" PRIu64 ".%02" PRIu64 " ms)",
				 TOTALS_MS(total->output_ns / frames), TOTALS_MS(total->output_max_ns));
		/* The settings calls (#6085), when an object had one */
		char settings_text[160];
		settings_part(settings_text, sizeof(settings_text), total);
		/* The GPU memory (#6087) */
		char gpu_memory[128];
		gpu_memory_part(gpu_memory, sizeof(gpu_memory), total);
		snprintf(line, sizeof(line),
			 "  %s: render %" PRIu64 ".%02" PRIu64 " ms per frame (max %" PRIu64 ".%02" PRIu64
			 " ms)%s, tick %" PRIu64 ".%02" PRIu64 " ms per frame, %" PRIu64 " late frame%s%s%s%s%s%s%s%s",
			 total->plugin, TOTALS_MS(render), TOTALS_MS(total->render_max), gpu, TOTALS_MS(tick),
			 total->late_frames, total->late_frames == 1 ? "" : "s", queue, audio, filters, encoders,
			 outputs, settings_text, gpu_memory);
		blog(LOG_INFO, "%s", line);
	}
	da_free(order);
	da_free(merged.slots);
	settings_plugins_free(&settings);
	totals_set_clear(&session_totals);
}

#undef TOTALS_MS

/* A JSON string literal, escaped as the Rust core escapes it (#5939) */
static void json_cat_string(struct dstr *out, const char *text)
{
	dstr_cat_ch(out, '"');
	for (const unsigned char *c = (const unsigned char *)text; *c; c++) {
		switch (*c) {
		case '"':
			dstr_cat(out, "\\\"");
			break;
		case '\\':
			dstr_cat(out, "\\\\");
			break;
		case '\n':
			dstr_cat(out, "\\n");
			break;
		case '\r':
			dstr_cat(out, "\\r");
			break;
		case '\t':
			dstr_cat(out, "\\t");
			break;
		default:
			if (*c < 0x20) {
				char escaped[8];
				snprintf(escaped, sizeof(escaped), "\\u%04x", (unsigned)*c);
				dstr_cat(out, escaped);
			} else {
				dstr_cat_ch(out, (char)*c);
			}
		}
	}
	dstr_cat_ch(out, '"');
}

/* `"key":value` for a number, after a comma unless it is the first */
static void json_cat_u64(struct dstr *out, const char *key, uint64_t value)
{
	char number[32];
	snprintf(number, sizeof(number), "%" PRIu64, value);
	dstr_cat(out, key);
	dstr_cat(out, number);
}

/* The GPU fields of a results row (#5957): averaged over the frames with a
 * GPU value, and only on a row that has one */
static void json_cat_gpu(struct dstr *out, uint64_t frames, uint64_t sum, uint64_t max)
{
	if (!frames)
		return;
	json_cat_u64(out, ",\"gpu_render_avg_ns\":", sum / frames);
	json_cat_u64(out, ",\"gpu_render_max_ns\":", max);
}

/* Frames per second in thousandths over a source's collected frames at the
 * run's frame rate (#5992) */
static uint64_t queue_rate_milli(uint64_t count, uint64_t frames)
{
	const uint64_t per = run_fps_den * frames;
	return per ? util_mul_div64(count * 1000, run_fps_num, per) : 0;
}

/* A source's frame queue fields (#5992), integer thousandths as in Rust */
static void json_cat_source_queue(struct dstr *out, const struct run_source *src)
{
	json_cat_u64(out, ",\"queue_avg_milli\":", src->queue_frames ? src->queue_sum * 1000 / src->queue_frames : 0);
	json_cat_u64(out, ",\"queue_max\":", src->queue_max);
	json_cat_u64(out, ",\"dropped_frames\":", src->queue_dropped);
	json_cat_u64(out, ",\"refused_frames\":", src->queue_refused);
	json_cat_u64(out, ",\"input_fps_milli\":", queue_rate_milli(src->queue_received, src->queue_frames));
	json_cat_u64(out, ",\"rendered_fps_milli\":", queue_rate_milli(src->queue_rendered, src->queue_frames));
}

/* The audio queue fields (#5996), in ns: a source's average and highest
 * buffered audio, a plugin's highest only, and both the rest */
static void json_cat_audio(struct dstr *out, bool source, uint64_t avg, uint64_t max, uint64_t buffering,
			   uint64_t dropped, uint64_t restarts)
{
	if (source)
		json_cat_u64(out, ",\"audio_queued_avg_ns\":", avg);
	json_cat_u64(out, ",\"audio_queued_max_ns\":", max);
	json_cat_u64(out, ",\"audio_buffering_added_ns\":", buffering);
	json_cat_u64(out, ",\"audio_dropped_ns\":", dropped);
	json_cat_u64(out, ",\"audio_restarts\":", restarts);
}

/* The audio filter fields (#6015): the time per profiled frame, the slowest
 * call in ns, and the calls */
static void json_cat_audio_filter(struct dstr *out, uint64_t ns, uint64_t frames, uint64_t max_ns, uint64_t calls)
{
	json_cat_u64(out, ",\"audio_filter_ns\":", frames ? ns / frames : 0);
	json_cat_u64(out, ",\"audio_filter_max_ns\":", max_ns);
	json_cat_u64(out, ",\"audio_filter_calls\":", calls);
}

/* The encoder fields (#6046): the time per profiled frame, the slowest call
 * in ns, and the calls */
static void json_cat_encode(struct dstr *out, uint64_t ns, uint64_t frames, uint64_t max_ns, uint64_t calls)
{
	json_cat_u64(out, ",\"encode_ns\":", frames ? ns / frames : 0);
	json_cat_u64(out, ",\"encode_max_ns\":", max_ns);
	json_cat_u64(out, ",\"encode_calls\":", calls);
}

/* The output fields (#6057): the time per profiled frame, the slowest call
 * in ns, and the calls */
static void json_cat_output(struct dstr *out, uint64_t ns, uint64_t frames, uint64_t max_ns, uint64_t calls)
{
	json_cat_u64(out, ",\"output_ns\":", frames ? ns / frames : 0);
	json_cat_u64(out, ",\"output_max_ns\":", max_ns);
	json_cat_u64(out, ",\"output_calls\":", calls);
}

/* One settings callback's fields (#6085): the time in ns over the run (not
 * per frame: the calls are rare), the slowest call, and the calls */
static void json_cat_settings(struct dstr *out, const char *prefix, uint64_t ns, uint64_t max_ns, uint64_t calls)
{
	char key[48];
	snprintf(key, sizeof(key), ",\"%s_ns\":", prefix);
	json_cat_u64(out, key, ns);
	snprintf(key, sizeof(key), ",\"%s_max_ns\":", prefix);
	json_cat_u64(out, key, max_ns);
	snprintf(key, sizeof(key), ",\"%s_calls\":", prefix);
	json_cat_u64(out, key, calls);
}

/* Highest time in both callbacks first, then by name, plugin and kind
 * (#6085) */
static bool run_settings_before(const struct run_settings *a, const struct run_settings *b)
{
	const uint64_t a_ns = a->update.ns + a->properties.ns;
	const uint64_t b_ns = b->update.ns + b->properties.ns;
	if (a_ns != b_ns)
		return a_ns > b_ns;
	const int name = strcmp(a->name, b->name);
	if (name)
		return name < 0;
	const int plugin = strcmp(a->plugin, b->plugin);
	if (plugin)
		return plugin < 0;
	return a->object < b->object;
}

/* Highest time first, then by name and plugin (#6046, #6057) */
static bool run_call_before(const struct run_call *a, const struct run_call *b)
{
	if (a->ns != b->ns)
		return a->ns > b->ns;
	const int name = strcmp(a->name, b->name);
	if (name)
		return name < 0;
	return strcmp(a->plugin, b->plugin) < 0;
}

static void json_cat_bool(struct dstr *out, const char *key, bool value)
{
	dstr_cat(out, key);
	dstr_cat(out, value ? "true" : "false");
}

/* The profiler is on while the setting or a run asks for it, GPU timing
 * likewise; the setting's GPU flag alone, as gpu_enable() already drops it
 * without an enable (#5939). */
static void update_next(void)
{
	enable_next = setting_enable || run_active;
	gpu_enable_next = setting_gpu || (run_active && run_gpu);
}

/* A run's start and end lines (#5956), one blog() each, written after the
 * run mutex is released. */
static void run_log_started(bool gpu, uint32_t seconds)
{
	char duration[32];
	if (seconds)
		snprintf(duration, sizeof(duration), "%" PRIu32 " s", seconds);
	else
		snprintf(duration, sizeof(duration), "until stopped");
	char line[96];
	snprintf(line, sizeof(line), "Source profiler run: started (%s, %s)", duration, gpu ? "CPU and GPU" : "CPU");
	blog(LOG_INFO, "%s", line);
}

static void run_log_ended(const char *how, uint64_t frames)
{
	char line[128];
	snprintf(line, sizeof(line), "Source profiler run: %s after %" PRIu64 " profiled frames", how, frames);
	blog(LOG_INFO, "%s", line);
}

bool source_profiler_run_start(bool gpu, uint32_t seconds)
{
	uint64_t target = 0;
	if (seconds) {
		if (!video_fps_num || !video_fps_den)
			return false;
		target = ((uint64_t)seconds * video_fps_num + video_fps_den - 1) / video_fps_den;
		if (!target)
			target = 1;
	}

	pthread_mutex_lock(&run_mutex);
	run_clear();
	run_is_active = true;
	run_with_gpu = gpu;
	run_target = target;
	run_fps_num = video_fps_num;
	run_fps_den = video_fps_den;
	pthread_mutex_unlock(&run_mutex);
	/* The GPU memory starts from the resources that are live (#6087) */
	gpu_run_start();

	run_gpu = gpu;
	run_active = true;
	update_next();
	run_log_started(gpu, seconds);
	return true;
}

void source_profiler_run_stop(void)
{
	pthread_mutex_lock(&run_mutex);
	const bool was_active = run_is_active;
	const uint64_t frames = run_totals.frames;
	run_is_active = false;
	pthread_mutex_unlock(&run_mutex);
	gpu_run_end();
	run_active = false;
	update_next();
	if (was_active)
		run_log_ended("stopped", frames);
}

char *source_profiler_run_status_json(void)
{
	struct dstr json = {0};
	pthread_mutex_lock(&run_mutex);
	json_cat_bool(&json, "{\"active\":", run_is_active);
	json_cat_bool(&json, ",\"gpu\":", run_with_gpu);
	json_cat_u64(&json, ",\"frames\":", run_totals.frames);
	if (run_is_active && run_target && video_fps_num) {
		const uint64_t left = run_target > run_totals.frames ? run_target - run_totals.frames : 0;
		json_cat_u64(&json, ",\"seconds_left\":", (left * video_fps_den + video_fps_num - 1) / video_fps_num);
	} else {
		dstr_cat(&json, ",\"seconds_left\":null");
	}
	pthread_mutex_unlock(&run_mutex);
	dstr_cat_ch(&json, '}');
	return json.array;
}

/* A list's rows (#6046, #6057), sorted, under run_mutex; nothing without
 * a row */
static void json_cat_calls(struct dstr *json, const struct call_list *list, uint64_t frames)
{
	if (!list->run_rows.num)
		return;
	const bool encoder = list->kind == CALL_ENCODER;
	dstr_cat(json, encoder ? ",\"encoders\":[" : ",\"outputs\":[");
	DARRAY(const struct run_call *) rows = {0};
	for (size_t i = 0; i < list->run_rows.num; i++) {
		const struct run_call *row = &list->run_rows.array[i];
		size_t at = rows.num;
		while (at > 0 && run_call_before(row, rows.array[at - 1]))
			at--;
		da_insert(rows, at, &row);
	}
	for (size_t i = 0; i < rows.num; i++) {
		const struct run_call *row = rows.array[i];
		if (i)
			dstr_cat_ch(json, ',');
		dstr_cat(json, "{\"name\":");
		json_cat_string(json, row->name);
		dstr_cat(json, ",\"plugin\":");
		json_cat_string(json, row->plugin);
		if (encoder) {
			dstr_cat(json, row->flag ? ",\"type\":\"video\"" : ",\"type\":\"audio\"");
			json_cat_encode(json, row->ns, frames, row->max_ns, row->calls);
		} else {
			dstr_cat(json, row->flag ? ",\"type\":\"encoded\"" : ",\"type\":\"raw\"");
			json_cat_output(json, row->ns, frames, row->max_ns, row->calls);
		}
		json_cat_bool(json, ",\"removed\":", row->removed);
		dstr_cat_ch(json, '}');
	}
	da_free(rows);
	dstr_cat_ch(json, ']');
}

/* The objects with settings calls in the run (#6085), sorted, under
 * run_mutex; nothing without one */
static void json_cat_settings_rows(struct dstr *json)
{
	static const char *const kinds[] = {"source", "encoder", "output"};
	if (!run_settings_rows.num)
		return;
	DARRAY(const struct run_settings *) rows = {0};
	for (size_t i = 0; i < run_settings_rows.num; i++) {
		const struct run_settings *row = &run_settings_rows.array[i];
		size_t at = rows.num;
		while (at > 0 && run_settings_before(row, rows.array[at - 1]))
			at--;
		da_insert(rows, at, &row);
	}
	dstr_cat(json, ",\"settings\":[");
	for (size_t i = 0; i < rows.num; i++) {
		const struct run_settings *row = rows.array[i];
		if (i)
			dstr_cat_ch(json, ',');
		dstr_cat(json, "{\"name\":");
		json_cat_string(json, row->name);
		dstr_cat(json, ",\"plugin\":");
		json_cat_string(json, row->plugin);
		dstr_cat(json, ",\"type\":\"");
		dstr_cat(json, kinds[row->object]);
		dstr_cat_ch(json, '"');
		json_cat_settings(json, "update", row->update.ns, row->update.max_ns, row->update.calls);
		json_cat_settings(json, "properties", row->properties.ns, row->properties.max_ns,
				  row->properties.calls);
		dstr_cat_ch(json, '}');
	}
	da_free(rows);
	dstr_cat_ch(json, ']');
}

/* A plugin's GPU memory fields (#6087) */
static void json_cat_gpu_memory(struct dstr *json, const struct gpu_total *total)
{
	json_cat_u64(json, ",\"gpu_mem_bytes\":", total->bytes);
	json_cat_u64(json, ",\"gpu_mem_peak_bytes\":", total->peak_bytes);
	json_cat_u64(json, ",\"gpu_mem_resources\":", total->resources);
	json_cat_u64(json, ",\"gpu_mem_creates\":", total->creates);
	json_cat_u64(json, ",\"gpu_mem_destroys\":", total->destroys);
}

/* The sources with GPU memory in the run (#6087), sorted, under gpu_mutex;
 * nothing without one */
static void json_cat_gpu_rows(struct dstr *json)
{
	if (!gpu_run_rows.num)
		return;
	DARRAY(const struct gpu_run_row *) rows = {0};
	for (size_t i = 0; i < gpu_run_rows.num; i++) {
		const struct gpu_run_row *row = &gpu_run_rows.array[i];
		size_t at = rows.num;
		while (at > 0 && gpu_run_row_before(row, rows.array[at - 1]))
			at--;
		da_insert(rows, at, &row);
	}
	dstr_cat(json, ",\"gpu_memory\":[");
	for (size_t i = 0; i < rows.num; i++) {
		const struct gpu_run_row *row = rows.array[i];
		if (i)
			dstr_cat_ch(json, ',');
		dstr_cat(json, "{\"name\":");
		json_cat_string(json, row->name);
		dstr_cat(json, ",\"plugin\":");
		json_cat_string(json, row->plugin);
		json_cat_u64(json, ",\"bytes\":", row->total.bytes);
		json_cat_u64(json, ",\"peak_bytes\":", row->total.peak_bytes);
		json_cat_u64(json, ",\"resources\":", row->total.resources);
		json_cat_u64(json, ",\"creates\":", row->total.creates);
		json_cat_u64(json, ",\"destroys\":", row->total.destroys);
		json_cat_bool(json, ",\"removed\":", row->removed);
		dstr_cat_ch(json, '}');
	}
	da_free(rows);
	dstr_cat_ch(json, ']');
}

char *source_profiler_run_results_json(void)
{
	struct dstr json = {0};
	pthread_mutex_lock(&run_mutex);
	const uint64_t frames = run_totals.frames;
	json_cat_bool(&json, "{\"active\":", run_is_active);
	json_cat_u64(&json, ",\"frames\":", frames);
	dstr_cat(&json, ",\"plugins\":[");

	/* With the run's settings calls (#6085) and GPU memory (#6087) */
	struct totals_set merged = {0};
	settings_merge(&run_totals, &settings_run, &merged);
	pthread_mutex_lock(&gpu_mutex);
	gpu_merge(&merged, true);
	DARRAY(const struct plugin_total *) plugins = {0};
	sorted_plugins(&merged, &plugins);
	for (size_t i = 0; i < plugins.num; i++) {
		const struct plugin_total *total = plugins.array[i];
		if (i)
			dstr_cat_ch(&json, ',');
		dstr_cat(&json, "{\"plugin\":");
		json_cat_string(&json, total->plugin);
		json_cat_u64(&json, ",\"render_avg_ns\":", frames ? total->render_sum / frames : 0);
		json_cat_u64(&json, ",\"render_max_ns\":", total->render_max);
		json_cat_gpu(&json, total->gpu_frames, total->gpu_sum, total->gpu_max);
		json_cat_u64(&json, ",\"tick_avg_ns\":", frames ? total->tick_sum / frames : 0);
		json_cat_u64(&json, ",\"late_frames\":", total->late_frames);
		if (total->has_queue) {
			json_cat_u64(&json, ",\"queue_max\":", total->queue_max);
			json_cat_u64(&json, ",\"dropped_frames\":", total->queue_dropped);
			json_cat_u64(&json, ",\"refused_frames\":", total->queue_refused);
		}
		if (total->has_audio)
			json_cat_audio(&json, false, 0, total->audio_queued_max, total->audio_buffering,
				       total->audio_dropped, total->audio_restarts);
		if (total->has_audio_filter)
			json_cat_audio_filter(&json, total->audio_filter_ns, frames, total->audio_filter_max_ns,
					      total->audio_filter_calls);
		if (total->has_encode)
			json_cat_encode(&json, total->encode_ns, frames, total->encode_max_ns, total->encode_calls);
		if (total->has_output)
			json_cat_output(&json, total->output_ns, frames, total->output_max_ns, total->output_calls);
		if (total->update_calls)
			json_cat_settings(&json, "update", total->update_ns, total->update_max_ns, total->update_calls);
		if (total->properties_calls)
			json_cat_settings(&json, "properties", total->properties_ns, total->properties_max_ns,
					  total->properties_calls);
		if (total->has_gpu_memory)
			json_cat_gpu_memory(&json, &total->gpu_memory);
		dstr_cat_ch(&json, '}');
	}
	da_free(plugins);
	da_free(merged.slots);

	dstr_cat(&json, "],\"sources\":[");
	DARRAY(const struct run_source *) sources = {0};
	for (size_t i = 0; i < run_sources.num; i++) {
		const struct run_source *src = &run_sources.array[i];
		size_t at = sources.num;
		while (at > 0 && run_source_before(src, sources.array[at - 1]))
			at--;
		da_insert(sources, at, &src);
	}
	for (size_t i = 0; i < sources.num; i++) {
		const struct run_source *src = sources.array[i];
		if (i)
			dstr_cat_ch(&json, ',');
		dstr_cat(&json, "{\"name\":");
		json_cat_string(&json, src->name);
		dstr_cat(&json, ",\"plugin\":");
		json_cat_string(&json, src->plugin);
		json_cat_u64(&json, ",\"render_avg_ns\":", frames ? src->render_sum / frames : 0);
		json_cat_u64(&json, ",\"render_max_ns\":", src->render_max);
		json_cat_gpu(&json, src->gpu_frames, src->gpu_sum, src->gpu_max);
		json_cat_u64(&json, ",\"tick_avg_ns\":", frames ? src->tick_sum / frames : 0);
		json_cat_u64(&json, ",\"late_frames\":", src->late_frames);
		if (src->has_queue)
			json_cat_source_queue(&json, src);
		if (src->has_audio)
			json_cat_audio(&json, true, src->audio_frames ? src->audio_queued_sum / src->audio_frames : 0,
				       src->audio_queued_max, src->audio_buffering, src->audio_dropped,
				       src->audio_restarts);
		if (src->has_audio_filter)
			json_cat_audio_filter(&json, src->audio_filter_ns, frames, src->audio_filter_max_ns,
					      src->audio_filter_calls);
		json_cat_bool(&json, ",\"removed\":", src->removed);
		dstr_cat_ch(&json, '}');
	}
	da_free(sources);
	dstr_cat_ch(&json, ']');

	/* The encoders (#6046) and the outputs (#6057), each only when one had
	 * calls in the run */
	json_cat_calls(&json, &encoder_calls, frames);
	json_cat_calls(&json, &output_calls, frames);
	json_cat_settings_rows(&json);
	json_cat_gpu_rows(&json);
	pthread_mutex_unlock(&gpu_mutex);
	pthread_mutex_unlock(&run_mutex);
	dstr_cat_ch(&json, '}');
	return json.array;
}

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

/* Reads the timers of the frame being collected and works out each pass's
 * GPU self time (#5957): its timer minus the timers of the passes drawn
 * directly inside it, clamped at 0, and no value when it or one of them has
 * none. Fills gpu_sources and clears the frame's passes. Nothing is read
 * when the frame's GPU data is not valid (no range, disjoint). */
static void gpu_self_times(bool valid, uint64_t freq)
{
	const uint8_t idx = (uint8_t)((pass_idx + 1) % FRAME_BUFFER_SIZE);
	da_clear(gpu_sources);
	if (valid) {
		struct gpu_pass *passes = gpu_passes[idx].array;
		const size_t num = gpu_passes[idx].num;
		for (size_t i = 0; i < num; i++) {
			uint64_t ticks = 0;
			passes[i].has_ns = !passes[i].dropped && gs_timer_get_data(passes[i].timer, &ticks);
			passes[i].ns = passes[i].has_ns ? util_mul_div64(ticks, 1000000000ULL, freq) : 0;
		}
		for (size_t i = 0; i < num; i++) {
			const size_t parent = passes[i].parent;
			if (parent >= num)
				continue;
			if (passes[i].has_ns)
				passes[parent].inner_ns += passes[i].ns;
			else
				passes[parent].inner_missing = true;
		}
		for (size_t i = 0; i < num; i++) {
			const struct gpu_pass *pass = &passes[i];
			if (pass->dropped)
				continue;
			const bool has = pass->has_ns && !pass->inner_missing;
			const uint64_t own = has && pass->ns > pass->inner_ns ? pass->ns - pass->inner_ns : 0;
			struct source_gpu *found = NULL;
			for (size_t j = 0; j < gpu_sources.num; j++) {
				if (gpu_sources.array[j].source == pass->source) {
					found = &gpu_sources.array[j];
					break;
				}
			}
			if (!found) {
				found = da_push_back_new(gpu_sources);
				found->source = pass->source;
				found->valid = true;
			}
			found->valid = found->valid && has;
			found->ns = found->valid ? found->ns + own : 0;
		}
	}
	da_clear(gpu_passes[idx]);
}

/* The GPU self time of a collected source (#5957): the sum over its passes
 * with a timer; 0 when it was not drawn; false when one pass has no value
 * or it was drawn without timers. */
static bool source_gpu(uintptr_t key, const struct frame_sample *smp, uint64_t *ns)
{
	for (size_t i = 0; i < gpu_sources.num; i++) {
		if (gpu_sources.array[i].source == key) {
			*ns = gpu_sources.array[i].ns;
			return gpu_sources.array[i].valid;
		}
	}
	*ns = 0;
	return smp->render_cpu.num == 0;
}

static const char *source_profiler_frame_collect_name = "source_profiler_frame_collect";
void source_profiler_frame_collect(void)
{
	if (!sp_enabled)
		return;

	profile_start(source_profiler_frame_collect_name);
	/* Before any lock and outside the graphics context (#6046) */
	lists_read();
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

	const bool gpu_valid = gpu_ready && !gpu_disjoint;
	gpu_self_times(gpu_valid, freq);

	/* Written after the lock is released and the context is left: blog()
	 * runs the frontend's log handler */
	struct late_lines late = {0};
	bool collected_any = false;
	bool run_finished = false;
	collected++;

	pthread_rwlock_wrlock(&hm_rwlock);
	pthread_mutex_lock(&run_mutex);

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
		const bool late_now = is_late(late_times);
		uint64_t gpu_ns = 0;
		const bool has_gpu = gpu_valid && source_gpu(smps->key, smp, &gpu_ns);
		struct queue_frame queue_frame;
		const struct queue_frame *queue = queue_frame_take(smps, smp, &queue_frame) ? &queue_frame : NULL;
		struct audio_frame audio_frame;
		const struct audio_frame *audio = audio_frame_take(smps, smp, &audio_frame) ? &audio_frame : NULL;
		struct audio_filter_frame filter_frame;
		const struct audio_filter_frame *filter =
			audio_filter_frame_take(smps, smp, &filter_frame) ? &filter_frame : NULL;
		plugin_totals_add(&session_totals, smps->plugin_slot, late_times, late_now, has_gpu, gpu_ns);
		plugin_totals_add_queue(&session_totals, smps->plugin_slot, queue);
		plugin_totals_add_audio(&session_totals, smps->plugin_slot, audio);
		plugin_totals_add_audio_filter(&session_totals, smps->plugin_slot, filter);
		if (run_is_active) {
			/* GPU time only in a run with GPU timing: after a GPU run,
			 * timing ends a collection late, and that one counts for
			 * the next run */
			const bool run_has_gpu = run_with_gpu && has_gpu;
			plugin_totals_add(&run_totals, run_plugin_slot(smps->plugin_slot), late_times, late_now,
					  run_has_gpu, gpu_ns);
			plugin_totals_add_queue(&run_totals, run_plugin_slot(smps->plugin_slot), queue);
			plugin_totals_add_audio(&run_totals, run_plugin_slot(smps->plugin_slot), audio);
			plugin_totals_add_audio_filter(&run_totals, run_plugin_slot(smps->plugin_slot), filter);
			run_source_add(run_source_slot(smps), late_times, late_now, run_has_gpu, gpu_ns);
			run_source_add_queue(run_source_slot(smps), queue);
			run_source_add_audio(run_source_slot(smps), audio);
			run_source_add_audio_filter(run_source_slot(smps), filter);
		}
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
	collect_calls(&encoder_calls);
	collect_calls(&output_calls);
	plugin_totals_end_frame(&session_totals, collected_any);
	if (run_is_active) {
		plugin_totals_end_frame(&run_totals, collected_any);
		if (run_target && run_totals.frames >= run_target) {
			run_is_active = false;
			run_finished = true;
		}
	}
	pthread_mutex_unlock(&run_mutex);
	if (run_finished)
		gpu_run_end();

	pthread_rwlock_unlock(&hm_rwlock);

	if (gpu_enabled && gpu_ready)
		gs_leave_context();

	for (size_t i = 0; i < late.lines.num; i++) {
		blog(LOG_WARNING, "%s", late.lines.array[i]);
		bfree(late.lines.array[i]);
	}
	da_free(late.lines);

	if (run_finished) {
		run_active = false;
		update_next();
		pthread_mutex_lock(&run_mutex);
		const uint64_t frames = run_totals.frames;
		pthread_mutex_unlock(&run_mutex);
		run_log_ended("finished", frames);
		calldata_t cd = {0};
		signal_handler_signal(obs->signals, "source_profiler_run_finished", &cd);
	}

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

	/* After the tick, which paced the frame queue (#5992) */
	struct obs_source_async_counters queue = {0};
	uint64_t queue_drawn = 0;
	const bool has_queue = is_async_video_source(source);
	if (has_queue) {
		obs_source_profiler_async_counters(source, &queue);
		queue_drawn = obs_source_get_last_async_ts(source);
	}

	/* The audio queue (#5996); without an audio output none */
	struct obs_source_audio_counters audio = {0};
	bool has_audio = false;
	if (is_audio_input_source(source)) {
		obs_source_profiler_audio_counters(source, &audio);
		audio.sample_rate = audio_sample_rate();
		has_audio = audio.sample_rate != 0;
	}

	/* The audio filter time (#6015), on a filter with filter_audio */
	struct obs_source_audio_filter_counters audio_filter = {0};
	const bool has_audio_filter = obs_source_profiler_audio_filter_counters(source, &audio_filter);

	struct source_samples *smp = NULL;
	HASH_FIND_PTR(hm_samples, &source, smp);
	if (!smp) {
		smp = source_samples_create((uintptr_t)source);
		smp->name = bstrdup(obs_source_get_name(source));
		smp->plugin = bstrdup(obs_source_get_owner_mod_name(source));
		smp->plugin_slot = plugin_slot(smp->plugin);
		smp->has_queue_last = has_queue;
		smp->queue_last = queue;
		smp->queue_last_drawn = queue_drawn;
		smp->has_audio_last = has_audio;
		smp->audio_last = audio;
		smp->has_audio_filter_last = has_audio_filter;
		smp->audio_filter_last = audio_filter;
		HASH_ADD_PTR(hm_samples, key, smp);
	} else {
		/* Advance index here since tick happens first and only once
		 * at the start of each frame. */
		smp->frame_idx = (uint8_t)((smp->frame_idx + 1) % FRAME_BUFFER_SIZE);
	}

	struct frame_sample *frame = smp->frames[smp->frame_idx];
	frame->tick = delta;
	frame->has_queue = has_queue;
	frame->queue = queue;
	frame->queue_drawn = queue_drawn;
	frame->has_audio = has_audio;
	frame->audio = audio;
	frame->has_audio_filter = has_audio_filter;
	frame->audio_filter = audio_filter;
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

	struct render_slot slot = {0, NO_PASS};
	const size_t parent = render_stack.num ? render_stack.array[render_stack.num - 1].pass : NO_PASS;
	if (*timer) {
		struct gpu_pass *pass = da_push_back_new(gpu_passes[pass_idx]);
		pass->timer = *timer;
		pass->parent = parent;
		pass->dropped = true;
		slot.pass = gpu_passes[pass_idx].num - 1;
	} else if (parent < gpu_passes[pass_idx].num) {
		/* A pass without a timer inside a timed one: the outer pass
		 * cannot take its time off (#5957) */
		gpu_passes[pass_idx].array[parent].inner_missing = true;
	}
	da_push_back(render_stack, &slot);
	return os_gettime_ns();
}

void source_profiler_source_render_end(obs_source_t *source, uint64_t start, gs_timer_t *timer)
{
	if (!sp_enabled)
		return;
	if (timer)
		gs_timer_end(timer);

	const uint64_t delta = os_gettime_ns() - start;

	struct render_slot slot = {0, NO_PASS};
	if (render_stack.num) {
		slot = render_stack.array[render_stack.num - 1];
		da_pop_back(render_stack);
	}
	const uint64_t children = slot.children;
	if (render_stack.num)
		render_stack.array[render_stack.num - 1].children += delta;
	const uint64_t own = delta > children ? delta - children : 0;

	struct source_samples *smp;
	HASH_FIND_PTR(hm_samples, &source, smp);

	if (smp) {
		da_push_back(smp->frames[smp->frame_idx]->render_cpu, &delta);
		da_push_back(smp->frames[smp->frame_idx]->render_self, &own);
		if (timer) {
			da_push_back(smp->frames[smp->frame_idx]->render_timers, &timer);
		}
		/* The pass's timer can be read at collection only when it is
		 * kept with the samples (#5957) */
		if (slot.pass < gpu_passes[pass_idx].num) {
			struct gpu_pass *pass = &gpu_passes[pass_idx].array[slot.pass];
			if (pass->timer == timer) {
				pass->source = (uintptr_t)source;
				pass->dropped = false;
			}
		}
	} else if (timer) {
		gs_timer_destroy(timer);
	}
}

static void task_delete_source(void *key)
{
	/* A run keeps the removed source's line (#5939) */
	pthread_mutex_lock(&run_mutex);
	struct run_handle *handle = NULL;
	const uintptr_t handle_key = (uintptr_t)key;
	HASH_FIND(hh, run_handles, &handle_key, sizeof(uintptr_t), handle);
	if (handle) {
		if (handle->idx < run_sources.num)
			run_sources.array[handle->idx].removed = true;
		HASH_DEL(run_handles, handle);
		bfree(handle);
	}
	pthread_mutex_unlock(&run_mutex);

	/* Its timers are destroyed below: they must not be read (#5957) */
	for (size_t i = 0; i < FRAME_BUFFER_SIZE; i++) {
		for (size_t j = 0; j < gpu_passes[i].num; j++) {
			if (gpu_passes[i].array[j].source == (uintptr_t)key)
				gpu_passes[i].array[j].dropped = true;
		}
	}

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

/* Live GPU pass tree C fallbacks (the full 4-frame pooled live pass tree lives
 * in Rust obs-core::source_profiler_live, #6900). */
void source_profiler_stage_begin(enum source_profiler_stage stage)
{
	UNUSED_PARAMETER(stage);
}

void source_profiler_stage_end(void) {}

size_t source_profiler_live_gpu_acquire(void)
{
	return 0;
}

size_t source_profiler_live_gpu_release(void)
{
	return 0;
}

char *source_profiler_live_gpu_tree_json(void)
{
	return bstrdup(
		"{\"active\":false,\"consumers\":0,\"frame_index\":0,\"skipped_frames\":0,\"frame_budget_ns\":0,\"total_gpu_ns\":0,\"ema_total_gpu_ns\":0,\"adapter_id\":null,\"passes\":[],\"encode_lane\":[],\"cross_adapter_transfer\":null}");
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef FRAME_BUFFER_SIZE
#undef LATE_WINDOW_SECONDS
#undef NO_PASS
#undef GPU_CORE_OWNER
