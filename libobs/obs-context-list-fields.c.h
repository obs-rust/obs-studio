#include "libobs/build/libobs.pch.h"

/* Thin live field adapters for the Rust port of the context list trio
 * (#6387): the private struct obs_context_data list fields and the list
 * mutex stay in C while Rust owns the linking. */

pthread_mutex_t *obs_context_list_mutex(const struct obs_context_data *context);
pthread_mutex_t *obs_context_list_mutex(const struct obs_context_data *context)
{
	return context->mutex;
}

void obs_context_list_set_mutex(struct obs_context_data *context, pthread_mutex_t *mutex);
void obs_context_list_set_mutex(struct obs_context_data *context, pthread_mutex_t *mutex)
{
	context->mutex = mutex;
}

void obs_context_list_lock(pthread_mutex_t *mutex);
void obs_context_list_lock(pthread_mutex_t *mutex)
{
	pthread_mutex_lock(mutex);
}

void obs_context_list_unlock(pthread_mutex_t *mutex);
void obs_context_list_unlock(pthread_mutex_t *mutex)
{
	pthread_mutex_unlock(mutex);
}

struct obs_context_data **obs_context_list_prev_next(const struct obs_context_data *context);
struct obs_context_data **obs_context_list_prev_next(const struct obs_context_data *context)
{
	return context->prev_next;
}

void obs_context_list_set_prev_next(struct obs_context_data *context, struct obs_context_data **prev_next);
void obs_context_list_set_prev_next(struct obs_context_data *context, struct obs_context_data **prev_next)
{
	context->prev_next = prev_next;
}

struct obs_context_data **obs_context_list_next_slot(struct obs_context_data *context);
struct obs_context_data **obs_context_list_next_slot(struct obs_context_data *context)
{
	return &context->next;
}
