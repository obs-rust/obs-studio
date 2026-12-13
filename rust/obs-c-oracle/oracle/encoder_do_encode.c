/* Tier 3 (#6690): the unchanged do_encode() of
 * libobs/obs-encoder-do-encode.c.h, renamed oracle_do_encode(), against the
 * Rust export.
 *
 * Both run over the same real-layout objects: a struct obs_encoder with a
 * name, plugin data, settings, a profiler name (or none), the
 * reconfigure_requested flag, a timebase, a frame rate divisor, an
 * encoder_packet_times array the Rust test scripts and recording
 * info.update() and info.encode(), and a struct encoder_frame with a PTS.
 * The export reaches them through the production adapter
 * (libobs/obs-encoder-do-encode-fields.c.h, compiled here under its own
 * names, the one definition of each adapter in the oracle library). The
 * timebase helper is the C original (oracle/encoder_packet_ts.c). Recording
 * stand-ins take the place of profile_start() and profile_end() (the
 * name's text), profile_store_name() (the formatted text) and the name
 * store, the settings and encode timers of the source profiler (start and
 * end, with the start they get back), os_gettime_ns() (a clock that
 * steps), the plugin's update() and encode() (what they get: the plugin
 * data, the settings, the frame, every field of the packet and the
 * received flag) and send_off_encoder_packet() (success, received, every
 * field of the packet, whether it is the packet encode() filled, and the
 * timing array then). After the call the log gets the return value, the
 * flag, the profiler name and the timing array (count and every field).
 * Planted mutants of the original run through the same probe. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define DE_TLS __declspec(thread)
#else
#define DE_TLS _Thread_local
#endif

#define DE_LOG_MAX 32
#define DE_TIMES_MAX 4

enum de_op {
	OP_PROFILE_START = 1,
	OP_PROFILE_END,
	OP_NAME_STORE,
	OP_STORE_NAME,
	OP_SETTINGS_BEGIN,
	OP_SETTINGS_END,
	OP_UPDATE,
	OP_TIME,
	OP_ENCODER_BEGIN,
	OP_ENCODER_END,
	OP_ENCODE,
	OP_SEND_OFF,
	OP_RESULT,
	OP_TIMES,
};

/* One call as the Rust test scripts it. */
struct de_script {
	int64_t frame_pts;
	uint64_t frame_cts;
	uint32_t timebase_num;
	uint32_t timebase_den;
	uint32_t divisor;
	/* Entries already in encoder_packet_times. */
	uint8_t times_num;
	uint8_t name_set;
	uint8_t reconfigure;
	uint8_t has_cts;
	uint8_t success;
	uint8_t received;
	/* Whether encode() writes *received at all. */
	uint8_t writes_received;
	uint8_t pad[5];
};

struct de_entry {
	unsigned op;
	int64_t v[4];
};

struct de_log {
	unsigned count;
	struct de_entry entries[DE_LOG_MAX];
};

struct de_run {
	struct de_log *log;
	const struct de_script *script;
	struct obs_encoder *encoder;
	struct encoder_frame *frame;
	struct encoder_packet *encoded;
	uint64_t clock;
	uint64_t timer;
};

static DE_TLS struct de_run *current_run;

static void record(unsigned op, int64_t a, int64_t b, int64_t c, int64_t d)
{
	struct de_log *log = current_run->log;
	if (log->count < DE_LOG_MAX) {
		struct de_entry *e = &log->entries[log->count];
		e->op = op;
		e->v[0] = a;
		e->v[1] = b;
		e->v[2] = c;
		e->v[3] = d;
	}
	log->count++;
}

/* FNV-1a over the bytes. */
static int64_t digest(const void *data, size_t size)
{
	const uint8_t *bytes = data;
	uint64_t h = 0xcbf29ce484222325ULL;
	for (size_t i = 0; i < size; i++) {
		h ^= bytes[i];
		h *= 0x100000001b3ULL;
	}
	return (int64_t)h;
}

static int64_t text_digest(const char *text)
{
	return text ? digest(text, strlen(text)) : -1;
}

/* Field by field (a packet has padding), the encoder as whether it is the
 * run's. */
