/* Tier 3 (#6680): the unchanged send_packet(), send_first_video_packet() and
 * get_sei() of libobs/obs-encoder-send-packet.c.h, through
 * obs_encoder_send_packet() of libobs/obs-encoder-send-packet-entry.c.h
 * renamed oracle_*, against the Rust export.
 *
 * Both run over the same real-layout objects: a struct obs_encoder with the
 * type and get_sei_data() the Rust test scripts, one struct encoder_callback
 * of it with its sent_first_packet, a struct encoder_packet (keyframe, data,
 * size and every other field set) and a struct encoder_packet_time or NULL.
 * The export reaches them through the production adapter
 * (libobs/obs-encoder-send-packet-fields.c.h, compiled here under its own
 * names, the one definition of each adapter in the oracle library). The
 * profiler scope is a recording stand-in (start or end, and the name), as are
 * the plugin's get_sei_data() (its data, and what it leaves) and the
 * callback's new_packet(): its param, whether it got the original packet,
 * every other field of what it got against the original, the size and bytes
 * of its data, the packet timing by identity and the callback's flag at that
 * moment. After the call the log gets the flag and whether the original
 * packet is untouched. Planted mutants of the original run through the same
 * probe. */
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SP_TLS __declspec(thread)
#else
#define SP_TLS _Thread_local
#endif

#define SP_LOG_MAX 16
#define SP_DATA_MAX 16

enum sp_op {
	OP_PROFILE_START = 1,
	OP_PROFILE_END,
	OP_GET_SEI,
	OP_NEW_PACKET,
	OP_END,
};

/* One delivery as the Rust test scripts it. */
struct sp_script {
	int32_t type;
	/* An index into sp_seis; the last one is NULL. */
	uint32_t sei;
	uint32_t sei_size;
	/* The packet's data: an index into sp_datas, the last one NULL. */
	uint32_t data;
	uint32_t data_size;
	uint8_t sent_first;
	uint8_t keyframe;
	/* 0: no get_sei_data; 1: one. */
	uint8_t has_get_sei;
	uint8_t got;
	uint8_t has_packet_time;
	uint8_t pad[3];
};

struct sp_entry {
	unsigned op;
	int64_t v[4];
};

struct sp_log {
	unsigned count;
	struct sp_entry entries[SP_LOG_MAX];
};

struct sp_run {
	struct sp_log *log;
	const struct sp_script *script;
	struct obs_encoder *encoder;
	struct encoder_callback *cb;
	struct encoder_packet *packet;
	struct encoder_packet original;
	struct encoder_packet_time *packet_time;
};

static SP_TLS struct sp_run *current_run;
static char sp_param;
static char sp_plugin_data;

static uint8_t sp_sei0[SP_DATA_MAX] = {0x00, 0x00, 0x01, 0x06, 0x05, 0x10, 0xaa, 0xbb,
				       0xcc, 0xdd, 0xee, 0xff, 0x80, 0x01, 0x02, 0x03};
static uint8_t sp_sei1[SP_DATA_MAX] = {0x06};
static uint8_t *const sp_seis[3] = {sp_sei0, sp_sei1, NULL};
static uint8_t sp_data0[SP_DATA_MAX] = {0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x21,
					0x7f, 0x7e, 0x7d, 0x7c, 0x7b, 0x7a, 0x79, 0x78};
static uint8_t sp_data1[SP_DATA_MAX] = {0x01, 0x02};
static uint8_t *const sp_datas[3] = {sp_data0, sp_data1, NULL};

static void record(struct sp_run *run, unsigned op, int64_t a, int64_t b, int64_t c, int64_t d)
{
	struct sp_log *log = run->log;
	if (log->count < SP_LOG_MAX) {
		struct sp_entry *e = &log->entries[log->count];
		e->op = op;
		e->v[0] = a;
		e->v[1] = b;
		e->v[2] = c;
		e->v[3] = d;
	}
	log->count++;
}

/* FNV-1a over the bytes; 0 for none. */
static int64_t digest(const uint8_t *data, size_t size)
{
	uint64_t h = 0xcbf29ce484222325ULL;
	if (!data || !size)
		return 0;
	for (size_t i = 0; i < size; i++) {
		h ^= data[i];
		h *= 0x100000001b3ULL;
	}
	return (int64_t)h;
}

static void sp_profile(unsigned op, const char *name)
{
	if (current_run)
		record(current_run, op, name && strcmp(name, "send_packet") == 0, 0, 0, 0);
}

