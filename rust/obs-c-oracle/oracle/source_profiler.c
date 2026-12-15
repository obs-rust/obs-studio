/* Test-only oracle: the original libobs/util/source-profiler.c.h,
 * unmodified, with its non-static names renamed to oracle_* so it links next
 * to the Rust shims, and everything it asks libobs for renamed to
 * deterministic stand-ins defined below: the clock (a queue the test
 * fills), GPU timers and ranges (numbered handles; a timer reports the ticks
 * set when it was created), the graphics context (a depth counter;
 * obs->video.graphics is a zeroed core), the graphics task queue (runs the
 * task at once), the async timestamp, the log lines (the late lines of
 * #5903 and the plugin totals of #5936 are kept as text), the source's name and owner (a name the source
 * gets here; an async source comes from "oracle-plugin") and the profiler
 * scope.
 * Sources are zeroed struct obs_source blocks with info.output_flags set.
 * The test drives the same operations through the Rust core with a host
 * that answers alike, so whole sequences compare (Tier 3).
 *
 * bmalloc, bzalloc, bfree, the darray and pthread rwlock calls keep their
 * real names (obs-util's Rust ports and the C runtime under cargo test).
 * The real-name stand-ins the Rust shim links against under cargo test are
 * in oracle/source_profiler_host.c. */

#include <stdarg.h>
#include <stdio.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define source_profiler_enable oracle_source_profiler_enable
#define source_profiler_gpu_enable oracle_source_profiler_gpu_enable
#define source_profiler_get_result oracle_source_profiler_get_result
#define source_profiler_fill_result oracle_source_profiler_fill_result
#define source_profiler_reset_video oracle_source_profiler_reset_video
#define source_profiler_render_begin oracle_source_profiler_render_begin
#define source_profiler_render_end oracle_source_profiler_render_end
#define source_profiler_frame_begin oracle_source_profiler_frame_begin
#define source_profiler_frame_collect oracle_source_profiler_frame_collect
#define source_profiler_async_frame_received oracle_source_profiler_async_frame_received
#define source_profiler_measures_filters oracle_source_profiler_measures_filters
#define source_profiler_source_tick_start oracle_source_profiler_source_tick_start
#define source_profiler_source_tick_end oracle_source_profiler_source_tick_end
#define source_profiler_source_render_begin oracle_source_profiler_source_render_begin
#define source_profiler_source_render_end oracle_source_profiler_source_render_end
#define source_profiler_remove_source oracle_source_profiler_remove_source
#define source_profiler_free oracle_source_profiler_free
#define source_profiler_run_start oracle_source_profiler_run_start
#define source_profiler_run_stop oracle_source_profiler_run_stop
#define source_profiler_run_status_json oracle_source_profiler_run_status_json
#define source_profiler_run_results_json oracle_source_profiler_run_results_json
#define source_profiler_settings_call oracle_source_profiler_settings_call
#define source_profiler_gpu_create oracle_source_profiler_gpu_create
#define source_profiler_gpu_destroy oracle_source_profiler_gpu_destroy
#define source_profiler_gpu_owner_gone oracle_source_profiler_gpu_owner_gone
#define source_profiler_stage_begin oracle_source_profiler_stage_begin
#define source_profiler_stage_end oracle_source_profiler_stage_end
#define source_profiler_live_gpu_acquire oracle_source_profiler_live_gpu_acquire
#define source_profiler_live_gpu_release oracle_source_profiler_live_gpu_release
#define source_profiler_live_gpu_tree_json oracle_source_profiler_live_gpu_tree_json
#define ucirclebuf_init oracle_ucirclebuf_init
#define ucirclebuf_free oracle_ucirclebuf_free
#define ucirclebuf_push oracle_ucirclebuf_push
#define source_samples_create oracle_source_samples_create
#define hm_samples oracle_sp_hm_samples
#define hm_entries oracle_sp_hm_entries
#define hm_rwlock oracle_sp_hm_rwlock

#define os_gettime_ns oracle_sp_gettime_ns
#define gs_enter_context oracle_sp_enter_context
#define gs_leave_context oracle_sp_leave_context
#define gs_timer_create oracle_sp_timer_create
#define gs_timer_destroy oracle_sp_timer_destroy
#define gs_timer_begin oracle_sp_timer_begin
#define gs_timer_end oracle_sp_timer_end
#define gs_timer_get_data oracle_sp_timer_get_data
#define gs_timer_range_create oracle_sp_range_create
#define gs_timer_range_destroy oracle_sp_range_destroy
#define gs_timer_range_begin oracle_sp_range_begin
#define gs_timer_range_end oracle_sp_range_end
#define gs_timer_range_get_data oracle_sp_range_get_data
#define obs_queue_task oracle_sp_queue_task
#define obs_source_get_last_async_ts oracle_sp_last_async_ts
#define obs_source_profiler_async_counters oracle_sp_async_counters
#define obs_source_profiler_audio_counters oracle_sp_audio_counters
#define obs_source_profiler_audio_filter_counters oracle_sp_audio_filter_counters
#define obs_encoder_profiler_enum oracle_sp_encoder_profiler_enum
#define obs_output_profiler_enum oracle_sp_output_profiler_enum
#define obs_get_audio oracle_sp_get_audio
#define audio_output_get_sample_rate oracle_sp_audio_sample_rate
#define profile_start oracle_sp_profile_start
#define profile_end oracle_sp_profile_end
#define blog oracle_sp_blog
#define obs_source_get_name oracle_sp_source_name
#define obs_source_get_owner_mod_name oracle_sp_owner_mod_name
#define signal_handler_signal oracle_sp_signal
#define obs oracle_sp_obs

