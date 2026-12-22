#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust add_ready_encoder_group(). The core's
 * encoder_group_mutex and its ready_encoder_groups list stay in C; Rust
 * takes the weak reference, then locks, appends and unlocks, in the
 * original's order. As in the original, the core global is live. */
void obs_add_ready_encoder_group_lock(void);
void obs_add_ready_encoder_group_lock(void)
{
	pthread_mutex_lock(&obs->video.encoder_group_mutex);
}

void obs_add_ready_encoder_group_unlock(void);
void obs_add_ready_encoder_group_unlock(void)
{
	pthread_mutex_unlock(&obs->video.encoder_group_mutex);
}

struct darray *obs_add_ready_encoder_group_list(void);
struct darray *obs_add_ready_encoder_group_list(void)
{
	return &obs->video.ready_encoder_groups.da;
}
