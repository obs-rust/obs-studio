#include "libobs/build/libobs.pch.h"

/* The source profiler's walk of the output list (#6057): under
 * outputs_mutex, without a reference. obs_output_destroy() takes an output
 * off the list (obs_context_data_remove()) before its plugin's destroy, so
 * every output seen here is whole. Each read puts the slowest call back to
 * 0. */
void obs_output_profiler_enum(void (*cb)(void *param, const struct obs_output_profiler_info *info), void *param)
{
	pthread_mutex_lock(&obs->data.outputs_mutex);
	/* context is an output's first member: next points at the next output */
	for (struct obs_output *output = obs->data.first_output; output;
	     output = (struct obs_output *)output->context.next) {
		const obs_module_t *owner = obs_context_owner(&output->context);
		const struct obs_output_profiler_info info = {
			.serial = output->profiler_serial,
			.name = output->context.name,
			.plugin = owner ? owner->mod_name : NULL,
			.encoded = (output->info.flags & OBS_OUTPUT_ENCODED) != 0,
			.ns = (uint32_t)os_atomic_load_long(&output->profiler.ns),
			.calls = (uint32_t)os_atomic_load_long(&output->profiler.calls),
			.max_ns = (uint32_t)os_atomic_exchange_long(&output->profiler.max_ns, 0),
		};
		cb(param, &info);
	}
	pthread_mutex_unlock(&obs->data.outputs_mutex);
}