/* The C file defines these without a prototype (they are non-static but
 * file-local); -Wmissing-prototypes wants one. */
struct ucirclebuf;
struct source_samples;
void oracle_ucirclebuf_init(struct ucirclebuf *buf, size_t capacity);
void oracle_ucirclebuf_free(struct ucirclebuf *buf);
void oracle_ucirclebuf_push(struct ucirclebuf *buf, uint64_t val);
struct source_samples *oracle_source_samples_create(const uintptr_t key);

#include "util/source-profiler.c.h"

/* Prototypes for -Wmissing-prototypes; the stand-ins replace declarations
 * the headers made under the original names. */
uint64_t oracle_sp_gettime_ns(void);
void oracle_sp_enter_context(graphics_t *graphics);
void oracle_sp_leave_context(void);
gs_timer_t *oracle_sp_timer_create(void);
void oracle_sp_timer_destroy(gs_timer_t *timer);
void oracle_sp_timer_begin(gs_timer_t *timer);
void oracle_sp_timer_end(gs_timer_t *timer);
bool oracle_sp_timer_get_data(gs_timer_t *timer, uint64_t *ticks);
gs_timer_range_t *oracle_sp_range_create(void);
void oracle_sp_range_destroy(gs_timer_range_t *range);
void oracle_sp_range_begin(gs_timer_range_t *range);
void oracle_sp_range_end(gs_timer_range_t *range);
bool oracle_sp_range_get_data(gs_timer_range_t *range, bool *disjoint, uint64_t *frequency);
void oracle_sp_queue_task(enum obs_task_type type, obs_task_t task, void *param, bool wait);
uint64_t oracle_sp_last_async_ts(const obs_source_t *source);
void oracle_sp_async_counters(const obs_source_t *source, struct obs_source_async_counters *out);
void oracle_sp_audio_counters(const obs_source_t *source, struct obs_source_audio_counters *out);
bool oracle_sp_audio_filter_counters(obs_source_t *source, struct obs_source_audio_filter_counters *out);
void oracle_sp_encoder_profiler_enum(void (*cb)(void *param, const struct obs_encoder_profiler_info *info),
				     void *param);
void oracle_sp_set_encoder(size_t i, uint64_t serial, uint32_t name, uint32_t plugin, bool video, uint32_t ns,
			   uint32_t calls, uint32_t max_ns);
void oracle_sp_set_encoder_count(size_t num);
void oracle_sp_output_profiler_enum(void (*cb)(void *param, const struct obs_output_profiler_info *info), void *param);
void oracle_sp_set_output(size_t i, uint64_t serial, uint32_t name, uint32_t plugin, bool encoded, uint32_t ns,
			  uint32_t calls, uint32_t max_ns);
void oracle_sp_set_output_count(size_t num);
audio_t *oracle_sp_get_audio(void);
uint32_t oracle_sp_audio_sample_rate(const audio_t *audio);
void oracle_sp_profile_start(const char *name);
void oracle_sp_profile_end(const char *name);
void oracle_sp_blog(int log_level, const char *format, ...);
const char *oracle_sp_source_name(const obs_source_t *source);
void oracle_sp_signal(signal_handler_t *handler, const char *signal, calldata_t *params);
size_t oracle_sp_run_finished(void);
size_t oracle_sp_run_json(bool results, char *out, size_t cap);
const char *oracle_sp_owner_mod_name(const obs_source_t *source);
size_t oracle_sp_take_late_lines(char *out, size_t cap);
size_t oracle_sp_take_info_lines(char *out, size_t cap);
bool oracle_sp_sample_self(const obs_source_t *source, size_t frame, uint64_t *out, size_t cap, size_t *num);
void oracle_sp_reset(void);
void oracle_sp_set_clock_step(uint64_t step);
void oracle_sp_push_time(uint64_t t);
size_t oracle_sp_pending_times(void);
void oracle_sp_set_next_ticks(bool ok, uint64_t ticks);
void oracle_sp_set_range(bool disjoint, uint64_t frequency);
void oracle_sp_set_null_handles(bool null_handles);
long oracle_sp_context_depth(void);
size_t oracle_sp_warnings(void);
size_t oracle_sp_take_destroyed_timers(uintptr_t *out, size_t cap);
size_t oracle_sp_take_destroyed_ranges(uintptr_t *out, size_t cap);
obs_source_t *oracle_sp_source_new(uint32_t output_flags);
void oracle_sp_source_set_last_async_ts(obs_source_t *source, uint64_t ts);
void oracle_sp_source_set_async_counters(obs_source_t *source, uint32_t queued, uint32_t received, uint32_t dropped,
					 uint32_t refused);