static void sp_profile_start(const char *name)
{
	sp_profile(OP_PROFILE_START, name);
}

static void sp_profile_end(const char *name)
{
	sp_profile(OP_PROFILE_END, name);
}

static bool sp_get_sei_data(void *data, uint8_t **sei, size_t *size)
{
	struct sp_run *run = current_run;
	const struct sp_script *s = run->script;
	record(run, OP_GET_SEI, data == &sp_plugin_data, *sei == NULL, (int64_t)*size, 0);
	*sei = sp_seis[s->sei % 3];
	*size = s->sei_size;
	return s->got != 0;
}

/* Whether every field but data and size matches the original. */
static bool same_fields(const struct encoder_packet *a, const struct encoder_packet *b)
{
	return a->type == b->type && a->pts == b->pts && a->dts == b->dts && a->timebase_num == b->timebase_num &&
	       a->timebase_den == b->timebase_den && a->keyframe == b->keyframe && a->dts_usec == b->dts_usec &&
	       a->sys_dts_usec == b->sys_dts_usec && a->priority == b->priority &&
	       a->drop_priority == b->drop_priority && a->track_idx == b->track_idx && a->encoder == b->encoder;
}

static void sp_new_packet(void *param, struct encoder_packet *packet, struct encoder_packet_time *packet_time)
{
	struct sp_run *run = current_run;
	int64_t ids = (int64_t)(param == &sp_param) | (int64_t)(packet == run->packet) << 1 |
		      (int64_t)(packet_time == run->packet_time) << 2 | (int64_t)run->cb->sent_first_packet << 3 |
		      (int64_t)same_fields(packet, &run->original) << 4 | (int64_t)(packet->data == NULL) << 5;
	record(run, OP_NEW_PACKET, ids, (int64_t)packet->size, digest(packet->data, packet->size), 0);
}

#undef profile_start
#undef profile_end
#define profile_start sp_profile_start
#define profile_end sp_profile_end

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-encoder-send-packet-fields.c.h"

/* The originals, with the C reference's entry. */
#define obs_encoder_send_packet oracle_obs_encoder_send_packet
#include "libobs/obs-encoder-send-packet-entry.c.h"
#include "libobs/obs-encoder-send-packet.c.h"
#undef obs_encoder_send_packet

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_keyframe_wait;
	bool sei_after_data;
	bool no_mark_with_sei;
	bool mark_before_callback;
	bool no_profile;
	bool ignore_got;
	bool audio_waits;
	bool drop_timing;
};

static SP_TLS const struct mutant_shape *current_shape;

static void mutant_send_packet(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *packet,
			       struct encoder_packet_time *packet_time)
{
	const struct mutant_shape *m = current_shape;
	if (m->drop_timing)
		packet_time = NULL;
	if (!m->no_profile)
		profile_start(send_packet_name);
	bool video = m->audio_waits ? true : encoder->info.type == OBS_ENCODER_VIDEO;
	if (video && !cb->sent_first_packet) {
		if (!packet->keyframe && !m->no_keyframe_wait)
			goto out;
		uint8_t *sei = NULL;
		size_t size = 0;
		bool got = encoder->info.get_sei_data ? encoder->info.get_sei_data(encoder->context.data, &sei, &size)
						      : false;
		if (m->ignore_got)
			got = true;
		if (m->mark_before_callback)
			cb->sent_first_packet = true;
		if (got && sei && size) {
			DARRAY(uint8_t) data;
			da_init(data);
			if (m->sei_after_data) {
				da_push_back_array(data, packet->data, packet->size);
				da_push_back_array(data, sei, size);
			} else {
				da_push_back_array(data, sei, size);
				da_push_back_array(data, packet->data, packet->size);
			}
			struct encoder_packet first = *packet;
			first.data = data.array;
			first.size = data.num;
			cb->new_packet(cb->param, &first, packet_time);
			if (!m->no_mark_with_sei)
				cb->sent_first_packet = true;
			da_free(data);
		} else {
			cb->new_packet(cb->param, packet, packet_time);
			cb->sent_first_packet = true;
		}
	} else {
		cb->new_packet(cb->param, packet, packet_time);
	}
out:
	if (!m->no_profile)
		profile_end(send_packet_name);
}

#undef profile_end
#undef profile_start

#define SP_MUTANTS 8

