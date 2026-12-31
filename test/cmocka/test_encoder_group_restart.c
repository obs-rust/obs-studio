/* Encoders change groups on threads of their own while an output starts and stops
 * an encoder of one of the groups, over and over (#7706). A start and a stop
 * count the group's started encoders, and a group that has one takes nobody in
 * and lets nobody go.
 *
 * Meanwhile the test holds the group's mutex now and then: its members must stay
 * as they are, so a change that does not take the mutex shows. At the end each
 * encoder is on the list of the group it points at and on no other, and every
 * reference is gone.
 *
 * One member of the group never starts, so the group is never ready and nothing
 * waits for a video frame. An audio encoder on obs_get_audio() needs no video.
 * obs_startup() needs a display on Linux, so there the case skips without one
 * (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"
#include "util/platform.h"
#include "util/threading.h"

#define OUTPUT_ID "test_encoder_group_restart_output"
#define ENCODER_ID "test_encoder_group_restart_audio"
#define RESTARTS 25
#define MOVERS 3
#define GROUPS 2
#define WAIT_MS 10000
/* How long the test holds the mutex at a time. */
#define HOLD_MS 2
#define MAX_MEMBERS (MOVERS + 2)

static bool obs_up;
static volatile bool restarts_done;
static obs_encoder_group_t *groups[GROUPS];

/* The output, and the thread that restarts it. */
struct side {
	obs_output_t *output;
	volatile long packets;
	const char *failure;
	int at;
};

/* An encoder, and the thread that moves it. */
struct mover {
	obs_encoder_t *encoder;
	int first;
	long moved;
	const char *failure;
};

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "encoder group restart test";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return bzalloc(sizeof(int64_t));
}

static void encoder_destroy(void *data)
{
	bfree(data);
}

static bool encode(void *data, struct encoder_frame *frame, struct encoder_packet *pkt, bool *received)
{
	(void)data;
	static uint8_t payload[4] = {1, 2, 3, 4};
	pkt->data = payload;
	pkt->size = sizeof(payload);
	pkt->pts = frame->pts;
	pkt->dts = frame->pts;
	pkt->type = OBS_ENCODER_AUDIO;
	*received = true;
	return true;
}

static size_t frame_size(void *data)
{
	(void)data;
	return 1024;
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	(void)output;
	return bzalloc(sizeof(struct side *));
}

static void output_destroy(void *data)
{
	bfree(data);
}

static void output_packet(void *data, struct encoder_packet *pkt)
{
	if (pkt)
		os_atomic_inc_long(&(*(struct side **)data)->packets);
}

static bool output_start(void *data)
{
	obs_output_t *output = (*(struct side **)data)->output;
	return obs_output_can_begin_data_capture(output, 0) && obs_output_initialize_encoders(output, 0) &&
	       obs_output_begin_data_capture(output, 0);
}

static void output_stop(void *data, uint64_t ts)
{
	(void)ts;
	obs_output_end_data_capture((*(struct side **)data)->output);
}

/* A refused move writes an error line, thousands of times here. */
static void quiet_log(int level, const char *format, va_list args, void *param)
{
	(void)level;
	(void)format;
	(void)args;
	(void)param;
}

struct members {
	size_t num;
	obs_encoder_t *list[MAX_MEMBERS];
};

/* The caller holds the group's mutex. */
static struct members read_members(const obs_encoder_group_t *group)
{
	struct members now = {.num = group->encoders.num};
	for (size_t i = 0; i < now.num && i < MAX_MEMBERS; i++)
		now.list[i] = group->encoders.array[i];
	return now;
}

static bool same_members(const struct members *a, const struct members *b)
{
	return a->num == b->num && memcmp(a->list, b->list, sizeof(a->list)) == 0;
}

static struct members locked_members(obs_encoder_group_t *group)
{
	pthread_mutex_lock(&group->mutex);
	struct members now = read_members(group);
	pthread_mutex_unlock(&group->mutex);
	return now;
}

static bool wait_for_packet(struct side *side)
{
	long want = os_atomic_load_long(&side->packets) + 1;
	for (int ms = 0; ms < WAIT_MS; ms++) {
		if (os_atomic_load_long(&side->packets) >= want)
			return true;
		os_sleep_ms(1);
	}
	return false;
}

static bool wait_for_stop(struct side *side)
{
	for (int ms = 0; ms < WAIT_MS; ms++) {
		if (!obs_output_active(side->output))
			return true;
		os_sleep_ms(1);
	}
	return false;
}

/* cmocka's asserts work on the main thread only: this one reports. */
static void *restart_thread(void *param)
{
	struct side *side = param;
	for (side->at = 0; side->at < RESTARTS && !side->failure; side->at++) {
		if (!obs_output_start(side->output)) {
			side->failure = "the output did not start";
			break;
		}
		struct members started = locked_members(groups[0]);
		if (!wait_for_packet(side))
			side->failure = "no packet after a start";
		struct members later = locked_members(groups[0]);
		if (!same_members(&started, &later))
			side->failure = "a started group changed its members";
		obs_output_stop(side->output);
		if (!wait_for_stop(side))
			side->failure = "the output did not stop";
	}
	os_atomic_set_bool(&restarts_done, true);
	return NULL;
}

/* In turn into the one group, into the other and out of any. A group with a
 * started encoder refuses, and the encoder stays where it was. */
