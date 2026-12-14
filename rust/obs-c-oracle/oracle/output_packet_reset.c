/* Tier 3: the unchanged reset_packet_data(), preserve_active() and
 * begin_delayed_capture() of libobs/obs-output-packet-reset.c.h, renamed
 * oracle_pr_*, on a real-layout struct obs_output, against the Rust exports
 * obs_output_packet_reset_packet_data(), _preserve_active() and
 * _begin_delayed_capture(). Both reach the output through the production
 * adapter (libobs/obs-output-packet-reset-fields.c.h, compiled here under its
 * own names, the one definition of each adapter in the oracle library), so the
 * Rust side's field writes, lock and signals are the adapter's, and the C
 * side's are the original's.
 *
 * Recording stand-ins take the place of the four unity-local helpers
 * delay_capturing(), reconnecting(), signal_start() and
 * signal_reconnect_success(), and of free_packets() (obs-output-interleave.c.h's
 * export, which the test binary would resolve to the interleave port's symbol
 * over a different fixture type). free_packets()'s stand-in does what the C
 * does -- releases each queued packet, then da_free()s the queue -- and logs
 * the queue length and whether interleaved_mutex was held. The stand-ins log
 * their arguments and the mutex state, so a read or a signal moved across the
 * lock changes the log.
 *
 * Every case is run twice on identically built fixtures, once through the C
 * original and once through the functions passed in, and the final field
 * state, the ring storage and the log are compared byte for byte. The matrix
 * covers all three functions, the preserve bit and a decoy flag, an active and
 * an inactive capture, the reconnect and start routes, an empty and a loaded
 * interleaved queue. Planted mutants of the three originals run through the
 * same comparison. */

#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <string.h>

/* The mutex the interleave oracle creates and queries. */
bool oracle_output_delay_mutex_held(void *mutex);

#define PR_CASES 72
#define PR_QUEUED 3
#define PR_LOG_MAX 24
#define PR_DECOY_FLAGS 0x2u

enum pr_event {
	PR_DELAY_CAPTURING = 1,
	PR_FREE_PACKETS,
	PR_RECONNECTING,
	PR_SIGNAL_START,
	PR_SIGNAL_RECONNECT_SUCCESS,
};

enum pr_which {
	PR_RESET = 0,
	PR_PRESERVE,
	PR_BEGIN,
};

/* One call of one of the stand-ins. */
struct pr_call {
	int event;
	int64_t value;
	int held;
};

struct pr_log {
	unsigned num;
	struct pr_call calls[PR_LOG_MAX];
};

/* Everything the operation can change, plus its answer and its log. */
struct pr_state {
	int64_t answer;
	int64_t received_audio;
	int64_t highest_audio_ts;
	int64_t received_video[MAX_OUTPUT_VIDEO_ENCODERS];
	int64_t video_offsets[MAX_OUTPUT_VIDEO_ENCODERS];
	int64_t highest_video_ts[MAX_OUTPUT_VIDEO_ENCODERS];
	int64_t audio_offsets[MAX_OUTPUT_AUDIO_ENCODERS];
	int64_t time_num[MAX_OUTPUT_VIDEO_ENCODERS];
	int64_t time_capacity[MAX_OUTPUT_VIDEO_ENCODERS];
	int64_t time_kept[MAX_OUTPUT_VIDEO_ENCODERS];
	int64_t time_stale[MAX_OUTPUT_VIDEO_ENCODERS];
	int64_t pushed_num;
	int64_t pushed_capacity;
	int64_t pushed_kept;
	int64_t pushed_pts;
	int64_t queued_num;
	int64_t queued_freed;
	int64_t delay_flags;
	int64_t delay_capturing;
	int64_t reconnecting;
	struct pr_log log;
};

/* One column of the matrix. */
struct pr_case {
	int which;
	uint32_t flags;
	bool capturing;
	bool reconnecting;
	int queued;
};

/* The three functions under test, C reference or Rust exports. */
struct pr_fns {
	void (*reset)(obs_output_t *output);
	bool (*preserve)(obs_output_t *output);
	bool (*begin)(obs_output_t *output);
};

struct pr_run {
	struct obs_output *output;
	struct pr_log log;
};

#if defined(_MSC_VER)
#define PR_TLS __declspec(thread)
#else
#define PR_TLS _Thread_local
#endif

/* The run in progress on this thread: the harness runs tests in parallel. */
static PR_TLS struct pr_run *pr_current;

static int pr_mutex_held(const pthread_mutex_t *mutex)
{
	return oracle_output_delay_mutex_held((void *)(uintptr_t)mutex) ? 1 : 0;
}

