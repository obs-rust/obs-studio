#include "libobs/build/libobs.pch.h"

static void set_audio_thread(void *unused);

static bool obs_init_audio(struct audio_output_info *ai)
{
	struct obs_core_audio *audio = &obs->audio;
	int errorcode;

	pthread_mutex_init_value(&audio->monitoring_mutex);

	if (pthread_mutex_init_recursive(&audio->monitoring_mutex) != 0)
		return false;
	if (pthread_mutex_init(&audio->task_mutex, NULL) != 0) {
		pthread_mutex_destroy(&audio->monitoring_mutex);
		return false;
	}
	/* Both are live now; obs_free_audio() may only destroy them from here on.
	 * A reset with no info (obs_reset_audio2(NULL)) reaches obs_free_audio()
	 * on a core that was never opened, and destroying an uninitialised mutex
	 * faults on the Windows pthread layer (the Windows Tier 2 lane segfaulted
	 * in test_core_setup_rules_steps, #2910). */
	audio->mutexes_initialised = true;

	struct obs_task_info audio_init = {.task = set_audio_thread};
	deque_push_back(&audio->tasks, &audio_init, sizeof(audio_init));

	audio->monitoring_device_name = bstrdup("Default");
	audio->monitoring_device_id = bstrdup("default");
	audio->monitoring_duplicating_source = NULL;
	if (obs_host_monitoring_mix_enabled()) {
		audio->monitoring_mix =
			monitoring_mix_create(ai->samples_per_sec, (uint32_t)get_audio_channels(ai->speakers));
		if (!audio->monitoring_mix)
			blog(LOG_ERROR, "Failed to create audio monitoring mix");
	}

	signal_handler_add(obs->signals, "void deduplication_changed(ptr source)");
	signal_handler_connect(obs->signals, "deduplication_changed", apply_monitoring_deduplication, NULL);

	errorcode = audio_output_open(&audio->audio, ai);
	if (errorcode == AUDIO_OUTPUT_SUCCESS)
		return true;
	else if (errorcode == AUDIO_OUTPUT_INVALIDPARAM)
		blog(LOG_ERROR, "Invalid audio parameters specified");
	else
		blog(LOG_ERROR, "Could not open audio output");

	return false;
}

static void stop_audio(void)
{
	struct obs_core_audio *audio = &obs->audio;

	if (audio->audio) {
		audio_output_close(audio->audio);
		audio->audio = NULL;
	}
}

static void obs_free_audio(void)
{
	struct obs_core_audio *audio = &obs->audio;
	if (audio->audio)
		audio_output_close(audio->audio);

	deque_free(&audio->buffered_timestamps);
	da_free(audio->render_order);
	da_free(audio->root_nodes);

	da_free(audio->monitors);
	bfree(audio->monitoring_device_name);
	bfree(audio->monitoring_device_id);
	monitoring_mix_destroy(audio->monitoring_mix);
	audio->monitoring_mix = NULL;
	deque_free(&audio->tasks);
	/* Only the mutexes obs_init_audio() actually created; this also runs for
	 * a core that was never opened (obs_reset_audio2(NULL), #2910). */
	if (audio->mutexes_initialised) {
		pthread_mutex_destroy(&audio->task_mutex);
		pthread_mutex_destroy(&audio->monitoring_mutex);
	}

	memset(audio, 0, sizeof(struct obs_core_audio));
}