void oracle_sp_source_set_audio_counters(obs_source_t *source, uint32_t queued, uint32_t buffering_ms, uint32_t dropped,
					 uint32_t restarts);
void oracle_sp_set_audio_rate(uint32_t sample_rate);
void oracle_sp_source_set_audio_filter_counters(obs_source_t *source, uint32_t ns, uint32_t calls, uint32_t max_ns);
void oracle_sp_source_free(obs_source_t *source);
void oracle_sp_state(bool *enabled, bool *gpu, uint8_t *idx, uintptr_t ranges[NUM_TEXTURES], uint64_t *samples);
size_t oracle_sp_frame_buffer_size(void);
bool oracle_sp_sample(const obs_source_t *source, size_t frame, uint8_t *frame_idx, uint64_t *tick, uint64_t *cpu,
		      size_t cpu_cap, size_t *cpu_num, uintptr_t *timers, size_t timers_cap, size_t *timers_num);
size_t oracle_sp_samples_count(void);
size_t oracle_sp_entries_count(void);
bool oracle_sp_entry_ring(const obs_source_t *source, int which, uint64_t *out, size_t cap, size_t *num, size_t *idx,
			  size_t *capacity);
void oracle_sp_ucirclebuf_run(size_t capacity, const uint64_t *values, size_t count, uint64_t *out, size_t *num,
			      size_t *idx);
void oracle_sp_calculate(uint64_t *tick, size_t tick_num, uint64_t *cpu, uint64_t *cpu_sum, size_t cpu_num,
			 uint64_t *gpu, uint64_t *gpu_sum, size_t gpu_num, bool gpu_on, uint64_t *frames,
			 size_t frames_num, struct profiler_result *result);
size_t oracle_sp_result_size(void);
size_t oracle_sp_result_align(void);
size_t oracle_sp_result_offset(int field);
size_t oracle_sp_ovi_fps_num_offset(void);
size_t oracle_sp_ovi_fps_den_offset(void);

/* source-profiler.c.h undefines FRAME_BUFFER_SIZE at its end; it is
 * NUM_TEXTURES. */

/* ------------------------------------------------------------------------- */
/* stand-ins */

#define SP_MAX_HANDLES 65536
#define SP_MAX_TIMES 65536
#define SP_MAX_LOG 65536

static struct obs_core sp_core;
struct obs_core *oracle_sp_obs = &sp_core;

static uint64_t sp_times[SP_MAX_TIMES];
/* With no scripted reading queued: a clock advancing by sp_clock_step (0
 * unless set, for the benchmark). */
static uint64_t sp_clock;
static uint64_t sp_clock_step;
static size_t sp_times_head;
static size_t sp_times_tail;

static uintptr_t sp_next_handle;
static bool sp_null_handles;
static bool sp_next_ticks_ok;
static uint64_t sp_next_ticks;
static bool sp_ticks_ok[SP_MAX_HANDLES];
static uint64_t sp_ticks[SP_MAX_HANDLES];
static bool sp_range_disjoint;
static uint64_t sp_range_frequency;

static long sp_context_depth;
static long sp_context_max_depth;
static size_t sp_warnings;
/* The late lines (#5903), each ended by a newline */
static struct dstr sp_late_lines;
/* The info lines: the plugin totals block (#5936) */
static struct dstr sp_info_lines;
/* source_profiler_run_finished signals (#5939) */
static size_t sp_run_finished;
static unsigned sp_source_count;
static uintptr_t sp_destroyed_timers[SP_MAX_LOG];
static size_t sp_destroyed_timers_num;
static uintptr_t sp_destroyed_ranges[SP_MAX_LOG];
static size_t sp_destroyed_ranges_num;
static uintptr_t sp_created_ranges[SP_MAX_LOG];
static size_t sp_created_ranges_num;

#define SP_HANDLE_BASE ((uintptr_t)0x9000)
#define SP_HANDLE_STEP ((uintptr_t)0x10)

uint64_t oracle_sp_gettime_ns(void)
{
	if (sp_times_head == sp_times_tail)
		return sp_clock += sp_clock_step;
	return sp_times[sp_times_head++ % SP_MAX_TIMES];
}

void oracle_sp_enter_context(graphics_t *graphics)
{
	UNUSED_PARAMETER(graphics);
	if (++sp_context_depth > sp_context_max_depth)
		sp_context_max_depth = sp_context_depth;
}

void oracle_sp_leave_context(void)
{
	sp_context_depth--;
}

static uintptr_t sp_handle(void)
{
	if (sp_null_handles)
		return 0;
	uintptr_t h = sp_next_handle;
	sp_next_handle += SP_HANDLE_STEP;
	return h;
}