static void pr_record(const struct obs_output *output, int event, int64_t value)
{
	struct pr_call *call;

	if (pr_current == NULL || pr_current->log.num >= PR_LOG_MAX)
		return;

	call = &pr_current->log.calls[pr_current->log.num++];
	call->event = event;
	call->value = value;
	call->held = pr_mutex_held(&output->interleaved_mutex);
}

/* The four unity-local helpers of obs-output.c.h, recorded. delay_capturing()
 * and reconnecting() read the same field the originals read. */
static inline bool delay_capturing(const struct obs_output *output)
{
	bool capturing = os_atomic_load_bool(&output->delay_capturing);

	pr_record(output, PR_DELAY_CAPTURING, capturing ? 1 : 0);
	return capturing;
}

static inline bool reconnecting(const struct obs_output *output)
{
	bool is_reconnecting = os_atomic_load_bool(&output->reconnecting);

	pr_record(output, PR_RECONNECTING, is_reconnecting ? 1 : 0);
	return is_reconnecting;
}

static inline void signal_start(struct obs_output *output)
{
	pr_record(output, PR_SIGNAL_START, 0);
}

static inline void signal_reconnect_success(struct obs_output *output)
{
	pr_record(output, PR_SIGNAL_RECONNECT_SUCCESS, 0);
}

/* free_packets() of obs-output-interleave.c.h, recorded: the same two steps. */
static void pr_free_packets(obs_output_t *output)
{
	pr_record(output, PR_FREE_PACKETS, (int64_t)output->interleaved_packets.num);

	for (size_t i = 0; i < output->interleaved_packets.num; i++)
		obs_encoder_packet_release(output->interleaved_packets.array + i);
	da_free(output->interleaved_packets);
}

#define free_packets pr_free_packets

/* The production adapter the Rust exports call, under its real names. */
#include "libobs/obs-output-packet-reset-fields.c.h"

/* The originals. */
#define reset_packet_data oracle_pr_reset_packet_data
#define preserve_active oracle_pr_preserve_active
#define begin_delayed_capture oracle_pr_begin_delayed_capture
#include "libobs/obs-output-packet-reset.c.h"
#undef begin_delayed_capture
#undef preserve_active
#undef reset_packet_data

#undef free_packets

/* The originals again, each with one change. */
static void mutant_reset_highest_ts_zero(obs_output_t *output)
{
	output->received_audio = false;
	output->highest_audio_ts = 0;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		output->encoder_packet_times[i].num = 0;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		output->received_video[i] = false;
		output->video_offsets[i] = 0;
		output->highest_video_ts[i] = 0;
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		output->audio_offsets[i] = 0;

	pr_free_packets(output);
}

static void mutant_reset_keeps_received_audio(obs_output_t *output)
{
	output->highest_audio_ts = 0;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		output->encoder_packet_times[i].num = 0;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		output->received_video[i] = false;
		output->video_offsets[i] = 0;
		output->highest_video_ts[i] = INT64_MIN;
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		output->audio_offsets[i] = 0;

	pr_free_packets(output);
}

static void mutant_reset_skips_audio_offsets(obs_output_t *output)
{
	output->received_audio = false;
	output->highest_audio_ts = 0;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		output->encoder_packet_times[i].num = 0;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		output->received_video[i] = false;
		output->video_offsets[i] = 0;
		output->highest_video_ts[i] = INT64_MIN;
	}

	pr_free_packets(output);
}

static void mutant_reset_keeps_queue(obs_output_t *output)
{
	output->received_audio = false;
	output->highest_audio_ts = 0;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		output->encoder_packet_times[i].num = 0;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		output->received_video[i] = false;
		output->video_offsets[i] = 0;
		output->highest_video_ts[i] = INT64_MIN;
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		output->audio_offsets[i] = 0;
}

static bool mutant_preserve_any_flag(obs_output_t *output)
{
	return output->delay_flags != 0;
}

static bool mutant_begin_always_starts(obs_output_t *output)
{
	if (delay_capturing(output))
		return false;

	pthread_mutex_lock(&output->interleaved_mutex);
	oracle_pr_reset_packet_data(output);
	os_atomic_set_bool(&output->delay_capturing, true);
	pthread_mutex_unlock(&output->interleaved_mutex);

	signal_start(output);

	return true;
}

static bool mutant_begin_keeps_reconnecting(obs_output_t *output)
{
	if (delay_capturing(output))
		return false;

	pthread_mutex_lock(&output->interleaved_mutex);
	oracle_pr_reset_packet_data(output);
	os_atomic_set_bool(&output->delay_capturing, true);
	pthread_mutex_unlock(&output->interleaved_mutex);

	if (reconnecting(output))
		signal_reconnect_success(output);
	else
		signal_start(output);

	return true;
}

