#include "libobs/build/libobs.pch.h"

/* Native primitives only; Rust owns the lifecycle ordering. The members and the
 * lock have their own owner (obs-encoder-group-fields.c.h, #7706). */
struct obs_encoder_group_lifecycle_fields obs_encoder_group_lifecycle_fields(obs_encoder_group_t *group)
{
	return (struct obs_encoder_group_lifecycle_fields){&group->num_encoders_started, &group->destroy_on_stop};
}

obs_encoder_group_t *obs_encoder_group_lifecycle_alloc(void)
{
	return bzalloc(sizeof(struct obs_encoder_group));
}

void obs_encoder_group_lifecycle_free(obs_encoder_group_t *group)
{
	bfree(group);
}

bool obs_encoder_group_lifecycle_init(obs_encoder_group_t *group)
{
	pthread_mutex_init_value(&group->mutex);
	return pthread_mutex_init(&group->mutex, NULL) == 0;
}

void obs_encoder_group_lifecycle_mutex_destroy(obs_encoder_group_t *group)
{
	pthread_mutex_destroy(&group->mutex);
}