static size_t sp_slot(uintptr_t h)
{
	return (size_t)((h - SP_HANDLE_BASE) / SP_HANDLE_STEP) % SP_MAX_HANDLES;
}

gs_timer_t *oracle_sp_timer_create(void)
{
	uintptr_t h = sp_handle();
	if (h) {
		sp_ticks_ok[sp_slot(h)] = sp_next_ticks_ok;
		sp_ticks[sp_slot(h)] = sp_next_ticks;
	}
	return (gs_timer_t *)h;
}

void oracle_sp_timer_destroy(gs_timer_t *timer)
{
	if (sp_destroyed_timers_num < SP_MAX_LOG)
		sp_destroyed_timers[sp_destroyed_timers_num++] = (uintptr_t)timer;
}

void oracle_sp_timer_begin(gs_timer_t *timer)
{
	UNUSED_PARAMETER(timer);
}

void oracle_sp_timer_end(gs_timer_t *timer)
{
	UNUSED_PARAMETER(timer);
}

bool oracle_sp_timer_get_data(gs_timer_t *timer, uint64_t *ticks)
{
	uintptr_t h = (uintptr_t)timer;
	if (!h || !sp_ticks_ok[sp_slot(h)])
		return false;
	*ticks = sp_ticks[sp_slot(h)];
	return true;
}

gs_timer_range_t *oracle_sp_range_create(void)
{
	uintptr_t h = sp_handle();
	if (sp_created_ranges_num < SP_MAX_LOG)
		sp_created_ranges[sp_created_ranges_num++] = h;
	return (gs_timer_range_t *)h;
}

void oracle_sp_range_destroy(gs_timer_range_t *range)
{
	if (sp_destroyed_ranges_num < SP_MAX_LOG)
		sp_destroyed_ranges[sp_destroyed_ranges_num++] = (uintptr_t)range;
}

void oracle_sp_range_begin(gs_timer_range_t *range)
{
	UNUSED_PARAMETER(range);
}

void oracle_sp_range_end(gs_timer_range_t *range)
{
	UNUSED_PARAMETER(range);
}

bool oracle_sp_range_get_data(gs_timer_range_t *range, bool *disjoint, uint64_t *frequency)
{
	UNUSED_PARAMETER(range);
	*disjoint = sp_range_disjoint;
	*frequency = sp_range_frequency;
	return true;
}

/* The graphics thread runs the task at its next execute_graphics_tasks;
 * the test's operations all stand for the graphics thread, so at once. */
void oracle_sp_queue_task(enum obs_task_type type, obs_task_t task, void *param, bool wait)
{
	UNUSED_PARAMETER(type);
	UNUSED_PARAMETER(wait);
	task(param);
}

uint64_t oracle_sp_last_async_ts(const obs_source_t *source)
{
	return source->async_last_rendered_ts;
}

/* The audio output's sample rate (#5996); 0 stands for no audio output */
static uint32_t sp_audio_rate;

audio_t *oracle_sp_get_audio(void)
{
	return sp_audio_rate ? (audio_t *)(uintptr_t)1 : NULL;
}

uint32_t oracle_sp_audio_sample_rate(const audio_t *audio)
{
	UNUSED_PARAMETER(audio);
	return sp_audio_rate;
}

void oracle_sp_set_audio_rate(uint32_t sample_rate)
{
	sp_audio_rate = sample_rate;
}

/* The source's audio queue counters (#5996), as the test set them; the
 * profiler fills in the sample rate */
void oracle_sp_audio_counters(const obs_source_t *source, struct obs_source_audio_counters *out)
{
	out->queued = (uint32_t)source->audio_queue_frames;
	out->sample_rate = 0;
	out->buffering_ms = (uint32_t)source->audio_buffering_added_ms;
	out->dropped = (uint32_t)source->audio_frames_dropped;
	out->restarts = (uint32_t)source->audio_restarts;
}

void oracle_sp_source_set_audio_counters(obs_source_t *source, uint32_t queued, uint32_t buffering_ms, uint32_t dropped,
					 uint32_t restarts)
{
	source->audio_queue_frames = (long)queued;
	source->audio_buffering_added_ms = (long)buffering_ms;
	source->audio_frames_dropped = (long)dropped;
	source->audio_restarts = (long)restarts;
}

/* A stand-in filter_audio: a source the test gave audio filter counters
 * is a filter with filter_audio (#6015) */
static struct obs_audio_data *sp_filter_audio(void *data, struct obs_audio_data *audio)
{
	UNUSED_PARAMETER(data);
	return audio;
}

/* The filter's counters (#6015), as the test set them; the slowest call
 * goes back to 0, as in the libobs reader */
bool oracle_sp_audio_filter_counters(obs_source_t *source, struct obs_source_audio_filter_counters *out)
{
	if (source->info.type != OBS_SOURCE_TYPE_FILTER || !source->info.filter_audio)
		return false;
	out->ns = (uint32_t)source->audio_filter_ns;
	out->calls = (uint32_t)source->audio_filter_calls;
	out->max_ns = (uint32_t)source->audio_filter_max_ns;
	source->audio_filter_max_ns = 0;
	return true;
}