static bool mutant_begin_skips_reset(obs_output_t *output)
{
	if (delay_capturing(output))
		return false;

	pthread_mutex_lock(&output->interleaved_mutex);
	os_atomic_set_bool(&output->delay_capturing, true);
	pthread_mutex_unlock(&output->interleaved_mutex);

	if (reconnecting(output)) {
		signal_reconnect_success(output);
		os_atomic_set_bool(&output->reconnecting, false);
	} else {
		signal_start(output);
	}

	return true;
}

static const struct pr_fns pr_reference = {
	.reset = oracle_pr_reset_packet_data,
	.preserve = oracle_pr_preserve_active,
	.begin = oracle_pr_begin_delayed_capture,
};

#define PR_MUTANTS 8

static const struct pr_fns pr_mutants[PR_MUTANTS] = {
	{.reset = mutant_reset_highest_ts_zero, .preserve = NULL, .begin = NULL},
	{.reset = mutant_reset_keeps_received_audio, .preserve = NULL, .begin = NULL},
	{.reset = mutant_reset_skips_audio_offsets, .preserve = NULL, .begin = NULL},
	{.reset = mutant_reset_keeps_queue, .preserve = NULL, .begin = NULL},
	{.reset = NULL, .preserve = mutant_preserve_any_flag, .begin = NULL},
	{.reset = NULL, .preserve = NULL, .begin = mutant_begin_always_starts},
	{.reset = NULL, .preserve = NULL, .begin = mutant_begin_keeps_reconnecting},
	{.reset = NULL, .preserve = NULL, .begin = mutant_begin_skips_reset},
};

static struct pr_fns pr_with(unsigned mutant)
{
	struct pr_fns fns = pr_reference;
	const struct pr_fns *m;

	if (mutant < 1 || mutant > PR_MUTANTS)
		return fns;

	m = &pr_mutants[mutant - 1];
	if (m->reset != NULL)
		fns.reset = m->reset;
	if (m->preserve != NULL)
		fns.preserve = m->preserve;
	if (m->begin != NULL)
		fns.begin = m->begin;

	return fns;
}

/* The matrix: every function, three flag states, both capturing states, both
 * routes of a delayed capture, empty and loaded queue. */
unsigned oracle_output_packet_reset_case_count(void);

static struct pr_case pr_case_at(unsigned index)
{
	struct pr_case c;
	unsigned n = index;

	c.which = (int)(n % 3);
	n /= 3;
	c.flags = (n % 3) == 1 ? (uint32_t)OBS_OUTPUT_DELAY_PRESERVE : (n % 3) == 2 ? PR_DECOY_FLAGS : 0;
	n /= 3;
	c.capturing = (n % 2) != 0;
	n /= 2;
	c.reconnecting = (n % 2) != 0;
	n /= 2;
	c.queued = (n % 2) != 0 ? PR_QUEUED : 0;

	return c;
}

unsigned oracle_output_packet_reset_case_count(void)
{
	return PR_CASES;
}

/* A fixture holding something in every field the three functions touch. */
static void pr_setup(struct obs_output *output, const struct pr_case *c, void *kept[MAX_OUTPUT_VIDEO_ENCODERS])
{
	pthread_mutex_init(&output->interleaved_mutex, NULL);

	output->received_audio = true;
	output->highest_audio_ts = 7000;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		struct encoder_packet_time first = {.pts = (int64_t)i * 10};
		struct encoder_packet_time second = {.pts = (int64_t)i * 10 + 5};

		da_push_back(output->encoder_packet_times[i], &first);
		da_push_back(output->encoder_packet_times[i], &second);
		kept[i] = output->encoder_packet_times[i].array;

		output->received_video[i] = true;
		output->video_offsets[i] = 11;
		output->highest_video_ts[i] = 22;
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		output->audio_offsets[i] = 33;

	for (int i = 0; i < c->queued; i++) {
		struct encoder_packet packet;

		memset(&packet, 0, sizeof(packet));
		da_push_back(output->interleaved_packets, &packet);
	}

	output->delay_flags = c->flags;
	os_atomic_set_bool(&output->delay_capturing, c->capturing);
	os_atomic_set_bool(&output->reconnecting, c->reconnecting);
}

static void pr_teardown(struct obs_output *output)
{
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		da_free(output->encoder_packet_times[i]);
	/* The queued packets hold no buffer, so the queue can go without a
	 * release; free_packets()'s stand-in already freed it when it ran. */
	da_free(output->interleaved_packets);
	pthread_mutex_destroy(&output->interleaved_mutex);
}