static const struct mutant_shape shapes[SP_MUTANTS] = {
	{.no_keyframe_wait = true},     {.sei_after_data = true}, {.no_mark_with_sei = true},
	{.mark_before_callback = true}, {.no_profile = true},     {.ignore_got = true},
	{.audio_waits = true},          {.drop_timing = true},
};

typedef void (*send_fn)(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *packet,
			struct encoder_packet_time *packet_time);

static void run_script(struct sp_log *log, send_fn send, const struct sp_script *s)
{
	struct sp_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->script = s;
	run->encoder = calloc(1, sizeof(struct obs_encoder));
	run->cb = calloc(1, sizeof(struct encoder_callback));
	run->packet = calloc(1, sizeof(struct encoder_packet));
	run->packet_time = s->has_packet_time ? calloc(1, sizeof(struct encoder_packet_time)) : NULL;
	if (!run->encoder || !run->cb || !run->packet || (s->has_packet_time && !run->packet_time))
		abort();

	run->encoder->info.type = (enum obs_encoder_type)s->type;
	run->encoder->info.get_sei_data = s->has_get_sei ? sp_get_sei_data : NULL;
	run->encoder->context.data = &sp_plugin_data;
	run->cb->new_packet = sp_new_packet;
	run->cb->param = &sp_param;
	run->cb->sent_first_packet = s->sent_first != 0;

	struct encoder_packet *p = run->packet;
	p->data = sp_datas[s->data % 3];
	p->size = s->data_size;
	p->pts = 1001;
	p->dts = -42;
	p->timebase_num = 1;
	p->timebase_den = 30000;
	p->type = OBS_ENCODER_VIDEO;
	p->keyframe = s->keyframe != 0;
	p->dts_usec = 123456;
	p->sys_dts_usec = 654321;
	p->priority = 3;
	p->drop_priority = 2;
	p->track_idx = 5;
	p->encoder = run->encoder;
	run->original = *p;

	current_run = run;
	send(run->encoder, run->cb, run->packet, run->packet_time);
	current_run = NULL;

	bool untouched = memcmp(&run->original, run->packet, sizeof(*run->packet)) == 0 ||
			 (same_fields(&run->original, run->packet) && run->original.data == run->packet->data &&
			  run->original.size == run->packet->size);
	record(run, OP_END, run->cb->sent_first_packet, untouched, digest(p->data, p->size), 0);

	free(run->packet_time);
	free(run->packet);
	free(run->cb);
	free(run->encoder);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sp_log *x, const struct sp_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SP_LOG_MAX ? x->count : SP_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sp_entry *a = &x->entries[i];
		const struct sp_entry *b = &y->entries[i];
		if (a->op != b->op)
			return false;
		for (unsigned k = 0; k < 4; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(send_fn expected, send_fn actual, const struct sp_script *s)
{
	struct sp_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected, s);
	run_script(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SP_LOG_MAX || logs[1].count > SP_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_send_packet_probe(send_fn actual, const struct sp_script *script);
unsigned oracle_encoder_send_packet_mutants(void);
unsigned oracle_encoder_send_packet_mutant_probe(unsigned index, const struct sp_script *script);
size_t oracle_encoder_send_packet_script_size(void);
unsigned oracle_encoder_send_packet_log(send_fn send, const struct sp_script *script, int64_t out[SP_LOG_MAX][5]);

size_t oracle_encoder_send_packet_script_size(void)
{
	return sizeof(struct sp_script);
}

/* The original against the Rust export. */
unsigned oracle_encoder_send_packet_probe(send_fn actual, const struct sp_script *script)
{
	return compare(oracle_obs_encoder_send_packet, actual, script);
}

/* One run's log (op, then its four values), for the Rust test to read; the
 * entry count. send NULL runs the original. */
unsigned oracle_encoder_send_packet_log(send_fn send, const struct sp_script *script, int64_t out[SP_LOG_MAX][5])
{
	struct sp_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, send ? send : oracle_obs_encoder_send_packet, script);
	unsigned count = log->count < SP_LOG_MAX ? log->count : SP_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		out[i][0] = log->entries[i].op;
		for (unsigned k = 0; k < 4; k++)
			out[i][k + 1] = log->entries[i].v[k];
	}
	unsigned total = log->count;
	free(log);
	return total;
}

unsigned oracle_encoder_send_packet_mutants(void)
{
	return SP_MUTANTS;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_encoder_send_packet_mutant_probe(unsigned index, const struct sp_script *script)
{
	if (index >= SP_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_send_packet, mutant_send_packet, script);
	current_shape = NULL;
	return result;
}