/* The encoder list (#6046), as the test set it. A name or plugin is an index
 * into these tables; the last plugin is NULL. */
#define SP_MAX_ENCODERS 16
static const char *const sp_encoder_names[] = {"Video", "Audio", "Stream", "Record"};
static const char *const sp_encoder_plugins[] = {"obs-x264", "obs-ffmpeg", "obs-nvenc", NULL};
static struct obs_encoder_profiler_info sp_encoders[SP_MAX_ENCODERS];
static size_t sp_encoders_num;

/* As the libobs walk: each read puts an encoder's slowest call back to 0. */
void oracle_sp_encoder_profiler_enum(void (*cb)(void *param, const struct obs_encoder_profiler_info *info), void *param)
{
	for (size_t i = 0; i < sp_encoders_num; i++) {
		cb(param, &sp_encoders[i]);
		sp_encoders[i].max_ns = 0;
	}
}

void oracle_sp_set_encoder(size_t i, uint64_t serial, uint32_t name, uint32_t plugin, bool video, uint32_t ns,
			   uint32_t calls, uint32_t max_ns)
{
	if (i >= SP_MAX_ENCODERS)
		return;
	struct obs_encoder_profiler_info *e = &sp_encoders[i];
	e->serial = serial;
	e->name = sp_encoder_names[name % (sizeof(sp_encoder_names) / sizeof(*sp_encoder_names))];
	e->plugin = sp_encoder_plugins[plugin % (sizeof(sp_encoder_plugins) / sizeof(*sp_encoder_plugins))];
	e->video = video;
	e->ns = ns;
	e->calls = calls;
	e->max_ns = max_ns;
}

void oracle_sp_set_encoder_count(size_t num)
{
	sp_encoders_num = num < SP_MAX_ENCODERS ? num : SP_MAX_ENCODERS;
}

/* The output list (#6057), as the test set it, with its own name and plugin
 * tables; the last plugin is NULL. */
#define SP_MAX_OUTPUTS 16
static const char *const sp_output_names[] = {"Recording", "NDI", "Stream", "Virtual Camera"};
static const char *const sp_output_plugins[] = {"obs-ffmpeg", "obs-avip", "obs-outputs", NULL};
static struct obs_output_profiler_info sp_outputs[SP_MAX_OUTPUTS];
static size_t sp_outputs_num;

/* As the libobs walk: each read puts an output's slowest call back to 0. */
void oracle_sp_output_profiler_enum(void (*cb)(void *param, const struct obs_output_profiler_info *info), void *param)
{
	for (size_t i = 0; i < sp_outputs_num; i++) {
		cb(param, &sp_outputs[i]);
		sp_outputs[i].max_ns = 0;
	}
}

void oracle_sp_set_output(size_t i, uint64_t serial, uint32_t name, uint32_t plugin, bool encoded, uint32_t ns,
			  uint32_t calls, uint32_t max_ns)
{
	if (i >= SP_MAX_OUTPUTS)
		return;
	struct obs_output_profiler_info *o = &sp_outputs[i];
	o->serial = serial;
	o->name = sp_output_names[name % (sizeof(sp_output_names) / sizeof(*sp_output_names))];
	o->plugin = sp_output_plugins[plugin % (sizeof(sp_output_plugins) / sizeof(*sp_output_plugins))];
	o->encoded = encoded;
	o->ns = ns;
	o->calls = calls;
	o->max_ns = max_ns;
}

void oracle_sp_set_output_count(size_t num)
{
	sp_outputs_num = num < SP_MAX_OUTPUTS ? num : SP_MAX_OUTPUTS;
}

void oracle_sp_source_set_audio_filter_counters(obs_source_t *source, uint32_t ns, uint32_t calls, uint32_t max_ns)
{
	source->info.type = OBS_SOURCE_TYPE_FILTER;
	source->info.filter_audio = sp_filter_audio;
	source->audio_filter_ns = (long)ns;
	source->audio_filter_calls = (long)calls;
	source->audio_filter_max_ns = (long)max_ns;
}

/* The source's frame queue counters (#5992), as the test set them */
void oracle_sp_async_counters(const obs_source_t *source, struct obs_source_async_counters *out)
{
	out->queued = (uint32_t)source->async_queue_seen;
	out->received = (uint32_t)source->async_frames_received;
	out->dropped = (uint32_t)source->async_frames_dropped;
	out->refused = (uint32_t)source->async_frames_refused;
}

void oracle_sp_profile_start(const char *name)
{
	UNUSED_PARAMETER(name);
}

void oracle_sp_profile_end(const char *name)
{
	UNUSED_PARAMETER(name);
}

