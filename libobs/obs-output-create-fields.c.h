#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_create() (#6268). The Rust core runs them
 * in the original's order and decides which run; C keeps the type lookup,
 * the allocation, every mutex and event, the context and its signals, the
 * logs, the info copy and owner, the core media, the defaults, the
 * reconnect defaults, the control block, the profiler serial, the list
 * insertion, the plugin's create and the failure path's destroy, so no
 * layout is mirrored. The C reference's original
 * (libobs.ported-output-create) reaches the unity-local flag_encoded() of
 * obs-output.c.h through obs_output_create_entry_encoded(). Hidden in
 * libobs: not EXPORT. */

#define RECONNECT_RETRY_BASE_EXP 1.5f

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool flag_encoded(const struct obs_output *output);

static const char *output_signals[] = {
	"void start(ptr output)",
	"void stop(ptr output, int code)",
	"void pause(ptr output)",
	"void unpause(ptr output)",
	"void starting(ptr output)",
	"void stopping(ptr output)",
	"void activate(ptr output)",
	"void deactivate(ptr output)",
	"void reconnect(ptr output)",
	"void reconnect_success(ptr output)",
	NULL,
};

const struct obs_output_info *obs_output_create_entry_find(const char *id);
obs_output_t *obs_output_create_entry_alloc(void);
bool obs_output_create_entry_init_mutex(obs_output_t *output, uint32_t which);
bool obs_output_create_entry_init_stopping_event(obs_output_t *output);
bool obs_output_create_entry_init_context(obs_output_t *output, const char *name, obs_data_t *settings,
					  obs_data_t *hotkey_data);
void obs_output_create_entry_add_signals(obs_output_t *output);
void obs_output_create_entry_signal_stopping(obs_output_t *output);
void obs_output_create_entry_log_not_found(const char *id);
void obs_output_create_entry_own_id(obs_output_t *output, const char *id);
void obs_output_create_entry_copy_info(obs_output_t *output, const struct obs_output_info *info);
void obs_output_create_entry_set_owner(obs_output_t *output, const struct obs_output_info *info);
bool obs_output_create_entry_encoded(const obs_output_t *output);
void obs_output_create_entry_use_core_video(obs_output_t *output);
void obs_output_create_entry_use_core_audio(obs_output_t *output);
bool obs_output_create_entry_has_get_defaults(const obs_output_t *output);
void obs_output_create_entry_get_defaults(obs_output_t *output);
bool obs_output_create_entry_init_reconnect_event(obs_output_t *output);
void obs_output_create_entry_set_reconnect_defaults(obs_output_t *output);
void obs_output_create_entry_set_valid(obs_output_t *output);
void obs_output_create_entry_init_control(obs_output_t *output);
void obs_output_create_entry_assign_serial(obs_output_t *output);
void obs_output_create_entry_insert(obs_output_t *output);
void obs_output_create_entry_plugin_create(obs_output_t *output, const struct obs_output_info *info);
bool obs_output_create_entry_has_data(const obs_output_t *output);
void obs_output_create_entry_log_create_failed(const char *name);
void obs_output_create_entry_log_created(const char *name, const char *id);
void obs_output_create_entry_destroy(obs_output_t *output);

const struct obs_output_info *obs_output_create_entry_find(const char *id)
{
	return find_output(id);
}

obs_output_t *obs_output_create_entry_alloc(void)
{
	struct obs_output *output = bzalloc(sizeof(struct obs_output));
	pthread_mutex_init_value(&output->interleaved_mutex);
	pthread_mutex_init_value(&output->delay_mutex);
	pthread_mutex_init_value(&output->pause.mutex);
	pthread_mutex_init_value(&output->pkt_callbacks_mutex);
	return output;
}

/* 0: interleaved, 1: delay, 2: pause, 3: packet callbacks. */
bool obs_output_create_entry_init_mutex(obs_output_t *output, uint32_t which)
{
	pthread_mutex_t *mutex = which == 0   ? &output->interleaved_mutex
				 : which == 1 ? &output->delay_mutex
				 : which == 2 ? &output->pause.mutex
					      : &output->pkt_callbacks_mutex;
	return pthread_mutex_init(mutex, NULL) == 0;
}