static int64_t packet_digest(const struct encoder_packet *p)
{
	int64_t fields[14] = {
		(int64_t)(uintptr_t)p->data,
		(int64_t)p->size,
		p->pts,
		p->dts,
		p->timebase_num,
		p->timebase_den,
		(int64_t)p->type,
		(int64_t)p->keyframe,
		p->dts_usec,
		p->sys_dts_usec,
		(int64_t)p->priority,
		(int64_t)p->drop_priority,
		(int64_t)p->track_idx,
		p->encoder == NULL                   ? 0
		: p->encoder == current_run->encoder ? 1
						     : 2,
	};
	return digest(fields, sizeof(fields));
}

static int64_t times_digest(const struct obs_encoder *e)
{
	int64_t h = 0;
	for (size_t i = 0; i < e->encoder_packet_times.num; i++) {
		const struct encoder_packet_time *t = &e->encoder_packet_times.array[i];
		int64_t fields[5] = {t->pts, (int64_t)t->cts, (int64_t)t->fer, (int64_t)t->ferc, (int64_t)t->pir};
		h = h * 31 + digest(fields, sizeof(fields));
	}
	return h;
}

static void de_profile_start(const char *name)
{
	record(OP_PROFILE_START, text_digest(name), 0, 0, 0);
}

static void de_profile_end(const char *name)
{
	record(OP_PROFILE_END, text_digest(name), 0, 0, 0);
}

static char de_store_sentinel;

static profiler_name_store_t *de_name_store(void)
{
	record(OP_NAME_STORE, 0, 0, 0, 0);
	return (profiler_name_store_t *)&de_store_sentinel;
}

static DE_TLS char de_stored[64];

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static const char *de_profile_store_name(profiler_name_store_t *store, const char *format, ...)
{
	char text[64];
	va_list args;
	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	record(OP_STORE_NAME, store == (profiler_name_store_t *)&de_store_sentinel, text_digest(text), 0, 0);
	snprintf(de_stored, sizeof(de_stored), "%s", text);
	return de_stored;
}

static uint64_t de_settings_begin(void)
{
	uint64_t start = ++current_run->timer * 7;
	record(OP_SETTINGS_BEGIN, (int64_t)start, 0, 0, 0);
	return start;
}

static void de_settings_end(const obs_encoder_t *encoder, enum source_profiler_settings_call call, uint64_t start)
{
	record(OP_SETTINGS_END, encoder == current_run->encoder, (int64_t)call, (int64_t)start, 0);
}

static uint64_t de_encoder_begin(void)
{
	uint64_t start = ++current_run->timer * 11;
	record(OP_ENCODER_BEGIN, (int64_t)start, 0, 0, 0);
	return start;
}

static void de_encoder_end(struct obs_encoder *encoder, uint64_t start)
{
	record(OP_ENCODER_END, encoder == current_run->encoder, (int64_t)start, 0, 0);
}

static uint64_t de_gettime(void)
{
	uint64_t now = ++current_run->clock * 1000;
	record(OP_TIME, (int64_t)now, 0, 0, 0);
	return now;
}

static char de_payload[4] = "pkt";
static char de_data;

static bool de_update(void *data, obs_data_t *settings)
{
	struct de_run *run = current_run;
	record(OP_UPDATE, data == &de_data, settings == run->encoder->context.settings, 0, 0);
	return true;
}

static bool de_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	struct de_run *run = current_run;
	record(OP_ENCODE, (int64_t)(data == &de_data) | (int64_t)(frame == run->frame) << 1 | (int64_t)*received << 2,
	       packet_digest(packet), (int64_t)run->encoder->encoder_packet_times.num, 0);
	run->encoded = packet;
	packet->data = (uint8_t *)de_payload;
	packet->size = 3;
	packet->pts = frame->pts;
	packet->dts = frame->pts - 1;
	packet->type = OBS_ENCODER_VIDEO;
	packet->keyframe = true;
	if (run->script->writes_received)
		*received = run->script->received != 0;
	return run->script->success != 0;
}

static void de_send_off(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt)
{
	struct de_run *run = current_run;
	record(OP_SEND_OFF,
	       (int64_t)success | (int64_t)received << 1 | (int64_t)(encoder == run->encoder) << 2 |
		       (int64_t)(pkt == run->encoded) << 3,
	       packet_digest(pkt), (int64_t)encoder->encoder_packet_times.num, times_digest(encoder));
}