void oracle_sp_blog(int log_level, const char *format, ...)
{
	if (log_level == LOG_WARNING && strcmp(format, "GPU Timers were disjoint, discarding samples.") == 0)
		sp_warnings++;
	if (log_level == LOG_WARNING && strcmp(format, "%s") == 0) {
		va_list args;
		va_start(args, format);
		dstr_cat(&sp_late_lines, va_arg(args, const char *));
		dstr_cat(&sp_late_lines, "\n");
		va_end(args);
	}
	if (log_level == LOG_INFO && strcmp(format, "%s") == 0) {
		va_list args;
		va_start(args, format);
		dstr_cat(&sp_info_lines, va_arg(args, const char *));
		dstr_cat(&sp_info_lines, "\n");
		va_end(args);
	}
}

/* The global signal: the run-finished signal is counted (#5939). */
void oracle_sp_signal(signal_handler_t *handler, const char *signal, calldata_t *params)
{
	UNUSED_PARAMETER(handler);
	UNUSED_PARAMETER(params);
	if (signal && strcmp(signal, "source_profiler_run_finished") == 0)
		sp_run_finished++;
}

size_t oracle_sp_run_finished(void)
{
	return sp_run_finished;
}

/* The run's status or results JSON, copied as oracle_sp_take_late_lines
 * copies, and freed. */
size_t oracle_sp_run_json(bool results, char *out, size_t cap)
{
	char *json = results ? oracle_source_profiler_run_results_json() : oracle_source_profiler_run_status_json();
	const size_t len = json ? strlen(json) : 0;
	if (cap) {
		const size_t n = len < cap - 1 ? len : cap - 1;
		if (n)
			memcpy(out, json, n);
		out[n] = 0;
	}
	bfree(json);
	return len;
}

/* The name oracle_sp_source_new gave the source. */
const char *oracle_sp_source_name(const obs_source_t *source)
{
	return source ? source->context.name : NULL;
}

/* An async source comes from a plugin, the others from libobs. */
const char *oracle_sp_owner_mod_name(const obs_source_t *source)
{
	return source && (source->info.output_flags & OBS_SOURCE_ASYNC_VIDEO) == OBS_SOURCE_ASYNC_VIDEO
		       ? "oracle-plugin"
		       : NULL;
}

/* The late lines written since the last call, as one string. The length is
 * returned; out gets at most cap - 1 bytes and a NUL. */
size_t oracle_sp_take_late_lines(char *out, size_t cap)
{
	const size_t len = sp_late_lines.len;
	if (cap) {
		const size_t n = len < cap - 1 ? len : cap - 1;
		if (n)
			memcpy(out, sp_late_lines.array, n);
		out[n] = 0;
	}
	dstr_free(&sp_late_lines);
	return len;
}

/* The info lines written since the last call, as oracle_sp_take_late_lines
 * returns the late lines. */
size_t oracle_sp_take_info_lines(char *out, size_t cap)
{
	const size_t len = sp_info_lines.len;
	if (cap) {
		const size_t n = len < cap - 1 ? len : cap - 1;
		if (n)
			memcpy(out, sp_info_lines.array, n);
		out[n] = 0;
	}
	dstr_free(&sp_info_lines);
	return len;
}

/* ------------------------------------------------------------------------- */
/* test controls */

/* Everything back to the start of the process: no samples, no entries, no
 * timer ranges, every flag off, and the stand-ins cleared. */
void oracle_sp_reset(void)
{
	profiler_shutdown();
	sp_enabled = false;
	gpu_enabled = false;
	enable_next = false;
	gpu_enable_next = false;
	timer_idx = 0;
	pass_idx = 0;
	profiler_samples = 0;
	frame_interval = late_window = collected = 0;
	dstr_free(&sp_late_lines);
	dstr_free(&sp_info_lines);
	plugin_totals_clear();
	setting_enable = setting_gpu = run_active = run_gpu = false;
	video_fps_num = video_fps_den = 0;
	sp_run_finished = 0;

	sp_times_head = sp_times_tail = 0;
	sp_clock = sp_clock_step = 0;
	sp_next_handle = SP_HANDLE_BASE;
	sp_null_handles = false;
	sp_next_ticks_ok = true;
	sp_next_ticks = 0;
	memset(sp_ticks_ok, 0, sizeof(sp_ticks_ok));
	sp_range_disjoint = false;
	sp_range_frequency = 1000000000ULL;
	sp_context_depth = sp_context_max_depth = 0;
	sp_warnings = 0;
	sp_destroyed_timers_num = 0;
	sp_destroyed_ranges_num = 0;
	sp_created_ranges_num = 0;
	sp_encoders_num = 0;
	sp_outputs_num = 0;
}

void oracle_sp_set_clock_step(uint64_t step)
{
	sp_clock_step = step;
}

void oracle_sp_push_time(uint64_t t)
{
	sp_times[sp_times_tail++ % SP_MAX_TIMES] = t;
}

size_t oracle_sp_pending_times(void)
{
	return sp_times_tail - sp_times_head;
}

void oracle_sp_set_next_ticks(bool ok, uint64_t ticks)
{
	sp_next_ticks_ok = ok;
	sp_next_ticks = ticks;
}

void oracle_sp_set_range(bool disjoint, uint64_t frequency)
{
	sp_range_disjoint = disjoint;
	sp_range_frequency = frequency;
}

