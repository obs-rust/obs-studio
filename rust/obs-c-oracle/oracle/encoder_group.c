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

/* How often this thread holds a test group's mutex, and how often it has
 * locked one. */
static THREAD_LOCAL int eg_held;
static THREAD_LOCAL int eg_locks;

static int eg_lock(pthread_mutex_t *mutex)
{
	if (eg_hooks)
		return eg_hooks->lock(mutex);
	int ret = pthread_mutex_lock(mutex);
	eg_held++;
	eg_locks++;
	return ret;
}

static int eg_unlock(pthread_mutex_t *mutex)
{
	if (eg_hooks)
		return eg_hooks->unlock(mutex);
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

struct obs_encoder_group *oracle_encoder_group_new(void)
{
	struct obs_encoder_group *group = calloc(1, sizeof(*group));
	if (!group || pthread_mutex_init(&group->mutex, NULL) != 0)
		abort();
	eg_held = 0;
	eg_locks = 0;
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

#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock eg_lock
#define pthread_mutex_unlock eg_unlock
#include "encoder_group_fields.inc"
