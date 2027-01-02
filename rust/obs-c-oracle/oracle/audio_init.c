/* Original obs_init_audio() / stop_audio() / obs_free_audio() (#6528),
 * renamed oracle_*, and the real-named adapters of
 * obs-audio-init-fields.c.h (under cargo test the only definitions of their
 * names), on one recording fixture core: a real struct obs_core filled with
 * 0x5a, with marker pointers for the output, the monitoring mix, the device
 * name and id. Both sides reach the same recording stand-ins for every call
 * the original makes: the mutex init, recursive init and destroy (which
 * mutex), the task push (which queue, the size, the set_audio_thread task),
 * bstrdup (the text) and bfree (which string), the host's mix switch, the
 * mix create (rate, channel count) and destroy (which mix), the signal add
 * and connect (the core's handler, the declaration or name, the dedup
 * handler, no data), the output open (the core's slot, the caller's info,
 * its rate) and close (which output), deque_free and da_free (which list)
 * and blog (level and text: none of the lines has a conversion).
 * get_audio_channels() and memset are the real ones.
 *
 * The probe runs the original and a candidate from the same core and
 * reports, instead of aborting, any difference in the result, the step log
 * or the bytes of the whole core afterwards, so mutants are observable.
 * Excluded: a dead core and an unreadable info (the original reads both
 * unchecked). The real calls are the unchanged Tier 2
 * (test_core_setup_rules_steps, test_reset_audio2, test_get_audio). No
 * intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define AIN_EVENTS 32
#define AIN_TEXT 96
#define AIN_STRINGS 4

/* One call, field by field (never compared as bytes). */
struct ain_event {
	char kind;
	int32_t a;
	int32_t b;
	char text[AIN_TEXT];
};

struct ain_log {
	size_t count;
	struct ain_event events[AIN_EVENTS];
};

