#include "libobs/build/libobs-ported-output-delay.pch.h"

/* The delayed start from the composed obs_output_start() (#8092). The join in
 * obs_output_can_begin_data_capture() stays outside the video reset lock, and
 * the output is checked again under it before anything changes. Hidden in
 * libobs: not EXPORT. */
bool obs_output_delay_start_checked(obs_output_t *output)
{
	od_fields_t f = obs_output_delay_fields(output);
	struct delay_data dd = {
		.msg = DELAY_MSG_START,
		.ts = os_gettime_ns(),
	};

	if (!od_delay_active(&f)) {
		obs_output_delay_reset_unlock();
		bool can_begin = obs_output_can_begin_data_capture(output, 0);
		obs_output_delay_reset_lock();
		if (!can_begin)
			return false;
		if (!od_delay_active(&f)) {
			if (os_atomic_load_bool(f.starting)) {
				blog(LOG_WARNING, "Output '%s' is already starting", *f.name);
				return false;
			}
			if (obs_output_delay_active(output) || !obs_output_delay_ready(output))
				return false;
			os_atomic_set_bool(f.starting, true);
			if (!obs_output_initialize_encoders(output, 0)) {
				os_atomic_set_bool(f.starting, false);
				return false;
			}
		}
	}

	pthread_mutex_lock(f.delay_mutex);
	deque_push_back(f.delay_data, &dd, sizeof(dd));
	pthread_mutex_unlock(f.delay_mutex);

	os_atomic_inc_long(f.delay_restart_refs);

	if (od_delay_active(&f)) {
		obs_output_delay_signal(output, "starting");
		return true;
	}

	if (!obs_output_begin_data_capture(output, 0)) {
		obs_output_cleanup_delay(output);
		return false;
	}

	return true;
}
