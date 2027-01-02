#include "libobs/build/libobs.pch.h"

/* The source profiler's walk of the encoder list (#6046): under
 * encoders_mutex, without a reference. obs_encoder_destroy() takes an
 * encoder off the list (obs_context_data_free()) only after its plugin's
 * destroy, so every encoder seen here is whole. Each read puts the slowest
 * call back to 0. */
void obs_encoder_profiler_enum(void (*cb)(void *param, const struct obs_encoder_profiler_info *info), void *param)
{
	pthread_mutex_lock(&obs->data.encoders_mutex);
	/* context is an encoder's first member: next points at the next encoder */
	for (struct obs_encoder *encoder = obs->data.first_encoder; encoder;
	     encoder = (struct obs_encoder *)encoder->context.next) {
		const obs_module_t *owner = obs_context_owner(&encoder->context);
		const struct obs_encoder_profiler_info info = {
			.serial = encoder->profiler_serial,
			.name = obs_context_name_load(&encoder->context),
			.plugin = owner ? owner->mod_name : NULL,
			.video = encoder->info.type == OBS_ENCODER_VIDEO,
			.ns = (uint32_t)os_atomic_load_long(&encoder->profiler_ns),
			.calls = (uint32_t)os_atomic_load_long(&encoder->profiler_calls),
			.max_ns = (uint32_t)os_atomic_exchange_long(&encoder->profiler_max_ns, 0),
		};
		cb(param, &info);
	}
	pthread_mutex_unlock(&obs->data.encoders_mutex);
}
