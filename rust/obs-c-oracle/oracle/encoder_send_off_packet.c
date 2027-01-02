/* Tier 3 (#6687): the unchanged send_off_encoder_packet() of
 * libobs/obs-encoder-send-packets.c.h, renamed
 * oracle_send_off_encoder_packet(), against the Rust export.
 *
 * Both run over the same real-layout objects: a struct obs_encoder with
 * first_received, offset_usec, start_ts, pause.ts_offset, a name, an
 * encoder_packet_times array and a callbacks array the Rust test scripts,
 * and a struct encoder_packet with every field set. The export reaches them
 * through the production adapter
 * (libobs/obs-encoder-send-off-packet-fields.c.h, compiled here under its
 * own names, the one definition of each adapter in the oracle library). The
 * packet timestamp helpers are the C originals (oracle/encoder_packet_ts.c).
 * Recording stand-ins take the place of blog() (level and message, the
 * oracle_ prefix __func__ gets from the rename dropped), full_stop(), the
 * two mutexes (which one, and the pair held at each step) and
 * obs_encoder_send_packet(): the callback's index, whether it got the
 * packet, the timing it got (NULL, or every field, and whether it points
 * into the encoder's array), the packet's dts_usec and sys_dts_usec at that
 * moment, the timing array's count then and the locks held. After the call
 * the log gets the encoder's first_received, offset_usec, encoded_frames,
 * the timing array (count and every field), and the packet's fields.
 * Planted mutants of the original run through the same probe. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_callbacks.h"
#include "pause_record.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SO_TLS __declspec(thread)
#else
#define SO_TLS _Thread_local
#endif

#define SO_LOG_MAX 24
#define SO_TIMES_MAX 4
#define SO_CALLBACKS_MAX 4

enum so_op {
	OP_BLOG = 1,
	OP_FULL_STOP,
	OP_LOCK,
	OP_UNLOCK,
	OP_SEND,
	OP_SEND_TIME,
	OP_ENCODER,
	OP_TIMES,
	OP_PACKET,
};

/* One call as the Rust test scripts it. */
struct so_script {
	int64_t dts;
	int64_t pts;
	int64_t offset_usec;
	uint64_t start_ts;
	uint64_t pause_ts_offset;
	/* The pts of each timing entry, the first times_num of them. */
	int64_t times_pts[SO_TIMES_MAX];
	int32_t timebase_den;
	int32_t type;
	uint8_t times_num;
	uint8_t callbacks;
	uint8_t success;
	uint8_t received;
	uint8_t first_received;
	uint8_t pad[3];
};

struct so_entry {
	unsigned op;
	int64_t v[4];
};

struct so_log {
	unsigned count;
	struct so_entry entries[SO_LOG_MAX];
};

struct so_run {
	struct so_log *log;
	struct obs_encoder *encoder;
	struct encoder_packet *packet;
	struct encoder_packet original;
	/* Bit 0: pause.mutex held; bit 1: callbacks_mutex held. */
	int64_t held;
};

static SO_TLS struct so_run *current_run;

