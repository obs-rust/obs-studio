/* The production adapters of the Rust owner of an encoder group's members
 * (libobs/obs-encoder-group-fields.c.h, #7706), compiled here once for every
 * test binary, and test groups and encoders that C fills and reads. */
#include "encoder_group.h"
#include <stdlib.h>

static THREAD_LOCAL const struct oracle_encoder_group_hooks *eg_hooks;

void oracle_encoder_group_set(const struct oracle_encoder_group_hooks *hooks)
{
	eg_hooks = hooks;
}

static THREAD_LOCAL oracle_foreign_group_fn eg_foreign_lock, eg_foreign_unlock;
static THREAD_LOCAL oracle_foreign_started_fn eg_foreign_started;

void oracle_encoder_group_foreign(oracle_foreign_group_fn lock, oracle_foreign_started_fn started,
				  oracle_foreign_group_fn unlock)
{
	eg_foreign_lock = lock;
	eg_foreign_started = started;
	eg_foreign_unlock = unlock;
}

/* How often this thread holds a test group's mutex, and how often it has
 * locked one. */
static THREAD_LOCAL int eg_held;
static THREAD_LOCAL int eg_locks;

static int eg_lock(pthread_mutex_t *mutex)
{
	if (eg_hooks)
		return eg_hooks->lock(mutex);
	if (eg_foreign_lock) {
		eg_foreign_lock((char *)mutex - offsetof(struct obs_encoder_group, mutex));
		return 0;
	}
	int ret = pthread_mutex_lock(mutex);
	eg_held++;
	eg_locks++;
	return ret;
}

static int eg_unlock(pthread_mutex_t *mutex)
{
	if (eg_hooks)
		return eg_hooks->unlock(mutex);
	if (eg_foreign_unlock) {
		eg_foreign_unlock((char *)mutex - offsetof(struct obs_encoder_group, mutex));
		return 0;
	}
	eg_held--;
	return pthread_mutex_unlock(mutex);
}

struct obs_encoder_group *oracle_encoder_group_new(void);
void oracle_encoder_group_delete(struct obs_encoder_group *group);
struct obs_encoder *oracle_encoder_group_encoder_new(void);
void oracle_encoder_group_encoder_delete(struct obs_encoder *encoder);
void oracle_encoder_group_add(struct obs_encoder_group *group, struct obs_encoder *encoder);
size_t oracle_encoder_group_num(const struct obs_encoder_group *group);
bool oracle_encoder_group_has_array(const struct obs_encoder_group *group);
const struct obs_encoder *oracle_encoder_group_at(const struct obs_encoder_group *group, size_t idx);
const struct obs_encoder_group *oracle_encoder_group_of(const struct obs_encoder *encoder);
void oracle_encoder_group_held(int *held, int *locks);
void oracle_encoder_group_state(struct obs_encoder_group *group, uint64_t *values, bool write);

struct obs_encoder_group *oracle_encoder_group_new(void)
{
	struct obs_encoder_group *group = calloc(1, sizeof(*group));
	if (!group || pthread_mutex_init(&group->mutex, NULL) != 0)
		abort();
	eg_held = 0;
	eg_locks = 0;
	oracle_encoder_group_foreign(NULL, NULL, NULL);
	return group;
}

void oracle_encoder_group_delete(struct obs_encoder_group *group)
{
	da_free(group->encoders);
	pthread_mutex_destroy(&group->mutex);
	free(group);
}

struct obs_encoder *oracle_encoder_group_encoder_new(void)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder)
		abort();
	return encoder;
}

void oracle_encoder_group_encoder_delete(struct obs_encoder *encoder)
{
	free(encoder);
}

void oracle_encoder_group_add(struct obs_encoder_group *group, struct obs_encoder *encoder)
{
	da_push_back(group->encoders, &encoder);
	encoder->encoder_group = group;
}

size_t oracle_encoder_group_num(const struct obs_encoder_group *group)
{
	return group->encoders.num;
}

bool oracle_encoder_group_has_array(const struct obs_encoder_group *group)
{
	return group->encoders.array != NULL;
}

const struct obs_encoder *oracle_encoder_group_at(const struct obs_encoder_group *group, size_t idx)
{
	return group->encoders.array[idx];
}

const struct obs_encoder_group *oracle_encoder_group_of(const struct obs_encoder *encoder)
{
	return encoder->encoder_group;
}

void oracle_encoder_group_held(int *held, int *locks)
{
	*held = eg_held;
	*locks = eg_locks;
}

/* The nine fields of the group's state, in the order of the struct; `write`
 * stores the values, otherwise they are read. */
void oracle_encoder_group_state(struct obs_encoder_group *group, uint64_t *values, bool write)
{
	if (write) {
		group->destroy_on_stop = values[0] != 0;
		group->num_encoders_started = (uint32_t)values[1];
		group->start_timestamp = values[2];
		group->frame_rate_divisors_lcm = (uint32_t)values[3];
		group->reconfigure_request = values[4];
		group->next_pts = (int64_t)values[5];
		group->encoders_updated_next_pts = (uint32_t)values[6];
		group->encoders_reconfigured = (uint32_t)values[7];
		group->reconfigure_again = values[8] != 0;
	} else {
		values[0] = group->destroy_on_stop;
		values[1] = group->num_encoders_started;
		values[2] = group->start_timestamp;
		values[3] = group->frame_rate_divisors_lcm;
		values[4] = group->reconfigure_request;
		values[5] = (uint64_t)group->next_pts;
		values[6] = group->encoders_updated_next_pts;
		values[7] = group->encoders_reconfigured;
		values[8] = group->reconfigure_again;
	}
}

#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock eg_lock
#define pthread_mutex_unlock eg_unlock
struct obs_encoder_group_state eg_state(obs_encoder_group_t *group);
#define obs_encoder_group_state_of eg_state
#include "encoder_group_fields.inc"
#undef obs_encoder_group_state_of

/* The real name, which the owner asks. */
struct obs_encoder_group_state obs_encoder_group_state_of(obs_encoder_group_t *group)
{
	if (!eg_hooks && eg_foreign_started)
		return (struct obs_encoder_group_state){.num_encoders_started = eg_foreign_started(group)};
	return eg_state(group);
}