/* The original and the adapter, their calls the stand-ins. */
#define profile_start de_profile_start
#define profile_end de_profile_end
#define profile_store_name de_profile_store_name
#define obs_get_profiler_name_store de_name_store
#define obs_settings_profiler_begin de_settings_begin
#define obs_encoder_settings_profiler_end de_settings_end
#define obs_encoder_profiler_begin de_encoder_begin
#define obs_encoder_profiler_end de_encoder_end
#define os_gettime_ns de_gettime
#define send_off_encoder_packet de_send_off
#define obs_encoder_packet_ts_timebase oracle_obs_encoder_packet_ts_timebase

struct obs_encoder_packet_timebase oracle_obs_encoder_packet_ts_timebase(uint32_t timebase_num, uint32_t timebase_den,
									 uint32_t frame_rate_divisor);

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-encoder-do-encode-fields.c.h"

bool oracle_do_encode(struct obs_encoder *encoder, struct encoder_frame *frame, const uint64_t *frame_cts);
#define do_encode oracle_do_encode
#include "libobs/obs-encoder-do-encode.c.h"
#undef do_encode

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool keep_reconfigure;
	bool update_always;
	bool fer_after_encode;
	bool ferc_on_failure;
	bool no_divisor;
	bool no_packet_encoder;
	bool always_received;
	bool return_true;
	bool store_name_always;
	bool skip_profile_end;
	bool cts_entry_first;
};

static DE_TLS const struct mutant_shape *current_shape;

static bool mutant_do_encode(struct obs_encoder *encoder, struct encoder_frame *frame, const uint64_t *frame_cts)
{
	const struct mutant_shape *m = current_shape;
	profile_start(do_encode_name);
	if (m->store_name_always || !encoder->profile_encoder_encode_name)
		encoder->profile_encoder_encode_name =
			profile_store_name(obs_get_profiler_name_store(), "encode(%s)", encoder->context.name);

	struct encoder_packet pkt = {0};
	bool received = false;
	bool success;
	uint64_t fer_ts = 0;

	if (m->update_always || encoder->reconfigure_requested) {
		if (!m->keep_reconfigure)
			encoder->reconfigure_requested = false;
		const uint64_t start = obs_settings_profiler_begin();
		encoder->info.update(encoder->context.data, encoder->context.settings);
		obs_encoder_settings_profiler_end(encoder, SOURCE_PROFILER_SETTINGS_UPDATE, start);
	}

	struct obs_encoder_packet_timebase timebase = obs_encoder_packet_ts_timebase(
		encoder->timebase_num, encoder->timebase_den, m->no_divisor ? 1 : encoder->frame_rate_divisor);
	pkt.timebase_num = timebase.num;
	pkt.timebase_den = timebase.den;
	if (!m->no_packet_encoder)
		pkt.encoder = encoder;

	if (!m->fer_after_encode)
		fer_ts = os_gettime_ns();

	struct encoder_packet_time *early = NULL;
	if (m->cts_entry_first && frame_cts)
		early = da_push_back_new(encoder->encoder_packet_times);

	profile_start(encoder->profile_encoder_encode_name);
	const uint64_t profiler_start = obs_encoder_profiler_begin();
	success = encoder->info.encode(encoder->context.data, frame, &pkt, &received);
	obs_encoder_profiler_end(encoder, profiler_start);
	profile_end(encoder->profile_encoder_encode_name);

	if (m->fer_after_encode)
		fer_ts = os_gettime_ns();

	if (frame_cts) {
		struct encoder_packet_time *ept = early ? early : da_push_back_new(encoder->encoder_packet_times);
		if (success || m->ferc_on_failure)
			ept->ferc = os_gettime_ns();
		else
			ept->ferc = 0;
		ept->pts = frame->pts;
		ept->cts = *frame_cts;
		ept->fer = fer_ts;
	}
	send_off_encoder_packet(encoder, success, m->always_received || received, &pkt);

	if (!m->skip_profile_end)
		profile_end(do_encode_name);

	return m->return_true || success;
}

#undef obs_encoder_packet_ts_timebase
#undef send_off_encoder_packet
#undef os_gettime_ns
#undef obs_encoder_profiler_end
#undef obs_encoder_profiler_begin
#undef obs_encoder_settings_profiler_end
#undef obs_settings_profiler_begin
#undef obs_get_profiler_name_store
#undef profile_store_name
#undef profile_end
#undef profile_start

#define DE_MUTANTS 11

static const struct mutant_shape shapes[DE_MUTANTS] = {
	{.keep_reconfigure = true},  {.update_always = true},     {.fer_after_encode = true}, {.ferc_on_failure = true},
	{.no_divisor = true},        {.no_packet_encoder = true}, {.always_received = true},  {.return_true = true},
	{.store_name_always = true}, {.skip_profile_end = true},  {.cts_entry_first = true},
};