static void record(unsigned op, int64_t a, int64_t b, int64_t c, int64_t d)
{
	struct so_log *log = current_run->log;
	if (log->count < SO_LOG_MAX) {
		struct so_entry *e = &log->entries[log->count];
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

static int64_t time_digest(const struct encoder_packet_time *t)
{
	int64_t fields[5] = {t->pts, (int64_t)t->cts, (int64_t)t->fer, (int64_t)t->ferc, (int64_t)t->pir};
	return digest(fields, sizeof(fields));
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_send_off_blog(int level, const char *format, ...);
void oracle_send_off_blog(int level, const char *format, ...)
{
	char message[256];
	va_list args;
	va_start(args, format);
	vsnprintf(message, sizeof(message), format, args);
	va_end(args);
	const char *text = message;
	/* __func__ of the renamed original. */
	if (strncmp(text, "oracle_", 7) == 0)
		text += 7;
	record(OP_BLOG, level, digest(text, strlen(text)), current_run->held, 0);
}

void oracle_send_off_full_stop(struct obs_encoder *encoder);
void oracle_send_off_full_stop(struct obs_encoder *encoder)
{
	record(OP_FULL_STOP, encoder == current_run->encoder, current_run->held, 0, 0);
}

static int64_t which_mutex(pthread_mutex_t *mutex)
{
	if (mutex == &current_run->encoder->pause.mutex)
		return 1;
	if (mutex == &current_run->encoder->callbacks_mutex)
		return 2;
	return 99;
}

static int so_lock(pthread_mutex_t *mutex)
{
	int64_t m = which_mutex(mutex);
	record(OP_LOCK, m, current_run->held, 0, 0);
	if (m != 99)
		current_run->held |= m;
	return 0;
}

static int so_unlock(pthread_mutex_t *mutex)
{
	int64_t m = which_mutex(mutex);
	record(OP_UNLOCK, m, current_run->held, 0, 0);
	if (m != 99)
		current_run->held &= ~m;
	return 0;
}

void oracle_send_off_send_packet(struct obs_encoder *encoder, struct encoder_callback *cb,
				 struct encoder_packet *packet, struct encoder_packet_time *packet_time);
void oracle_send_off_send_packet(struct obs_encoder *encoder, struct encoder_callback *cb,
				 struct encoder_packet *packet, struct encoder_packet_time *packet_time)
{
	struct so_run *run = current_run;
	int64_t index = cb - encoder->callbacks.array;
	int64_t ids = (int64_t)(encoder == run->encoder) | (int64_t)(packet == run->packet) << 1 |
		      (int64_t)(packet_time == NULL) << 2 | run->held << 3;
	record(OP_SEND, index, ids, packet->dts_usec, packet->sys_dts_usec);
	if (packet_time) {
		const struct encoder_packet_time *array = encoder->encoder_packet_times.array;
		bool inside = array && packet_time >= array && packet_time < array + SO_TIMES_MAX;
		record(OP_SEND_TIME, time_digest(packet_time), packet_time->pts, inside,
		       (int64_t)encoder->encoder_packet_times.num);
	}
}

/* The original, its timestamp helpers the C ones, its calls the stand-ins. */
#define blog oracle_send_off_blog
#define full_stop oracle_send_off_full_stop
#define obs_encoder_send_packet oracle_send_off_send_packet
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock so_lock
#define pthread_mutex_unlock so_unlock
#define obs_encoder_packet_ts_dts_usec oracle_obs_encoder_packet_ts_dts_usec
#define obs_encoder_packet_ts_system oracle_obs_encoder_packet_ts_system
#define obs_encoder_packet_ts_paused oracle_obs_encoder_packet_ts_paused
#define obs_encoder_packet_ts_find oracle_obs_encoder_packet_ts_find

int64_t oracle_obs_encoder_packet_ts_dts_usec(int64_t dts, int32_t timebase_den);
int64_t oracle_obs_encoder_packet_ts_system(uint64_t start_ts, int64_t dts_usec, int64_t offset_usec);
int64_t oracle_obs_encoder_packet_ts_paused(int64_t sys_dts_usec, uint64_t pause_ts_offset);
size_t oracle_obs_encoder_packet_ts_find(const struct encoder_packet_time *times, size_t num, int64_t pts);

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-encoder-send-off-packet-fields.c.h"

void oracle_send_off_encoder_packet(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt);
#define send_off_encoder_packet oracle_send_off_encoder_packet
#include "libobs/obs-encoder-send-packets.c.h"
#undef send_off_encoder_packet

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_full_stop;
	bool offset_every_time;
	bool pause_on_dts;
	bool oldest_entry;
	bool keep_entry;
	bool oldest_callback_first;
	bool count_audio;
	bool no_callbacks_lock;
	bool always_null_time;
	bool skip_pause_lock;
};

static SO_TLS const struct mutant_shape *current_shape;

/* The Rust owner of the pause record locks through the same recorder. */
static const struct oracle_pause_record_hooks pause_hooks = {so_lock, so_unlock};

/* The Rust owner of the callback list locks through the same recorder. */
static const struct oracle_encoder_callbacks_hooks callbacks_hooks = {so_lock, so_unlock};

static void mutant_send_off(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt)
{
	const struct mutant_shape *m = current_shape;
	if (!success) {
		blog(LOG_ERROR, "Error encoding with encoder '%s'", encoder->context.name);
		if (!m->no_full_stop)
			full_stop(encoder);
		return;
	}
	if (!received)
		return;
	if (m->offset_every_time || !os_atomic_load_bool(&encoder->first_received)) {
		encoder->offset_usec = obs_encoder_packet_ts_dts_usec(pkt->dts, pkt->timebase_den);
		os_atomic_set_bool(&encoder->first_received, true);
	}
	pkt->dts_usec = obs_encoder_packet_ts_system(
		encoder->start_ts, obs_encoder_packet_ts_dts_usec(pkt->dts, pkt->timebase_den), encoder->offset_usec);
	pkt->sys_dts_usec = pkt->dts_usec;
	if (!m->skip_pause_lock)
		pthread_mutex_lock(&encoder->pause.mutex);
	pkt->sys_dts_usec = obs_encoder_packet_ts_paused(pkt->sys_dts_usec, encoder->pause.ts_offset);
	if (m->pause_on_dts)
		pkt->dts_usec = pkt->sys_dts_usec;
	if (!m->skip_pause_lock)
		pthread_mutex_unlock(&encoder->pause.mutex);

	struct encoder_packet_time ept_local;
	bool found_ept = false;
	if (pkt->type == OBS_ENCODER_VIDEO) {
		size_t idx = OBS_ENCODER_PACKET_TS_NOT_FOUND;
		if (m->oldest_entry) {
			for (size_t i = 0; i < encoder->encoder_packet_times.num; i++) {
				if (encoder->encoder_packet_times.array[i].pts == pkt->pts) {
					idx = i;
					break;
				}
			}
		} else {
			idx = obs_encoder_packet_ts_find(encoder->encoder_packet_times.array,
							 encoder->encoder_packet_times.num, pkt->pts);
		}
		if (idx != OBS_ENCODER_PACKET_TS_NOT_FOUND) {
			ept_local = encoder->encoder_packet_times.array[idx];
			if (!m->keep_entry)
				da_erase(encoder->encoder_packet_times, idx);
			found_ept = !m->always_null_time;
		}
		if (idx == OBS_ENCODER_PACKET_TS_NOT_FOUND)
			blog(LOG_DEBUG, "%s: Encoder packet timing for PTS %" PRId64 " not found",
			     "send_off_encoder_packet", pkt->pts);
	}

	if (!m->no_callbacks_lock)
		pthread_mutex_lock(&encoder->callbacks_mutex);
	size_t num = encoder->callbacks.num;
	for (size_t k = 0; k < num; k++) {
		size_t i = m->oldest_callback_first ? k : num - 1 - k;
		obs_encoder_send_packet(encoder, encoder->callbacks.array + i, pkt, found_ept ? &ept_local : NULL);
	}
	if (!m->no_callbacks_lock)
		pthread_mutex_unlock(&encoder->callbacks_mutex);

	if (pkt->type == OBS_ENCODER_VIDEO || m->count_audio)
		encoder->encoded_frames++;
}

#undef obs_encoder_packet_ts_find
#undef obs_encoder_packet_ts_paused
#undef obs_encoder_packet_ts_system
#undef obs_encoder_packet_ts_dts_usec
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#undef obs_encoder_send_packet
#undef full_stop
#undef blog

#define SO_MUTANTS 10

static const struct mutant_shape shapes[SO_MUTANTS] = {
	{.no_full_stop = true},    {.offset_every_time = true}, {.pause_on_dts = true},
	{.oldest_entry = true},    {.keep_entry = true},        {.oldest_callback_first = true},
	{.count_audio = true},     {.no_callbacks_lock = true}, {.always_null_time = true},
	{.skip_pause_lock = true},
};

typedef void (*send_off_fn)(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt);

static char so_name[] = "send off test";

static void run_script(struct so_log *log, send_off_fn send_off, const struct so_script *s)
{
	struct so_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->encoder = calloc(1, sizeof(struct obs_encoder));
	run->packet = calloc(1, sizeof(struct encoder_packet));
	if (!run->encoder || !run->packet)
		abort();

	struct obs_encoder *e = run->encoder;
	e->context.name = so_name;
	e->first_received = s->first_received != 0;
	e->offset_usec = s->offset_usec;
	e->start_ts = s->start_ts;
	e->pause.ts_offset = s->pause_ts_offset;
	e->encoded_frames = 7;
	da_init(e->encoder_packet_times);
	da_reserve(e->encoder_packet_times, SO_TIMES_MAX);
	unsigned times = s->times_num < SO_TIMES_MAX ? s->times_num : SO_TIMES_MAX;
	for (unsigned i = 0; i < times; i++) {
		struct encoder_packet_time *t = da_push_back_new(e->encoder_packet_times);
		t->pts = s->times_pts[i];
		t->cts = 1000 + i;
		t->fer = 2000 + i;
		t->ferc = 3000 + i;
		t->pir = 4000 + i;
	}
	da_init(e->callbacks);
	unsigned callbacks = s->callbacks < SO_CALLBACKS_MAX ? s->callbacks : SO_CALLBACKS_MAX;
	for (unsigned i = 0; i < callbacks; i++) {
		struct encoder_callback *cb = da_push_back_new(e->callbacks);
		cb->param = run;
	}

	struct encoder_packet *p = run->packet;
	p->data = (uint8_t *)so_name;
	p->size = 4;
	p->pts = s->pts;
	p->dts = s->dts;
	p->timebase_num = 1;
	p->timebase_den = s->timebase_den;
	p->type = (enum obs_encoder_type)s->type;
	p->keyframe = true;
	p->dts_usec = -11;
	p->sys_dts_usec = -12;
	p->priority = 3;
	p->drop_priority = 2;
	p->track_idx = 5;
	p->encoder = e;
	run->original = *p;

	current_run = run;
	oracle_encoder_callbacks_set(&callbacks_hooks);
	oracle_pause_record_set(&pause_hooks);
	send_off(e, s->success != 0, s->received != 0, p);

	record(OP_ENCODER, os_atomic_load_bool(&e->first_received), e->offset_usec, e->encoded_frames, run->held);
	int64_t times_digest = 0;
	for (size_t i = 0; i < e->encoder_packet_times.num; i++)
		times_digest = times_digest * 31 + time_digest(&e->encoder_packet_times.array[i]);
	record(OP_TIMES, (int64_t)e->encoder_packet_times.num, times_digest, 0, 0);
	struct encoder_packet rest = *p;
	rest.dts_usec = run->original.dts_usec;
	rest.sys_dts_usec = run->original.sys_dts_usec;
	bool untouched =
		memcmp(&rest, &run->original, sizeof(rest)) == 0 ||
		(rest.data == run->original.data && rest.size == run->original.size && rest.pts == run->original.pts &&
		 rest.dts == run->original.dts && rest.timebase_num == run->original.timebase_num &&
		 rest.timebase_den == run->original.timebase_den && rest.type == run->original.type &&
		 rest.keyframe == run->original.keyframe && rest.priority == run->original.priority &&
		 rest.drop_priority == run->original.drop_priority && rest.track_idx == run->original.track_idx &&
		 rest.encoder == run->original.encoder);
	record(OP_PACKET, p->dts_usec, p->sys_dts_usec, untouched, 0);
	oracle_encoder_callbacks_set(NULL);
	oracle_pause_record_set(NULL);
	current_run = NULL;

	da_free(e->callbacks);
	da_free(e->encoder_packet_times);
	free(run->packet);
	free(run->encoder);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct so_log *x, const struct so_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SO_LOG_MAX ? x->count : SO_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct so_entry *a = &x->entries[i];
		const struct so_entry *b = &y->entries[i];
		if (a->op != b->op)
			return false;
		for (unsigned k = 0; k < 4; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(send_off_fn expected, send_off_fn actual, const struct so_script *s)
{
	struct so_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected, s);
	run_script(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SO_LOG_MAX || logs[1].count > SO_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_send_off_packet_probe(send_off_fn actual, const struct so_script *script);
unsigned oracle_encoder_send_off_packet_mutants(void);
unsigned oracle_encoder_send_off_packet_mutant_probe(unsigned index, const struct so_script *script);
size_t oracle_encoder_send_off_packet_script_size(void);
unsigned oracle_encoder_send_off_packet_log(send_off_fn send_off, const struct so_script *script,
					    int64_t out[SO_LOG_MAX][5]);

size_t oracle_encoder_send_off_packet_script_size(void)
{
	return sizeof(struct so_script);
}

/* The original against the Rust export. */
unsigned oracle_encoder_send_off_packet_probe(send_off_fn actual, const struct so_script *script)
{
	return compare(oracle_send_off_encoder_packet, actual, script);
}

/* One run's log (op, then its four values), for the Rust test to read; the
 * entry count. send_off NULL runs the original. */
unsigned oracle_encoder_send_off_packet_log(send_off_fn send_off, const struct so_script *script,
					    int64_t out[SO_LOG_MAX][5])
{
	struct so_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, send_off ? send_off : oracle_send_off_encoder_packet, script);
	unsigned count = log->count < SO_LOG_MAX ? log->count : SO_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		out[i][0] = log->entries[i].op;
		for (unsigned k = 0; k < 4; k++)
			out[i][k + 1] = log->entries[i].v[k];
	}
	unsigned total = log->count;
	free(log);
	return total;
}

unsigned oracle_encoder_send_off_packet_mutants(void)
{
	return SO_MUTANTS;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_encoder_send_off_packet_mutant_probe(unsigned index, const struct so_script *script)
{
	if (index >= SO_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_send_off_encoder_packet, mutant_send_off, script);
	current_shape = NULL;
	return result;
}