/* What the stand-ins answer. */
struct ain_answers {
	bool monitoring_mutex;
	bool task_mutex;
	bool mix_enabled;
	bool mix_created;
	int open;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct obs_core *ain_obs;
static _Thread_local struct ain_log ain_log;
static _Thread_local struct ain_answers ain_answers;
static _Thread_local const struct audio_output_info *ain_info;
static _Thread_local char ain_strings[AIN_STRINGS][AIN_TEXT];
static _Thread_local size_t ain_nstrings;

/* Non-NULL handles, only compared. */
static char ain_output_storage;
static char ain_mix_storage;
static char ain_name_storage;
static char ain_id_storage;
#define AIN_OUTPUT ((audio_t *)&ain_output_storage)
#define AIN_MIX ((struct monitoring_mix_data *)&ain_mix_storage)

static void ain_copy(char *dst, size_t size, const char *src)
{
	size_t i = 0;
	if (src)
		for (; i + 1 < size && src[i]; i++)
			dst[i] = src[i];
	dst[i] = '\0';
}

static struct ain_event *ain_push(char kind)
{
	static _Thread_local struct ain_event overflow;
	if (ain_log.count >= AIN_EVENTS) {
		ain_log.count++;
		return &overflow;
	}
	struct ain_event *e = &ain_log.events[ain_log.count++];
	memset(e, 0, sizeof(*e));
	e->kind = kind;
	return e;
}

/* 1 monitoring_mutex, 2 task_mutex, 0 any other. */
static int32_t ain_mutex_id(const pthread_mutex_t *mutex)
{
	if (mutex == &ain_obs->audio.monitoring_mutex)
		return 1;
	if (mutex == &ain_obs->audio.task_mutex)
		return 2;
	return 0;
}

static void ain_mutex_init_value(pthread_mutex_t *mutex)
{
	ain_push('v')->a = ain_mutex_id(mutex);
}

static int ain_mutex_init_recursive(pthread_mutex_t *mutex)
{
	ain_push('r')->a = ain_mutex_id(mutex);
	return ain_answers.monitoring_mutex ? 0 : -1;
}

static int ain_mutex_init(pthread_mutex_t *mutex, const pthread_mutexattr_t *attr)
{
	struct ain_event *e = ain_push('m');
	e->a = ain_mutex_id(mutex);
	e->b = attr == NULL;
	return ain_answers.task_mutex ? 0 : -1;
}

static int ain_mutex_destroy(pthread_mutex_t *mutex)
{
	ain_push('d')->a = ain_mutex_id(mutex);
	return 0;
}

static void ain_set_audio_thread(void *unused)
{
	UNUSED_PARAMETER(unused);
}

static void ain_apply(void *ignored, calldata_t *cd)
{
	UNUSED_PARAMETER(ignored);
	UNUSED_PARAMETER(cd);
}

static void ain_deque_push_back(struct deque *dq, const void *data, size_t size)
{
	struct ain_event *e = ain_push('q');
	const struct obs_task_info *info = data;
	e->a = dq == &ain_obs->audio.tasks;
	e->b = size == sizeof(*info) && info->task == ain_set_audio_thread && info->param == NULL;
}

/* 1 buffered_timestamps, 2 tasks, 0 any other. */
static void ain_deque_free(struct deque *dq)
{
	ain_push('Q')->a = dq == &ain_obs->audio.buffered_timestamps ? 1 : dq == &ain_obs->audio.tasks ? 2 : 0;
}

/* 1 render_order, 2 root_nodes, 3 monitors, 0 any other. */
static void ain_da_free(struct darray *da)
{
	struct obs_core_audio *audio = &ain_obs->audio;
	ain_push('F')->a = da == &audio->render_order.da ? 1
			   : da == &audio->root_nodes.da ? 2
			   : da == &audio->monitors.da   ? 3
							 : 0;
}

static char *ain_bstrdup(const char *str)
{
	ain_copy(ain_push('s')->text, AIN_TEXT, str);
	if (ain_nstrings >= AIN_STRINGS)
		return NULL;
	char *copy = ain_strings[ain_nstrings++];
	ain_copy(copy, AIN_TEXT, str);
	return copy;
}

/* 1 the name marker, 2 the id marker, 3 + n the n-th copy, 0 NULL, -1 any
 * other. */
static void ain_bfree(void *ptr)
{
	int32_t which = -1;
	if (!ptr)
		which = 0;
	else if (ptr == &ain_name_storage)
		which = 1;
	else if (ptr == &ain_id_storage)
		which = 2;
	for (size_t i = 0; i < AIN_STRINGS; i++)
		if (ptr == ain_strings[i])
			which = 3 + (int32_t)i;
	ain_push('f')->a = which;
}

static bool ain_mix_enabled(void)
{
	ain_push('e');
	return ain_answers.mix_enabled;
}

static struct monitoring_mix_data *ain_mix_create(uint32_t sample_rate, uint32_t channels)
{
	struct ain_event *e = ain_push('c');
	e->a = (int32_t)sample_rate;
	e->b = (int32_t)channels;
	return ain_answers.mix_created ? AIN_MIX : NULL;
}

static void ain_mix_destroy(struct monitoring_mix_data *mix)
{
	ain_push('x')->a = mix == AIN_MIX ? 1 : mix == NULL ? 0 : -1;
}

static bool ain_signal_add(signal_handler_t *handler, const char *decl)
{
	struct ain_event *e = ain_push('a');
	e->a = handler == ain_obs->signals;
	ain_copy(e->text, AIN_TEXT, decl);
	return true;
}

static void ain_signal_connect(signal_handler_t *handler, const char *signal, signal_callback_t callback, void *data)
{
	struct ain_event *e = ain_push('n');
	e->a = handler == ain_obs->signals && callback == ain_apply;
	e->b = data == NULL;
	ain_copy(e->text, AIN_TEXT, signal);
}

static int ain_output_open(audio_t **audio, const struct audio_output_info *info)
{
	struct ain_event *e = ain_push('o');
	e->a = audio == &ain_obs->audio.audio && info == ain_info;
	e->b = (int32_t)info->samples_per_sec;
	if (ain_answers.open == AUDIO_OUTPUT_SUCCESS)
		*audio = AIN_OUTPUT;
	return ain_answers.open;
}

static void ain_output_close(audio_t *audio)
{
	ain_push('l')->a = audio == AIN_OUTPUT ? 1 : audio == NULL ? 0 : -1;
}

void oracle_audio_init_blog(int level, const char *format, ...);
void oracle_audio_init_blog(int level, const char *format, ...)
{
	/* The original's three lines have no conversions: the format is the
	 * logged text. */
	struct ain_event *e = ain_push('b');
	e->a = level;
	ain_copy(e->text, AIN_TEXT, format);
}

bool oracle_obs_init_audio(struct audio_output_info *ai);
void oracle_stop_audio(void);
void oracle_obs_free_audio(void);

#define obs ain_obs
#define pthread_mutex_init_value ain_mutex_init_value
#define pthread_mutex_init_recursive ain_mutex_init_recursive
/* winpthreads defines these two as macros; replace them outright. */
#undef pthread_mutex_init
#undef pthread_mutex_destroy
#define pthread_mutex_init ain_mutex_init
#define pthread_mutex_destroy ain_mutex_destroy
#define set_audio_thread ain_set_audio_thread
#define apply_monitoring_deduplication ain_apply
#define deque_push_back ain_deque_push_back
#define deque_free ain_deque_free
#undef da_free
#define da_free(v) ain_da_free(&(v).da)
#define bstrdup ain_bstrdup
#define bfree ain_bfree
#define obs_host_monitoring_mix_enabled ain_mix_enabled
#define monitoring_mix_create ain_mix_create
#define monitoring_mix_destroy ain_mix_destroy
#define signal_handler_add ain_signal_add
#define signal_handler_connect ain_signal_connect
#define audio_output_open ain_output_open
#define audio_output_close ain_output_close
#define blog oracle_audio_init_blog
#define obs_init_audio oracle_obs_init_audio
#define stop_audio oracle_stop_audio
#define obs_free_audio oracle_obs_free_audio
/* The gate of obs_source_output_audio() (#7877) is static state outside the
 * core and makes no call the probe logs; under its own names here. */
#define obs_audio_source_output_enter oracle_ain_gate_enter
#define obs_audio_source_output_leave oracle_ain_gate_leave
bool oracle_ain_gate_enter(void);
void oracle_ain_gate_leave(void);
#define obs_audio_output_generation oracle_ain_generation
long oracle_ain_generation(void);
#include "libobs/obs-audio-init.c.h"
#undef obs_free_audio
#undef stop_audio
#undef obs_init_audio
#include "audio_init_fields.inc"
#undef blog
#undef audio_output_close
#undef audio_output_open
#undef signal_handler_connect
#undef signal_handler_add
#undef monitoring_mix_destroy
#undef monitoring_mix_create
#undef obs_host_monitoring_mix_enabled
#undef bfree
#undef bstrdup
#undef da_free
#define da_free(v) darray_free(&(v).da)
#undef deque_free
#undef deque_push_back
#undef apply_monitoring_deduplication
#undef set_audio_thread
#undef pthread_mutex_destroy
#undef pthread_mutex_init
#undef pthread_mutex_init_recursive
#undef pthread_mutex_init_value
#undef obs

typedef bool (*ain_init_fn)(struct audio_output_info *ai);
typedef void (*ain_void_fn)(void);

struct ain_setup {
	uint32_t op;
	struct ain_answers answers;
	bool output;
	bool mutexes;
	uint32_t samples_per_sec;
	int32_t speakers;
};

struct ain_run {
	bool result;
	struct ain_log log;
};

/* Runs `init` (op 0) or `other` (stop, op 1; free, op 2) on a fresh
 * fixture core and leaves the core in ain_obs. */
static void ain_run(ain_init_fn init, ain_void_fn other, const struct ain_setup *s, struct ain_run *run)
{
	memset(ain_obs, 0x5a, sizeof(*ain_obs));
	memset(&ain_log, 0, sizeof(ain_log));
	memset(ain_strings, 0, sizeof(ain_strings));
	ain_nstrings = 0;
	ain_answers = s->answers;

	struct obs_core_audio *audio = &ain_obs->audio;
	audio->audio = s->output ? AIN_OUTPUT : NULL;
	audio->mutexes_initialised = s->mutexes;
	audio->monitoring_mix = AIN_MIX;
	audio->monitoring_device_name = &ain_name_storage;
	audio->monitoring_device_id = &ain_id_storage;

	struct audio_output_info info;
	memset(&info, 0, sizeof(info));
	info.name = "Audio";
	info.samples_per_sec = s->samples_per_sec;
	info.format = AUDIO_FORMAT_FLOAT_PLANAR;
	info.speakers = (enum speaker_layout)s->speakers;
	ain_info = &info;

	memset(run, 0, sizeof(*run));
	if (s->op == 0)
		run->result = init(&info);
	else
		other();
	ain_info = NULL;
	memcpy(&run->log, &ain_log, sizeof(ain_log));
}

static bool ain_same_event(const struct ain_event *x, const struct ain_event *y)
{
	return x->kind == y->kind && x->a == y->a && x->b == y->b && strcmp(x->text, y->text) == 0;
}

/* 0: the candidate matches the original. Else 1: init results differ,
 * 2: step logs differ (count, order, kinds, arguments, texts), 4: the core's
 * bytes differ afterwards, 8: a log overflowed, 16: no fixture core.
 * *original receives the original's result and *steps its step count. */
unsigned oracle_audio_init_probe(uint32_t op, ain_init_fn init, ain_void_fn other, bool monitoring_mutex,
				 bool task_mutex, bool mix_enabled, bool mix_created, int32_t open, bool output,
				 bool mutexes, uint32_t samples_per_sec, int32_t speakers, bool *original,
				 uint32_t *steps);
unsigned oracle_audio_init_probe(uint32_t op, ain_init_fn init, ain_void_fn other, bool monitoring_mutex,
				 bool task_mutex, bool mix_enabled, bool mix_created, int32_t open, bool output,
				 bool mutexes, uint32_t samples_per_sec, int32_t speakers, bool *original,
				 uint32_t *steps)
{
	const struct ain_setup s = {
		.op = op,
		.answers =
			{
				.monitoring_mutex = monitoring_mutex,
				.task_mutex = task_mutex,
				.mix_enabled = mix_enabled,
				.mix_created = mix_created,
				.open = open,
			},
		.output = output,
		.mutexes = mutexes,
		.samples_per_sec = samples_per_sec,
		.speakers = speakers,
	};
	const ain_void_fn c_other = op == 1 ? oracle_stop_audio : oracle_obs_free_audio;
	struct ain_run c_run;
	struct ain_run rust_run;
	unsigned diff = 0;

	if (!ain_obs)
		ain_obs = malloc(sizeof(*ain_obs));
	struct obs_core *c_core = malloc(sizeof(*c_core));
	if (!ain_obs || !c_core) {
		free(c_core);
		return 16;
	}

	ain_run(oracle_obs_init_audio, c_other, &s, &c_run);
	memcpy(c_core, ain_obs, sizeof(*c_core));
	ain_run(init, other, &s, &rust_run);

	*original = c_run.result;
	*steps = (uint32_t)c_run.log.count;
	if (c_run.result != rust_run.result)
		diff |= 1;
	if (c_run.log.count != rust_run.log.count)
		diff |= 2;
	for (size_t i = 0; i < c_run.log.count && i < rust_run.log.count && i < AIN_EVENTS; i++)
		if (!ain_same_event(&c_run.log.events[i], &rust_run.log.events[i]))
			diff |= 2;
	if (memcmp(c_core, ain_obs, sizeof(*c_core)) != 0)
		diff |= 4;
	if (c_run.log.count > AIN_EVENTS || rust_run.log.count > AIN_EVENTS)
		diff |= 8;
	free(c_core);
	return diff;
}
