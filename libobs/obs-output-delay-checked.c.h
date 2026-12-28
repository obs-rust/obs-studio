#include "libobs/build/libobs-ported-output-delay.pch.h"

/* The delayed start from the composed obs_output_start() (#8092). The join in
 * obs_output_can_begin_data_capture() stays outside the video reset lock. The
 * lock is taken only for admission, publishing `starting` before the unlocked
 * encoder initialization, and on failure to clear `starting` again. Hidden in
 * libobs: not EXPORT. */
bool obs_output_delay_start_checked(obs_output_t *output)
{
	struct obs_output_delay_fields f = obs_output_delay_fields(output);
	struct delay_data dd = {
		.msg = DELAY_MSG_START,
		.ts = os_gettime_ns(),
	};

	if (!os_atomic_load_bool(f.delay_active)) {
		if (!obs_output_can_begin_data_capture(output, 0))
			return false;
		obs_output_delay_reset_lock();
		if (os_atomic_load_bool(f.delay_active)) {
			obs_output_delay_reset_unlock();
		} else if (os_atomic_load_bool(f.starting)) {
			obs_output_delay_reset_unlock();
			blog(LOG_WARNING, "Output '%s' is already starting", *f.name);
			return false;
		} else if (obs_output_delay_active(output) || !obs_output_delay_ready(output)) {
			obs_output_delay_reset_unlock();
			return false;
		} else {
			os_atomic_set_bool(f.starting, true);
			obs_output_delay_reset_unlock();
			if (!obs_output_initialize_encoders(output, 0)) {
				obs_output_delay_reset_lock();
				os_atomic_set_bool(f.starting, false);
				obs_output_delay_reset_unlock();
				return false;
			}
		}
	}

	pthread_mutex_lock(f.delay_mutex);
	deque_push_back(f.delay_data, &dd, sizeof(dd));
	pthread_mutex_unlock(f.delay_mutex);

	os_atomic_inc_long(f.delay_restart_refs);

	if (os_atomic_load_bool(f.delay_active)) {
		obs_output_delay_signal(output, "starting");
		return true;
	}

	if (!obs_output_begin_data_capture(output, 0)) {
		obs_output_cleanup_delay(output);
		return false;
	}

	return true;
}
