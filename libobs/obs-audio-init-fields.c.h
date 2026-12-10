#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_init_audio(), stop_audio() and
 * obs_free_audio() (#6528): each is one step of the original on the core's
 * private audio state, which stays in C. The order, the early returns, the
 * monitoring device's default name and id and the log lines are the Rust
 * shim's; the C reference keeps the original (obs-audio-init.c.h). */

/* pthread_mutex_init_value() then pthread_mutex_init_recursive() on
 * monitoring_mutex; true when the init succeeded. */
bool obs_audio_init_monitoring_mutex(void);
bool obs_audio_init_monitoring_mutex(void)
{
	struct obs_core_audio *audio = &obs->audio;

	pthread_mutex_init_value(&audio->monitoring_mutex);
	return pthread_mutex_init_recursive(&audio->monitoring_mutex) == 0;
}

bool obs_audio_init_task_mutex(void);
bool obs_audio_init_task_mutex(void)
{
	return pthread_mutex_init(&obs->audio.task_mutex, NULL) == 0;
}

void obs_audio_init_destroy_monitoring_mutex(void);
void obs_audio_init_destroy_monitoring_mutex(void)
{
	pthread_mutex_destroy(&obs->audio.monitoring_mutex);
}

void obs_audio_init_destroy_task_mutex(void);
void obs_audio_init_destroy_task_mutex(void)
{
	pthread_mutex_destroy(&obs->audio.task_mutex);
}

void obs_audio_init_set_mutexes_initialised(void);
void obs_audio_init_set_mutexes_initialised(void)
{
	obs->audio.mutexes_initialised = true;
}

bool obs_audio_init_mutexes_initialised(void);
bool obs_audio_init_mutexes_initialised(void)
{
	return obs->audio.mutexes_initialised;
}

/* The first audio task: set_audio_thread(), which marks the audio thread. */
void obs_audio_init_queue_audio_thread(void);
void obs_audio_init_queue_audio_thread(void)
{
	struct obs_task_info audio_init = {.task = set_audio_thread};
	deque_push_back(&obs->audio.tasks, &audio_init, sizeof(audio_init));
}

/* bstrdup() copies of the name and id the Rust passes. */
void obs_audio_init_set_monitoring_device(const char *name, const char *id);
void obs_audio_init_set_monitoring_device(const char *name, const char *id)
{
	struct obs_core_audio *audio = &obs->audio;

	audio->monitoring_device_name = bstrdup(name);
	audio->monitoring_device_id = bstrdup(id);
}

void obs_audio_init_clear_duplicating_source(void);
void obs_audio_init_clear_duplicating_source(void)
{
	obs->audio.monitoring_duplicating_source = NULL;
}

bool obs_audio_init_monitoring_mix_enabled(void);
bool obs_audio_init_monitoring_mix_enabled(void)
{
	return obs_host_monitoring_mix_enabled();
}

/* The monitoring mix at the info's rate and channel count; true when it was
 * created. */
bool obs_audio_init_create_monitoring_mix(const struct audio_output_info *ai);
bool obs_audio_init_create_monitoring_mix(const struct audio_output_info *ai)
{
	struct obs_core_audio *audio = &obs->audio;

	audio->monitoring_mix = monitoring_mix_create(ai->samples_per_sec, (uint32_t)get_audio_channels(ai->speakers));
	return audio->monitoring_mix != NULL;
}

/* The core's "deduplication_changed" signal and its handler. */
void obs_audio_init_connect_deduplication(void);
void obs_audio_init_connect_deduplication(void)
{
	signal_handler_add(obs->signals, "void deduplication_changed(ptr source)");
	signal_handler_connect(obs->signals, "deduplication_changed", apply_monitoring_deduplication, NULL);
}

/* audio_output_open()'s AUDIO_OUTPUT_* code. */
int obs_audio_init_open_output(struct audio_output_info *ai);
int obs_audio_init_open_output(struct audio_output_info *ai)
{
	return audio_output_open(&obs->audio.audio, ai);
}

bool obs_audio_init_has_output(void);
bool obs_audio_init_has_output(void)
{
	return obs->audio.audio != NULL;
}

void obs_audio_init_close_output(void);
void obs_audio_init_close_output(void)
{
	audio_output_close(obs->audio.audio);
}

void obs_audio_init_clear_output(void);
void obs_audio_init_clear_output(void)
{
	obs->audio.audio = NULL;
}

/* The render bookkeeping: buffered_timestamps, render_order and root_nodes. */
void obs_audio_init_free_render_lists(void);
void obs_audio_init_free_render_lists(void)
{
	struct obs_core_audio *audio = &obs->audio;

	deque_free(&audio->buffered_timestamps);
	da_free(audio->render_order);
	da_free(audio->root_nodes);
}

/* The monitor list and the monitoring device's name and id. */
void obs_audio_init_free_monitoring(void);
void obs_audio_init_free_monitoring(void)
{
	struct obs_core_audio *audio = &obs->audio;

	da_free(audio->monitors);
	bfree(audio->monitoring_device_name);
	bfree(audio->monitoring_device_id);
}

void obs_audio_init_destroy_monitoring_mix(void);
void obs_audio_init_destroy_monitoring_mix(void)
{
	struct obs_core_audio *audio = &obs->audio;

	monitoring_mix_destroy(audio->monitoring_mix);
	audio->monitoring_mix = NULL;
}

void obs_audio_init_free_tasks(void);
void obs_audio_init_free_tasks(void)
{
	deque_free(&obs->audio.tasks);
}

/* Every field of the core's audio state zeroed. */
void obs_audio_init_clear(void);
void obs_audio_init_clear(void)
{
	memset(&obs->audio, 0, sizeof(struct obs_core_audio));
}