static void *move_thread(void *param)
{
	struct mover *mover = param;
	for (int turn = mover->first; !os_atomic_load_bool(&restarts_done); turn++) {
		obs_encoder_group_t *to = turn % 3 < GROUPS ? groups[turn % 3] : NULL;
		obs_encoder_group_t *from = mover->encoder->encoder_group;
		bool moved = obs_encoder_set_group(mover->encoder, to);
		if (mover->encoder->encoder_group != (moved ? to : from)) {
			mover->failure = "the encoder points at another group than it moved to";
			break;
		}
		mover->moved += moved && to != from;
		if (turn % 16 == 0)
			os_sleep_ms(1);
	}
	return NULL;
}

static int group_setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): the case skips\n");
		return 0;
	}
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed: the case skips\n");
		obs_shutdown();
		return 0;
	}
	struct obs_output_info output = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED,
		.get_name = type_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&output);
	struct obs_encoder_info encoder = {
		.id = ENCODER_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encode,
		.get_frame_size = frame_size,
	};
	obs_register_encoder(&encoder);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

static obs_encoder_t *new_encoder(const char *name)
{
	obs_encoder_t *encoder = obs_audio_encoder_create(ENCODER_ID, name, NULL, 0, NULL);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());
	return encoder;
}

static size_t times_listed(const struct members *members, const obs_encoder_t *encoder)
{
	size_t times = 0;
	for (size_t i = 0; i < members->num && i < MAX_MEMBERS; i++)
		times += members->list[i] == encoder;
	return times;
}

static bool is_alive(obs_weak_encoder_t *weak)
{
	obs_encoder_t *encoder = obs_weak_encoder_get_encoder(weak);
	obs_encoder_release(encoder);
	return encoder != NULL;
}

static void test_encoders_change_groups_while_an_output_restarts(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	log_handler_t log;
	void *log_param;
	base_get_log_handler(&log, &log_param);

	for (int i = 0; i < GROUPS; i++) {
		groups[i] = obs_encoder_group_create();
		assert_non_null(groups[i]);
	}
	obs_encoder_t *started = new_encoder("starts and stops");
	obs_encoder_t *idle = new_encoder("never starts");
	/* As a video encoder: a group's start takes the common multiple of its
	 * members' divisors, and the original C divides by an audio encoder's 0. */
	started->frame_rate_divisor = 1;
	assert_true(obs_encoder_set_group(started, groups[0]));
	assert_true(obs_encoder_set_group(idle, groups[0]));

	struct side side = {0};
	side.output = obs_output_create(OUTPUT_ID, "restarts", NULL, NULL);
	assert_non_null(side.output);
	*(struct side **)side.output->context.data = &side;
	obs_output_set_audio_encoder(side.output, started, 0);

	struct mover movers[MOVERS] = {0};
	static const char *names[MOVERS] = {"mover a", "mover b", "mover c"};
	for (int i = 0; i < MOVERS; i++) {
		movers[i].encoder = new_encoder(names[i]);
		movers[i].first = i;
	}

	base_set_log_handler(quiet_log, NULL);
	pthread_t restarting, moving[MOVERS];
	assert_int_equal(pthread_create(&restarting, NULL, restart_thread, &side), 0);
	for (int i = 0; i < MOVERS; i++)
		assert_int_equal(pthread_create(&moving[i], NULL, move_thread, &movers[i]), 0);

	long changes = 0;
	while (!os_atomic_load_bool(&restarts_done)) {
		for (int i = 0; i < GROUPS; i++) {
			pthread_mutex_lock(&groups[i]->mutex);
			struct members before = read_members(groups[i]);
			for (int ms = 0; ms < HOLD_MS; ms++) {
				os_sleep_ms(1);
				struct members now = read_members(groups[i]);
				changes += !same_members(&before, &now);
			}
			pthread_mutex_unlock(&groups[i]->mutex);
			os_sleep_ms(1);
		}
	}
	pthread_join(restarting, NULL);
	for (int i = 0; i < MOVERS; i++)
		pthread_join(moving[i], NULL);
	base_set_log_handler(log, log_param);

	if (side.failure)
		fprintf(stderr, "restart %d: %s\n", side.at, side.failure);
	assert_null(side.failure);
	assert_int_equal(changes, 0);
	struct members left[GROUPS] = {locked_members(groups[0]), locked_members(groups[1])};
	size_t in_groups = 0;
	for (int i = 0; i < MOVERS; i++) {
		assert_null(movers[i].failure);
		assert_true(movers[i].moved > 0);
		for (int g = 0; g < GROUPS; g++) {
			size_t want = movers[i].encoder->encoder_group == groups[g];
			assert_int_equal(times_listed(&left[g], movers[i].encoder), want);
			in_groups += want;
		}
	}
	assert_int_equal(left[0].num + left[1].num, in_groups + 2);
	assert_int_equal(groups[0]->num_encoders_started, 0);

	/* The groups hold the last references: who is in none is gone at once, the
	 * others go with their group. */
	obs_encoder_t *encoders[MAX_MEMBERS] = {started, idle};
	for (int i = 0; i < MOVERS; i++)
		encoders[2 + i] = movers[i].encoder;
	obs_weak_encoder_t *weak[MAX_MEMBERS];
	obs_output_release(side.output);
	for (int i = 0; i < MAX_MEMBERS; i++) {
		bool grouped = encoders[i]->encoder_group != NULL;
		weak[i] = obs_encoder_get_weak_encoder(encoders[i]);
		obs_encoder_release(encoders[i]);
		assert_int_equal(is_alive(weak[i]), grouped);
	}
	for (int i = 0; i < GROUPS; i++)
		obs_encoder_group_destroy(groups[i]);
	for (int i = 0; i < MAX_MEMBERS; i++) {
		assert_false(is_alive(weak[i]));
		obs_weak_encoder_release(weak[i]);
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_encoders_change_groups_while_an_output_restarts),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
