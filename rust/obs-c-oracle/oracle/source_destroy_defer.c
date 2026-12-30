/* Tier 3: the unchanged extracted obs_source_destroy_defer()
 * (libobs/obs-source-destroy-defer.c.h) over the real private layout, and
 * the production field adapters the Rust export calls
 * (obs-source-destroy-defer-fields.c.h, defined once, here).
 *
 * The caller passes the same fixture memory to the C run and the Rust run
 * of one case, and the core global is a per-thread stand-in core, so every
 * pointer the source holds is the same number in both runs: the source's
 * bytes compare as they are.
 * Both sides reach the same recording stand-ins for the context wait, the
 * signal, the type's destroy, the log (formatted), the monitor, the hotkey
 * unregistrations, the frame destroy, the graphics context, the texrender
 * and texture destroys, bfree(), deque_free(), the resampler,
 * obs_transition_free(), the list frees, the mutex destroys, the settings
 * release and the context free, so the log of calls compares exactly. The
 * cached frames' reference counts are real atomics. A stand-in call can
 * rewrite the source's data, cache count, texrenders, type and owned-id
 * flag, which the C reads after calls. The real calls run through the real
 * core in test_source_destroy_defer_state. */
#define _NO_CRT_STDIO_INLINE
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"
#include "source_async_frames.h"

#define SDD_LOG 4096
#define SDD_CACHE 6

/* One case, mirrored by the Rust test (#[repr(C)]). */
struct sdd_case {
	uint8_t noise;
	uint8_t with_data;
	uint8_t private_source;
	uint8_t owns_info_id;
	/* Bit 0 async, 1 previous async, 2 filter, 3 colour space. */
	uint8_t texrenders;
	/* A bit per plane: async_textures[plane] set. */
	uint8_t textures;
	/* A bit per plane: async_prev_textures[plane] set. */
	uint8_t prev_textures;
	/* A bit per plane: audio_data.data[plane] set. */
	uint8_t audio_planes;
	uint8_t with_preload;
	uint8_t clobber_data;
	uint8_t clobber_owns;
	uint8_t clobber_texrenders;
	uint32_t type;
	/* Up to SDD_CACHE. */
	uint32_t cache;
	/* A bit per cached frame: its last reference (refs 1), else refs 2. */
	uint32_t last_refs;
	uint32_t clobber_type;
	uint32_t clobber_cache;
	/* The stand-in call (from 0) after which the source changes, or -1. */
	int64_t clobber_at;
};

struct sdd_fixture {
	struct obs_source source;
	struct obs_source_frame frames[SDD_CACHE];
	struct async_frame cache[SDD_CACHE];
	char data_s;
	char monitor_s;
	char graphics_s;
	char texrender_s[4];
	char texture_s[MAX_AV_PLANES];
	char prev_texture_s[MAX_AV_PLANES];
	char audio_s[MAX_AV_PLANES];
	char resampler_s;
	char output_s;
	char mix_s;
	char preload_s;
	char settings_s;
	char id_s;
	char uid_s;
	char name[8];
	struct sdd_case c;
	long calls;
	char log[SDD_LOG];
	size_t log_len;
	bool overflow;
};

/* Per thread: the Rust test harness runs cases on several threads. The
 * fixture is the caller's (not thread-local storage, which glibc carves out
 * of every thread's stack). */
static _Thread_local struct sdd_fixture *sdd_fx;
static _Thread_local struct obs_core *sdd_obs;