static void pr_snapshot(struct obs_output *output, void *const kept[MAX_OUTPUT_VIDEO_ENCODERS], const struct pr_case *c,
			int64_t answer, struct pr_state *state)
{
	memset(state, 0, sizeof(*state));
	state->answer = answer;
	state->received_audio = output->received_audio ? 1 : 0;
	state->highest_audio_ts = output->highest_audio_ts;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		struct encoder_packet_time *storage = output->encoder_packet_times[i].array;
		size_t capacity = output->encoder_packet_times[i].capacity;

		state->received_video[i] = output->received_video[i] ? 1 : 0;
		state->video_offsets[i] = output->video_offsets[i];
		state->highest_video_ts[i] = output->highest_video_ts[i];
		state->time_num[i] = (int64_t)output->encoder_packet_times[i].num;
		state->time_capacity[i] = (int64_t)capacity;
		state->time_kept[i] = storage == kept[i] ? 1 : 0;
		state->time_stale[i] = storage != NULL && capacity > 0 ? storage[0].pts : -1;
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		state->audio_offsets[i] = output->audio_offsets[i];

	/* The first packet time after a reset: entry 0 of the kept storage. */
	if (c->which == PR_RESET && output->encoder_packet_times[0].array != NULL) {
		struct encoder_packet_time pushed = {.pts = 4242};

		da_push_back(output->encoder_packet_times[0], &pushed);
		state->pushed_num = (int64_t)output->encoder_packet_times[0].num;
		state->pushed_capacity = (int64_t)output->encoder_packet_times[0].capacity;
		state->pushed_kept = output->encoder_packet_times[0].array == kept[0] ? 1 : 0;
		state->pushed_pts = output->encoder_packet_times[0].array[0].pts;
	}

	state->queued_num = (int64_t)output->interleaved_packets.num;
	state->queued_freed = output->interleaved_packets.array == NULL && output->interleaved_packets.num == 0 &&
					      output->interleaved_packets.capacity == 0
				      ? 1
				      : 0;
	state->delay_flags = output->delay_flags;
	state->delay_capturing = os_atomic_load_bool(&output->delay_capturing) ? 1 : 0;
	state->reconnecting = os_atomic_load_bool(&output->reconnecting) ? 1 : 0;
	state->log = pr_current->log;
}

static void pr_run_one(const struct pr_case *c, const struct pr_fns *fns, bool reference, struct pr_state *state)
{
	struct obs_output *output = bzalloc(sizeof(*output));
	void *kept[MAX_OUTPUT_VIDEO_ENCODERS];
	struct pr_run run;
	int64_t answer = -1;

	memset(&run, 0, sizeof(run));
	run.output = output;
	pr_current = &run;

	pr_setup(output, c, kept);

	switch (c->which) {
	case PR_RESET:
		(reference ? pr_reference.reset : fns->reset)(output);
		break;
	case PR_PRESERVE:
		answer = (reference ? pr_reference.preserve : fns->preserve)(output) ? 1 : 0;
		break;
	default:
		answer = (reference ? pr_reference.begin : fns->begin)(output) ? 1 : 0;
		break;
	}

	pr_snapshot(output, kept, c, answer, state);
	pr_teardown(output);
	bfree(output);
	pr_current = NULL;
}

/* How many cases the functions disagree with the C originals on. */
unsigned oracle_output_packet_reset_probe(const struct pr_fns *actual);
unsigned oracle_output_packet_reset_mutant_probe(unsigned mutant);
unsigned oracle_output_packet_reset_mutant_count(void);

static unsigned pr_compare(const struct pr_fns *actual)
{
	unsigned mismatches = 0;

	for (unsigned index = 0; index < PR_CASES; index++) {
		struct pr_case c = pr_case_at(index);
		struct pr_state expected;
		struct pr_state got;

		pr_run_one(&c, NULL, true, &expected);
		pr_run_one(&c, actual, false, &got);

		if (memcmp(&expected, &got, sizeof(expected)) != 0)
			mismatches++;
	}

	return mismatches;
}

unsigned oracle_output_packet_reset_probe(const struct pr_fns *actual)
{
	return pr_compare(actual);
}

unsigned oracle_output_packet_reset_mutant_probe(unsigned mutant)
{
	struct pr_fns fns;

	if (mutant < 1 || mutant > PR_MUTANTS)
		return PR_CASES;

	fns = pr_with(mutant);
	return pr_compare(&fns);
}

unsigned oracle_output_packet_reset_mutant_count(void)
{
	return PR_MUTANTS;
}