typedef bool (*do_encode_fn)(struct obs_encoder *encoder, struct encoder_frame *frame, const uint64_t *frame_cts);

static char de_name[] = "do encode test";
static const char de_preset_name[] = "encode(preset)";

static void run_script(struct de_log *log, do_encode_fn fn, const struct de_script *s)
{
	struct de_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->script = s;
	run->encoder = calloc(1, sizeof(struct obs_encoder));
	run->frame = calloc(1, sizeof(struct encoder_frame));
	if (!run->encoder || !run->frame)
		abort();

	struct obs_encoder *e = run->encoder;
	e->context.name = de_name;
	e->context.data = &de_data;
	e->context.settings = (obs_data_t *)&de_store_sentinel;
	e->info.update = de_update;
	e->info.encode = de_encode;
	e->profile_encoder_encode_name = s->name_set ? de_preset_name : NULL;
	e->reconfigure_requested = s->reconfigure != 0;
	e->timebase_num = s->timebase_num;
	e->timebase_den = s->timebase_den;
	e->frame_rate_divisor = s->divisor;
	da_init(e->encoder_packet_times);
	unsigned times = s->times_num < DE_TIMES_MAX ? s->times_num : DE_TIMES_MAX;
	for (unsigned i = 0; i < times; i++) {
		struct encoder_packet_time *t = da_push_back_new(e->encoder_packet_times);
		t->pts = 100 + i;
		t->cts = 1000 + i;
		t->fer = 2000 + i;
		t->ferc = 3000 + i;
		t->pir = 4000 + i;
	}
	run->frame->pts = s->frame_pts;
	run->frame->frames = 1024;
	uint64_t cts = s->frame_cts;

	current_run = run;
	bool result = fn(e, run->frame, s->has_cts ? &cts : NULL);

	const char *name = e->profile_encoder_encode_name;
	record(OP_RESULT, result, e->reconfigure_requested, name == de_preset_name ? 1 : text_digest(name), 0);
	record(OP_TIMES, (int64_t)e->encoder_packet_times.num, times_digest(e), 0, 0);
	current_run = NULL;

	da_free(e->encoder_packet_times);
	free(run->frame);
	free(run->encoder);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct de_log *x, const struct de_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < DE_LOG_MAX ? x->count : DE_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct de_entry *a = &x->entries[i];
		const struct de_entry *b = &y->entries[i];
		if (a->op != b->op)
			return false;
		for (unsigned k = 0; k < 4; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(do_encode_fn expected, do_encode_fn actual, const struct de_script *s)
{
	struct de_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected, s);
	run_script(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > DE_LOG_MAX || logs[1].count > DE_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_do_encode_probe(do_encode_fn actual, const struct de_script *script);
unsigned oracle_encoder_do_encode_mutants(void);
unsigned oracle_encoder_do_encode_mutant_probe(unsigned index, const struct de_script *script);
size_t oracle_encoder_do_encode_script_size(void);
unsigned oracle_encoder_do_encode_log(do_encode_fn fn, const struct de_script *script, int64_t out[DE_LOG_MAX][5]);

size_t oracle_encoder_do_encode_script_size(void)
{
	return sizeof(struct de_script);
}

/* The original against the Rust export. */
unsigned oracle_encoder_do_encode_probe(do_encode_fn actual, const struct de_script *script)
{
	return compare(oracle_do_encode, actual, script);
}

/* One run's log (op, then its four values), for the Rust test to read; the
 * entry count. fn NULL runs the original. */
unsigned oracle_encoder_do_encode_log(do_encode_fn fn, const struct de_script *script, int64_t out[DE_LOG_MAX][5])
{
	struct de_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, fn ? fn : oracle_do_encode, script);
	unsigned count = log->count < DE_LOG_MAX ? log->count : DE_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		out[i][0] = log->entries[i].op;
		for (unsigned k = 0; k < 4; k++)
			out[i][k + 1] = log->entries[i].v[k];
	}
	unsigned total = log->count;
	free(log);
	return total;
}

unsigned oracle_encoder_do_encode_mutants(void)
{
	return DE_MUTANTS;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_encoder_do_encode_mutant_probe(unsigned index, const struct de_script *script)
{
	if (index >= DE_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_do_encode, mutant_do_encode, script);
	current_shape = NULL;
	return result;
}