void oracle_sp_set_null_handles(bool null_handles)
{
	sp_null_handles = null_handles;
}

long oracle_sp_context_depth(void)
{
	return sp_context_depth;
}

size_t oracle_sp_warnings(void)
{
	return sp_warnings;
}

size_t oracle_sp_take_destroyed_timers(uintptr_t *out, size_t cap)
{
	size_t n = sp_destroyed_timers_num < cap ? sp_destroyed_timers_num : cap;
	memcpy(out, sp_destroyed_timers, n * sizeof(*out));
	sp_destroyed_timers_num = 0;
	return n;
}

size_t oracle_sp_take_destroyed_ranges(uintptr_t *out, size_t cap)
{
	size_t n = sp_destroyed_ranges_num < cap ? sp_destroyed_ranges_num : cap;
	memcpy(out, sp_destroyed_ranges, n * sizeof(*out));
	sp_destroyed_ranges_num = 0;
	return n;
}

obs_source_t *oracle_sp_source_new(uint32_t output_flags)
{
	obs_source_t *source = bzalloc(sizeof(struct obs_source));
	source->info.output_flags = output_flags;
	char name[32];
	snprintf(name, sizeof(name), "Source %u", sp_source_count++);
	source->context.name = bstrdup(name);
	return source;
}

void oracle_sp_source_set_last_async_ts(obs_source_t *source, uint64_t ts)
{
	source->async_last_rendered_ts = ts;
}

void oracle_sp_source_set_async_counters(obs_source_t *source, uint32_t queued, uint32_t received, uint32_t dropped,
					 uint32_t refused)
{
	source->async_queue_seen = (long)queued;
	source->async_frames_received = (long)received;
	source->async_frames_dropped = (long)dropped;
	source->async_frames_refused = (long)refused;
}

void oracle_sp_source_free(obs_source_t *source)
{
	bfree(source->context.name);
	bfree(source);
}

/* ------------------------------------------------------------------------- */
/* state */

void oracle_sp_state(bool *enabled, bool *gpu, uint8_t *idx, uintptr_t ranges[NUM_TEXTURES], uint64_t *samples)
{
	*enabled = sp_enabled;
	*gpu = gpu_enabled;
	*idx = timer_idx;
	for (size_t i = 0; i < NUM_TEXTURES; i++)
		ranges[i] = (uintptr_t)timer_ranges[i];
	*samples = profiler_samples;
}

size_t oracle_sp_frame_buffer_size(void)
{
	return NUM_TEXTURES;
}

/* A source's samples: false when it has none. frame selects the frame. */
bool oracle_sp_sample(const obs_source_t *source, size_t frame, uint8_t *frame_idx, uint64_t *tick, uint64_t *cpu,
		      size_t cpu_cap, size_t *cpu_num, uintptr_t *timers, size_t timers_cap, size_t *timers_num)
{
	struct source_samples *smp = NULL;
	HASH_FIND_PTR(hm_samples, &source, smp);
	if (!smp)
		return false;
	struct frame_sample *f = smp->frames[frame % NUM_TEXTURES];
	*frame_idx = smp->frame_idx;
	*tick = f->tick;
	*cpu_num = f->render_cpu.num;
	for (size_t i = 0; i < f->render_cpu.num && i < cpu_cap; i++)
		cpu[i] = f->render_cpu.array[i];
	*timers_num = f->render_timers.num;
	for (size_t i = 0; i < f->render_timers.num && i < timers_cap; i++)
		timers[i] = (uintptr_t)f->render_timers.array[i];
	return true;
}

/* A source's self times of one frame (#5890): false when it has none. */
bool oracle_sp_sample_self(const obs_source_t *source, size_t frame, uint64_t *out, size_t cap, size_t *num)
{
	struct source_samples *smp = NULL;
	HASH_FIND_PTR(hm_samples, &source, smp);
	if (!smp)
		return false;
	struct frame_sample *f = smp->frames[frame % NUM_TEXTURES];
	*num = f->render_self.num;
	for (size_t i = 0; i < f->render_self.num && i < cap; i++)
		out[i] = f->render_self.array[i];
	return true;
}

size_t oracle_sp_samples_count(void)
{
	return HASH_COUNT(hm_samples);
}

size_t oracle_sp_entries_count(void)
{
	return HASH_COUNT(hm_entries);
}

static const struct ucirclebuf *sp_ring(const struct profiler_entry *ent, int which)
{
	switch (which) {
	case 0:
		return &ent->tick;
	case 1:
		return &ent->render_cpu;
	case 2:
		return &ent->render_gpu;
	case 3:
		return &ent->render_cpu_sum;
	case 4:
		return &ent->render_gpu_sum;
	case 5:
		return &ent->async_frame_ts;
	default:
		return &ent->async_rendered_ts;
	}
}

/* One ring of a source's entry (0 tick, 1 render_cpu, 2 render_gpu,
 * 3 render_cpu_sum, 4 render_gpu_sum, 5 async_frame_ts, 6 async_rendered_ts):
 * false when it has no entry. */