bool obs_output_create_entry_init_stopping_event(obs_output_t *output)
{
	return os_event_init(&output->stopping_event, OS_EVENT_TYPE_MANUAL) == 0;
}

bool obs_output_create_entry_init_context(obs_output_t *output, const char *name, obs_data_t *settings,
					  obs_data_t *hotkey_data)
{
	return obs_context_data_init(&output->context, OBS_OBJ_TYPE_OUTPUT, settings, name, NULL, hotkey_data, false);
}

void obs_output_create_entry_add_signals(obs_output_t *output)
{
	signal_handler_add_array(output->context.signals, output_signals);
}

void obs_output_create_entry_signal_stopping(obs_output_t *output)
{
	os_event_signal(output->stopping_event);
}

void obs_output_create_entry_log_not_found(const char *id)
{
	blog(LOG_ERROR, "Output ID '%s' not found", id);
}

void obs_output_create_entry_own_id(obs_output_t *output, const char *id)
{
	output->info.id = bstrdup(id);
	output->owns_info_id = true;
}

void obs_output_create_entry_copy_info(obs_output_t *output, const struct obs_output_info *info)
{
	output->info = *info;
}

void obs_output_create_entry_set_owner(obs_output_t *output, const struct obs_output_info *info)
{
	output->context.owner = obs_output_get_module(info->id);
}

bool obs_output_create_entry_encoded(const obs_output_t *output)
{
	return flag_encoded(output);
}

void obs_output_create_entry_use_core_video(obs_output_t *output)
{
	output->video = obs_get_video();
}

void obs_output_create_entry_use_core_audio(obs_output_t *output)
{
	output->audio = obs_get_audio();
}

bool obs_output_create_entry_has_get_defaults(const obs_output_t *output)
{
	return output->info.get_defaults != NULL;
}

void obs_output_create_entry_get_defaults(obs_output_t *output)
{
	output->info.get_defaults(output->context.settings);
}

bool obs_output_create_entry_init_reconnect_event(obs_output_t *output)
{
	return os_event_init(&output->reconnect_stop_event, OS_EVENT_TYPE_MANUAL) == 0;
}

void obs_output_create_entry_set_reconnect_defaults(obs_output_t *output)
{
	output->reconnect_retry_sec = 2;
	output->reconnect_retry_max = 20;
	output->reconnect_retry_exp = RECONNECT_RETRY_BASE_EXP + (rand_float(0) * 0.05f);
}

void obs_output_create_entry_set_valid(obs_output_t *output)
{
	output->valid = true;
}

void obs_output_create_entry_init_control(obs_output_t *output)
{
	obs_context_init_control(&output->context, output, (obs_destroy_cb)obs_output_destroy);
}

void obs_output_create_entry_assign_serial(obs_output_t *output)
{
	/* The source profiler knows an output by its serial number, not its
	 * address, which a new output can reuse (#6057). */
	static volatile long output_serials = 0;
	output->profiler_serial = (uint64_t)(unsigned long)os_atomic_inc_long(&output_serials);
}

void obs_output_create_entry_insert(obs_output_t *output)
{
	obs_context_data_insert(&output->context, &obs->data.outputs_mutex, &obs->data.first_output);
}

void obs_output_create_entry_plugin_create(obs_output_t *output, const struct obs_output_info *info)
{
	output->context.data = info->create(output->context.settings, output);
}

bool obs_output_create_entry_has_data(const obs_output_t *output)
{
	return output->context.data != NULL;
}

void obs_output_create_entry_log_create_failed(const char *name)
{
	blog(LOG_ERROR, "Failed to create output '%s'!", name);
}

void obs_output_create_entry_log_created(const char *name, const char *id)
{
	blog(LOG_DEBUG, "output '%s' (%s) created", name, id);
}

void obs_output_create_entry_destroy(obs_output_t *output)
{
	obs_output_destroy(output);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef RECONNECT_RETRY_BASE_EXP