static void sdd_put(const char *text)
{
	struct sdd_fixture *f = sdd_fx;
	size_t len = strlen(text);
	if (f->log_len + len >= SDD_LOG) {
		f->overflow = true;
		return;
	}
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void sdd_put_u(unsigned long long value)
{
	char digits[24];
	size_t at = sizeof(digits) - 1;
	digits[at] = '\0';
	do {
		digits[--at] = (char)('0' + value % 10);
		value /= 10;
	} while (value && at);
	sdd_put(digits + at);
}

/* "<prefix><index>" when `pointer` is element `index` of `base`. */
static bool sdd_indexed(const void *pointer, const void *base, size_t size, size_t count, const char *prefix, char *out,
			size_t out_size)
{
	uintptr_t p = (uintptr_t)pointer;
	uintptr_t b = (uintptr_t)base;
	if (p < b || p >= b + size * count || (p - b) % size != 0)
		return false;
	snprintf(out, out_size, "%s%u", prefix, (unsigned)((p - b) / size));
	return true;
}

/* The name of one of the fixture's objects, or "?". */
static const char *sdd_name(const void *pointer)
{
	static _Thread_local char indexed[16];
	struct sdd_fixture *f = sdd_fx;
	struct obs_source *s = &f->source;
	const struct {
		const void *pointer;
		const char *name;
	} known[] = {
		{s, "source"},
		{&f->data_s, "data"},
		{&f->monitor_s, "monitor"},
		{&f->graphics_s, "graphics"},
		{&f->resampler_s, "resampler"},
		{&f->output_s, "out"},
		{&f->mix_s, "mix"},
		{&f->preload_s, "preload"},
		{&f->settings_s, "settings"},
		{&f->id_s, "id"},
		{&f->uid_s, "uid"},
		{&s->audio_actions.da, "audio_actions"},
		{&s->audio_cb_list.da, "audio_cb_list"},
		{&s->caption_cb_list.da, "caption_cb_list"},
		{&s->async_cache.da, "async_cache"},
		{&s->async_frames.da, "async_frames"},
		{&s->filters.da, "filters"},
		{&s->media_actions.da, "media_actions"},
		{&s->filter_mutex, "filter_mutex"},
		{&s->audio_actions_mutex, "audio_actions_mutex"},
		{&s->audio_buf_mutex, "audio_buf_mutex"},
		{&s->audio_cb_mutex, "audio_cb_mutex"},
		{&s->audio_mutex, "audio_mutex"},
		{&s->caption_cb_mutex, "caption_cb_mutex"},
		{&s->async_mutex, "async_mutex"},
		{&s->media_actions_mutex, "media_actions_mutex"},
		{&s->settings_mutex, "settings_mutex"},
	};
	if (pointer == NULL)
		return "null";
	/* The context is the source's first member: one address. */
	for (size_t i = 0; i < sizeof(known) / sizeof(known[0]); i++) {
		if (pointer == known[i].pointer)
			return known[i].name;
	}
	if (sdd_indexed(pointer, f->texrender_s, 1, 4, "tr", indexed, sizeof(indexed)) ||
	    sdd_indexed(pointer, f->texture_s, 1, MAX_AV_PLANES, "tx", indexed, sizeof(indexed)) ||
	    sdd_indexed(pointer, f->prev_texture_s, 1, MAX_AV_PLANES, "ptx", indexed, sizeof(indexed)) ||
	    sdd_indexed(pointer, f->audio_s, 1, MAX_AV_PLANES, "a", indexed, sizeof(indexed)) ||
	    sdd_indexed(pointer, s->audio_input_buf, sizeof(s->audio_input_buf[0]), MAX_AUDIO_CHANNELS, "in", indexed,
			sizeof(indexed)) ||
	    sdd_indexed(pointer, f->frames, sizeof(f->frames[0]), SDD_CACHE, "frame", indexed, sizeof(indexed)))
		return indexed;
	return "?";
}

static void sdd_set_texrenders(uint8_t bits)
{
	struct sdd_fixture *f = sdd_fx;
	f->source.async_texrender = bits & 1 ? (gs_texrender_t *)&f->texrender_s[0] : NULL;
	f->source.async_prev_texrender = bits & 2 ? (gs_texrender_t *)&f->texrender_s[1] : NULL;
	f->source.filter_texrender = bits & 4 ? (gs_texrender_t *)&f->texrender_s[2] : NULL;
	f->source.color_space_texrender = bits & 8 ? (gs_texrender_t *)&f->texrender_s[3] : NULL;
}

/* Counts the call and rewrites the data, the cache count, the texrenders,
 * the type and the owned-id flag after the chosen one. */
static void sdd_after(void)
{
	struct sdd_fixture *f = sdd_fx;
	if (f->calls++ == f->c.clobber_at) {
		f->source.context.data = f->c.clobber_data ? &f->data_s : NULL;
		f->source.async_cache.num = f->c.clobber_cache > SDD_CACHE ? SDD_CACHE : f->c.clobber_cache;
		sdd_set_texrenders(f->c.clobber_texrenders);
		f->source.info.type = (enum obs_source_type)f->c.clobber_type;
		f->source.owns_info_id = f->c.clobber_owns;
		sdd_put("!;");
	}
}

static void sdd_call(const char *name, const void *a)
{
	sdd_put(name);
	sdd_put("(");
	sdd_put(sdd_name(a));
	sdd_put(");");
	sdd_after();
}

static void sdd_context_wait(struct obs_context_data *context)
{
	sdd_call("W", context);
}

static void sdd_dosignal(struct obs_source *source, const char *signal_obs, const char *signal_source)
{
	sdd_put("S(");
	sdd_put(sdd_name(source));
	sdd_put(",");
	sdd_put(signal_obs);
	sdd_put(",");
	sdd_put(signal_source);
	sdd_put(");");
	sdd_after();
}

static void sdd_type_destroy(void *data)
{
	sdd_call("D", data);
}

#if defined(__GNUC__) || defined(__clang__)
static void sdd_blog(int level, const char *format, ...) __attribute__((format(printf, 2, 3)));
#endif
static void sdd_blog(int level, const char *format, ...)
{
	char message[128];
	va_list args;
	va_start(args, format);
	vsnprintf(message, sizeof(message), format, args);
	va_end(args);
	sdd_put("B(");
	sdd_put_u((unsigned long long)level);
	sdd_put(",");
	sdd_put(message);
	sdd_put(");");
	sdd_after();
}

static void sdd_monitor_destroy(struct audio_monitor *monitor)
{
	sdd_call("M", monitor);
}

static void sdd_mmix_remove(struct monitoring_mix_data *mix_data, struct monitoring_mix_source *mix_source)
{
	(void)mix_data;
	(void)mix_source;
}

static void sdd_hotkey(const char *name, size_t id)
{
	sdd_put(name);
	sdd_put("(");
	sdd_put_u((unsigned long long)id);
	sdd_put(");");
	sdd_after();
}

static void sdd_hotkey_unregister(obs_hotkey_id id)
{
	sdd_hotkey("K", id);
}

static void sdd_hotkey_pair_unregister(obs_hotkey_pair_id id)
{
	sdd_hotkey("KP", id);
}

static void sdd_frame_destroy(struct obs_source_frame *frame)
{
	sdd_call("FD", frame);
}

static void sdd_enter_context(graphics_t *graphics)
{
	sdd_call("GE", graphics);
}

static void sdd_leave_context(void)
{
	sdd_put("GL;");
	sdd_after();
}

static void sdd_texrender_destroy(gs_texrender_t *texrender)
{
	sdd_call("TR", texrender);
}

static void sdd_texture_destroy(gs_texture_t *texture)
{
	sdd_call("TX", texture);
}

static void sdd_bfree(void *pointer)
{
	sdd_call("BF", pointer);
}

/* deque_free() without the bfree() of the fixture's sentinel. */
static void sdd_deque_free(struct deque *dq)
{
	sdd_put("DQ(");
	sdd_put(sdd_name(dq));
	sdd_put(");");
	memset(dq, 0, sizeof(*dq));
	sdd_after();
}

static void sdd_resampler_destroy(audio_resampler_t *resampler)
{
	sdd_call("RS", resampler);
}

static void sdd_transition_free(obs_source_t *transition)
{
	sdd_call("TF", transition);
}

/* The slot of the walks holds noise, which nothing here follows. */
static void sdd_filter_walks_free(obs_source_t *source)
{
	sdd_call("WF", source);
}

/* darray_free() without the bfree() of the fixture's noise. */
static void sdd_darray_free(struct darray *da)
{
	sdd_put("F(");
	sdd_put(sdd_name(da));
	sdd_put(");");
	da->array = NULL;
	da->num = 0;
	da->capacity = 0;
	sdd_after();
}

static int sdd_mutex_destroy(pthread_mutex_t *mutex)
{
	sdd_call("X", mutex);
	return 0;
}

static void sdd_data_release(obs_data_t *data)
{
	sdd_call("DR", data);
}

static void sdd_context_data_free(struct obs_context_data *context)
{
	sdd_call("CF", context);
}

#pragma push_macro("pthread_mutex_destroy")
#undef pthread_mutex_destroy
#define pthread_mutex_destroy sdd_mutex_destroy
#define obs sdd_obs
#define obs_context_wait sdd_context_wait
#define obs_source_dosignal sdd_dosignal
#define blog sdd_blog
#define audio_monitor_destroy sdd_monitor_destroy
#define monitoring_mix_remove_source sdd_mmix_remove
#define obs_hotkey_unregister sdd_hotkey_unregister
#define obs_hotkey_pair_unregister sdd_hotkey_pair_unregister
#define obs_source_frame_destroy sdd_frame_destroy
#define gs_enter_context sdd_enter_context
#define gs_leave_context sdd_leave_context
#define gs_texrender_destroy sdd_texrender_destroy
#define gs_texture_destroy sdd_texture_destroy
#define bfree sdd_bfree
#define deque_free sdd_deque_free
#define audio_resampler_destroy sdd_resampler_destroy
#define obs_transition_free sdd_transition_free
#define darray_free sdd_darray_free
#define obs_source_filter_walks_free sdd_filter_walks_free
#define obs_data_release sdd_data_release
#define obs_context_data_free sdd_context_data_free
void oracle_obs_source_destroy_defer(struct obs_source *source);
#define obs_source_destroy_defer oracle_obs_source_destroy_defer
#include "source-destroy-defer.inc"
#undef obs_source_destroy_defer
#include "source_destroy_defer_fields.inc"
#undef pthread_mutex_destroy
#undef obs
#undef obs_context_wait
#undef obs_source_dosignal
#undef blog
#undef audio_monitor_destroy
#undef monitoring_mix_remove_source
#undef obs_hotkey_unregister
#undef obs_hotkey_pair_unregister
#undef obs_source_frame_destroy
#undef gs_enter_context
#undef gs_leave_context
#undef gs_texrender_destroy
#undef gs_texture_destroy
#undef bfree
#undef deque_free
#undef audio_resampler_destroy
#undef obs_transition_free
#undef darray_free
#undef obs_source_filter_walks_free
#undef obs_data_release
#undef obs_context_data_free
#pragma pop_macro("pthread_mutex_destroy")

/* The same recorders behind the Rust export's owner of the async frames. */
static const struct oracle_async_frames_hooks sdd_hooks = {
	.destroy = sdd_frame_destroy,
	.free_array = sdd_darray_free,
};

typedef void (*sdd_destroy_fn)(struct obs_source *source);

size_t oracle_sdd_source_size(void);
size_t oracle_sdd_source_size(void)
{
	return sizeof(struct obs_source);
}

size_t oracle_sdd_case_size(void);
size_t oracle_sdd_case_size(void)
{
	return sizeof(struct sdd_case);
}

size_t oracle_sdd_cache_max(void);
size_t oracle_sdd_cache_max(void)
{
	return SDD_CACHE;
}

size_t oracle_sdd_fixture_size(void);
size_t oracle_sdd_fixture_size(void)
{
	return sizeof(struct sdd_fixture);
}

/* One obs_source_destroy_defer() on a noise-filled real-layout source in
 * `fixture` (`fixture_size` bytes, 16-aligned, the same for both runs of a
 * case) and a zeroed stand-in core; `fn` NULL runs the original C. Writes
 * the log, the source's bytes (`source_size`) and each cached frame's
 * reference count (`SDD_CACHE`); false when a size is wrong or a buffer
 * overflowed. */
bool oracle_sdd_run(sdd_destroy_fn fn, const struct sdd_case *c, void *fixture, size_t fixture_size, char *log,
		    size_t log_size, uint8_t *source_bytes, size_t source_size, int64_t *refs, size_t refs_count);
bool oracle_sdd_run(sdd_destroy_fn fn, const struct sdd_case *c, void *fixture, size_t fixture_size, char *log,
		    size_t log_size, uint8_t *source_bytes, size_t source_size, int64_t *refs, size_t refs_count)
{
	struct sdd_fixture *f = fixture;
	if (!f || fixture_size != sizeof(*f) || (uintptr_t)fixture % _Alignof(struct sdd_fixture) != 0 ||
	    source_size != sizeof(f->source) || refs_count != SDD_CACHE)
		return false;
	struct obs_core *core = calloc(1, sizeof(*core));
	if (!core)
		return false;
	memset(f, c->noise, sizeof(*f));
	sdd_fx = f;
	f->c = *c;
	struct obs_source *s = &f->source;
	s->context.data = c->with_data ? &f->data_s : NULL;
	s->context.private = c->private_source;
	memcpy(f->name, "src", 4);
	s->context.name = f->name;
	s->info.destroy = sdd_type_destroy;
	s->info.type = (enum obs_source_type)c->type;
	s->info.id = &f->id_s;
	s->info.unversioned_id = &f->uid_s;
	s->owns_info_id = c->owns_info_id;
	s->monitor = (struct audio_monitor *)&f->monitor_s;
	s->push_to_talk_key = 11;
	s->push_to_mute_key = 12;
	s->mute_unmute_key = 13;
	s->monitor_on_off_key = 14;
	for (size_t i = 0; i < SDD_CACHE; i++) {
		f->frames[i].refs = c->last_refs & (1u << i) ? 1 : 2;
		f->cache[i].frame = &f->frames[i];
	}
	s->async_cache.array = f->cache;
	s->async_cache.num = c->cache > SDD_CACHE ? SDD_CACHE : c->cache;
	sdd_set_texrenders(c->texrenders);
	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		s->async_textures[i] = c->textures & (1u << i) ? (gs_texture_t *)&f->texture_s[i] : NULL;
		s->async_prev_textures[i] = c->prev_textures & (1u << i) ? (gs_texture_t *)&f->prev_texture_s[i] : NULL;
		s->audio_data.data[i] = c->audio_planes & (1u << i) ? (uint8_t *)&f->audio_s[i] : NULL;
	}
	s->resampler = (audio_resampler_t *)&f->resampler_s;
	s->audio_output_buf[0][0] = (float *)&f->output_s;
	s->audio_mix_buf[0] = (float *)&f->mix_s;
	s->async_preload_frame = c->with_preload ? (struct obs_source_frame *)&f->preload_s : NULL;
	s->private_settings = (obs_data_t *)&f->settings_s;
	core->video.graphics = (graphics_t *)&f->graphics_s;
	f->calls = 0;
	f->log[0] = '\0';
	f->log_len = 0;
	f->overflow = false;
	sdd_obs = core;

	oracle_async_frames_set_hooks(&sdd_hooks);
	if (fn)
		fn(s);
	else
		oracle_obs_source_destroy_defer(s);

	oracle_async_frames_set_hooks(NULL);
	sdd_obs = NULL;
	sdd_fx = NULL;
	free(core);
	memcpy(source_bytes, s, sizeof(*s));
	for (size_t i = 0; i < SDD_CACHE; i++)
		refs[i] = (int64_t)f->frames[i].refs;

	bool ok = !f->overflow && f->log_len < log_size;
	if (ok)
		memcpy(log, f->log, f->log_len + 1);
	return ok;
}