bool oracle_sp_entry_ring(const obs_source_t *source, int which, uint64_t *out, size_t cap, size_t *num, size_t *idx,
			  size_t *capacity)
{
	struct profiler_entry *ent = NULL;
	HASH_FIND_PTR(hm_entries, &source, ent);
	if (!ent)
		return false;
	const struct ucirclebuf *buf = sp_ring(ent, which);
	*num = buf->num;
	*idx = buf->idx;
	*capacity = buf->capacity;
	for (size_t i = 0; i < buf->num && i < cap; i++)
		out[i] = buf->array[i];
	return true;
}

/* ucirclebuf on its own: init with capacity, push values, report. */
void oracle_sp_ucirclebuf_run(size_t capacity, const uint64_t *values, size_t count, uint64_t *out, size_t *num,
			      size_t *idx)
{
	struct ucirclebuf buf = {0};
	oracle_ucirclebuf_init(&buf, capacity);
	for (size_t i = 0; i < count; i++)
		oracle_ucirclebuf_push(&buf, values[i]);
	*num = buf.num;
	*idx = buf.idx;
	for (size_t i = 0; i < buf.num; i++)
		out[i] = buf.array[i];
	oracle_ucirclebuf_free(&buf);
}

/* calculate_tick / calculate_render / calculate_fps on hand-filled rings.
 * The rings point at the caller's arrays, which are read only, never pushed
 * or freed (non-const because struct ucirclebuf's array is). */
static struct ucirclebuf sp_view(uint64_t *values, size_t num)
{
	struct ucirclebuf buf = {.idx = num, .capacity = num, .num = num, .array = values};
	return buf;
}

void oracle_sp_calculate(uint64_t *tick, size_t tick_num, uint64_t *cpu, uint64_t *cpu_sum, size_t cpu_num,
			 uint64_t *gpu, uint64_t *gpu_sum, size_t gpu_num, bool gpu_on, uint64_t *frames,
			 size_t frames_num, struct profiler_result *result)
{
	struct profiler_entry ent;
	memset(&ent, 0, sizeof(ent));
	ent.tick = sp_view(tick, tick_num);
	ent.render_cpu = sp_view(cpu, cpu_num);
	ent.render_cpu_sum = sp_view(cpu_sum, cpu_num);
	ent.render_gpu = sp_view(gpu, gpu_num);
	ent.render_gpu_sum = sp_view(gpu_sum, gpu_num);
	struct ucirclebuf fps = sp_view(frames, frames_num);

	bool saved = gpu_enabled;
	gpu_enabled = gpu_on;
	calculate_tick(&ent, result);
	calculate_render(&ent, result);
	gpu_enabled = saved;
	calculate_fps(&fps, &result->async_input, &result->async_input_best, &result->async_input_worst);
}

/* profiler_result_t layout. */
size_t oracle_sp_result_size(void)
{
	return sizeof(profiler_result_t);
}

size_t oracle_sp_result_align(void)
{
	return _Alignof(profiler_result_t);
}

size_t oracle_sp_result_offset(int field)
{
	switch (field) {
	case 0:
		return offsetof(profiler_result_t, tick_avg);
	case 1:
		return offsetof(profiler_result_t, tick_max);
	case 2:
		return offsetof(profiler_result_t, render_avg);
	case 3:
		return offsetof(profiler_result_t, render_max);
	case 4:
		return offsetof(profiler_result_t, render_gpu_avg);
	case 5:
		return offsetof(profiler_result_t, render_gpu_max);
	case 6:
		return offsetof(profiler_result_t, render_sum);
	case 7:
		return offsetof(profiler_result_t, render_gpu_sum);
	case 8:
		return offsetof(profiler_result_t, async_input);
	case 9:
		return offsetof(profiler_result_t, async_rendered);
	case 10:
		return offsetof(profiler_result_t, async_input_best);
	case 11:
		return offsetof(profiler_result_t, async_input_worst);
	case 12:
		return offsetof(profiler_result_t, async_rendered_best);
	default:
		return offsetof(profiler_result_t, async_rendered_worst);
	}
}

/* The head of struct obs_video_info the Rust shim reads. */
size_t oracle_sp_ovi_fps_num_offset(void)
{
	return offsetof(struct obs_video_info, fps_num);
}

size_t oracle_sp_ovi_fps_den_offset(void)
{
	return offsetof(struct obs_video_info, fps_den);
}

/* The GPU memory size helper the libobs create paths share (#6087):
 * rust/obs-core's texture_bytes() is the same arithmetic. */
#include "graphics/gs-memory-size.h"

uint64_t oracle_gs_memory_texture_bytes(uint32_t width, uint32_t height, uint32_t depth, uint32_t bits_per_pixel,
					uint32_t levels);
uint64_t oracle_gs_memory_texture_bytes(uint32_t width, uint32_t height, uint32_t depth, uint32_t bits_per_pixel,
					uint32_t levels)
{
	return gs_memory_texture_bytes(width, height, depth, bits_per_pixel, levels);
}
